//! Rendering of a `DiffResultDto`: portable JSON, the CLI's human default, and the self-contained
//! HTML export.
//!
//! Three renderings, one source. Nothing here compares, sums or re-derives a fact; the DTO already
//! carries what Core decided, and re-deciding it in a renderer is how a UI ends up disagreeing with
//! the file it exported (`AGENTS.md` 3).
//!
//! The HTML is a single file with embedded CSS: no CDN, no remote stylesheet, no script, no font
//! fetch, no telemetry, and no generated timestamp. It is therefore byte-stable, which makes the
//! golden in `golden/reports/` a real check instead of a fuzzy one.

use firmwaresight_core::domain::diff::{
    BookkeepingCounts, ByteChange, ChangeKind, Contributor, DiffResult, ObjectChange,
    REGIONS_NOT_STORED_REASON, SectionRankingExclusions,
};
use firmwaresight_core::domain::script_reserve::ScriptReserveDiff;

use firmwaresight_core::domain::attribution::LTO_PARTITIONS_KEY;

use crate::diff::{ByteChangeDto, DiffResultDto, ObjectChangesDto};
use firmwaresight_core::domain::provenance::{Freshness, Verdict};

/// Every colour, size and radius below is a value from `assets/design-tokens.json` (0.4.0, light
/// theme), restated here because a standalone file cannot read the desktop's `tokens.css`.
/// `html_export_colours_come_from_the_frozen_token_set` re-checks that against the token file, so
/// this block cannot quietly drift into magic values.
pub(crate) const EMBEDDED_STYLE: &str = r#":root {
  --fs-color-bg-canvas: #F7F8FA;
  --fs-color-bg-surface: #FFFFFF;
  --fs-color-bg-subtle: #F1F3F5;
  --fs-color-text-primary: #171A1F;
  --fs-color-text-secondary: #5D6673;
  --fs-color-border-default: #D9DEE5;
  --fs-color-diff-added: #18794E;
  --fs-color-diff-added-bg: #E7F3EC;
  --fs-color-diff-removed: #C7372C;
  --fs-color-diff-removed-bg: #FBECEA;
  --fs-color-diff-changed: #2563EB;
  --fs-color-diff-changed-bg: #E9F0FD;
  --fs-color-status-unknown: #667085;
  --fs-font-ui: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Arial, sans-serif;
  --fs-font-mono: ui-monospace, "SFMono-Regular", Consolas, "Liberation Mono", monospace;
  --fs-font-size-metadata: 12px;
  --fs-font-size-body: 13px;
  --fs-font-size-section: 15px;
  --fs-font-size-page: 20px;
  --fs-space-2: 8px;
  --fs-space-3: 12px;
  --fs-space-4: 16px;
  --fs-space-6: 24px;
  --fs-radius-control: 6px;
  --fs-radius-panel: 8px;
  --fs-radius-pill: 999px;
  --fs-border-width-hairline: 1px;
}

* {
  box-sizing: border-box;
}

body {
  margin: 0;
  padding: var(--fs-space-6);
  background: var(--fs-color-bg-canvas);
  color: var(--fs-color-text-primary);
  font-family: var(--fs-font-ui);
  font-size: var(--fs-font-size-body);
  line-height: 20px;
}

main {
  max-width: 1100px;
  margin: 0 auto;
}

h1 {
  margin: 0 0 var(--fs-space-2);
  font-size: var(--fs-font-size-page);
  line-height: 28px;
  font-weight: 600;
}

h2 {
  margin: var(--fs-space-6) 0 var(--fs-space-3);
  font-size: var(--fs-font-size-section);
  line-height: 22px;
  font-weight: 600;
}

.brand,
.meta,
.empty {
  color: var(--fs-color-text-secondary);
  font-size: var(--fs-font-size-metadata);
  line-height: 18px;
  margin: 0;
}

.card {
  background: var(--fs-color-bg-surface);
  border: var(--fs-border-width-hairline) solid var(--fs-color-border-default);
  border-radius: var(--fs-radius-panel);
  padding: var(--fs-space-4);
}

.notice {
  background: var(--fs-color-bg-subtle);
  border: var(--fs-border-width-hairline) solid var(--fs-color-border-default);
  border-radius: var(--fs-radius-control);
  padding: var(--fs-space-3);
  margin: 0 0 var(--fs-space-2);
}

.notice ul {
  margin: var(--fs-space-2) 0 0;
  padding-left: var(--fs-space-4);
}

table {
  width: 100%;
  border-collapse: collapse;
  background: var(--fs-color-bg-surface);
  border: var(--fs-border-width-hairline) solid var(--fs-color-border-default);
  border-radius: var(--fs-radius-panel);
}

caption {
  caption-side: top;
  text-align: left;
  padding: 0 0 var(--fs-space-2);
  color: var(--fs-color-text-secondary);
  font-size: var(--fs-font-size-metadata);
  line-height: 18px;
}

th,
td {
  border-top: var(--fs-border-width-hairline) solid var(--fs-color-border-default);
  padding: var(--fs-space-2) var(--fs-space-3);
  text-align: left;
  vertical-align: top;
}

th {
  font-weight: 600;
  background: var(--fs-color-bg-subtle);
}

td.num,
th.num {
  text-align: right;
  font-family: var(--fs-font-mono);
  white-space: nowrap;
}

.mono,
.sha,
.locator {
  font-family: var(--fs-font-mono);
}

/* R6: a delta is a fact, not a judgement. It is primary text with a glyph, and the words for a screen
   reader; only a policy's state ever carries colour (ADR-0034 D1.4). */
.delta {
  font-variant-numeric: tabular-nums;
}

.spoken {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}

/* The report grammar (R6): a masthead that names the report and its subject, then the answer. */
.masthead {
  padding-bottom: var(--fs-space-3);
  border-bottom: var(--fs-border-width-hairline) solid var(--fs-color-border-default);
}

.masthead .kind {
  margin: 0 0 var(--fs-space-2);
  color: var(--fs-color-text-secondary);
  font-size: var(--fs-font-size-metadata);
  line-height: 18px;
}

.lead {
  margin: var(--fs-space-4) 0;
  font-size: var(--fs-font-size-section);
  line-height: 22px;
}

.lead strong {
  font-family: var(--fs-font-mono);
  font-variant-numeric: tabular-nums;
}

.limits {
  margin: 0;
  padding-left: var(--fs-space-4);
  color: var(--fs-color-text-secondary);
}

.added {
  color: var(--fs-color-diff-added);
  background: var(--fs-color-diff-added-bg);
}

.removed {
  color: var(--fs-color-diff-removed);
  background: var(--fs-color-diff-removed-bg);
}

.changed {
  color: var(--fs-color-diff-changed);
  background: var(--fs-color-diff-changed-bg);
}

.chip {
  display: inline-block;
  padding: 0 var(--fs-space-2);
  border-radius: var(--fs-radius-pill);
  font-size: var(--fs-font-size-metadata);
  line-height: 18px;
  white-space: nowrap;
}

.unknown {
  color: var(--fs-color-status-unknown);
}

.side {
  display: grid;
  grid-template-columns: 96px 1fr;
  gap: var(--fs-space-2) var(--fs-space-3);
}

.side dt {
  color: var(--fs-color-text-secondary);
  font-size: var(--fs-font-size-metadata);
  line-height: 18px;
}

.side dd {
  margin: 0;
}

footer {
  margin-top: var(--fs-space-6);
  color: var(--fs-color-text-secondary);
  font-size: var(--fs-font-size-metadata);
  line-height: 18px;
}
@page { size: A4; margin: 16mm; }
@media print {
  body { padding: 0; background: #FFFFFF; }
  main { max-width: none; }
  .visual-summary { break-inside: avoid; }
  table { width: 100%; table-layout: fixed; }
  thead { display: table-header-group; }
  tr { break-inside: avoid; }
  h1, h2, h3 { break-after: avoid; }
}
th, td, .mono { overflow-wrap: anywhere; }
.visual-scene { display: block; width: 100%; height: auto; }
"#;

/// The `--json` contract: exactly one JSON document on stdout, nothing else.
#[must_use]
pub fn render_json(dto: &DiffResultDto) -> String {
    let mut out = crate::render::to_json(dto);
    out.push('\n');
    out
}

/// [`render_json`] written to `out` as it is serialized, so the document is never held whole in memory. The
/// bytes are [`render_json`]'s (PERF-04).
///
/// # Errors
/// Only what `out` reports.
pub fn write_json(dto: &DiffResultDto, mut out: impl std::io::Write) -> std::io::Result<()> {
    crate::render::write_json(dto, &mut out)?;
    out.write_all(b"\n")
}

/// The text a reader sees in `golden/reports/p2-diff.html` and in the desktop's exported file.
#[must_use]
pub fn render_html(dto: &DiffResultDto) -> String {
    let mut out = String::new();
    out.push_str("<!doctype html>\n<html lang=\"en\">\n<head>\n");
    out.push_str("<meta charset=\"utf-8\">\n");
    out.push_str("<title>FirmwareSight comparison report</title>\n");
    out.push_str("<style>\n");
    out.push_str(EMBEDDED_STYLE);
    out.push_str("</style>\n</head>\n<body>\n<main>\n");

    // R6 report grammar: the masthead names the report and the pair, and the answer comes before any table.
    out.push_str("<header class=\"masthead\">\n<p class=\"kind\">FirmwareSight &middot; Comparison report</p>\n");
    out.push_str(&format!(
        "<h1>{} <span class=\"mono\">{}</span> &rarr; {} <span class=\"mono\">{}</span></h1>\n",
        escape_html(&dto.base.artifact.file_name),
        escape_html(short_sha(&dto.base.artifact.sha256)),
        escape_html(&dto.target.artifact.file_name),
        escape_html(short_sha(&dto.target.artifact.sha256)),
    ));
    out.push_str(&format!(
        "<p class=\"brand\">FirmwareSight {} &middot; <span class=\"mono\">{}</span> schema version {}</p>\n</header>\n",
        env!("CARGO_PKG_VERSION"),
        escape_html(dto.schema),
        dto.schema_version
    ));
    out.push_str(&format!(
        "<p class=\"lead\">Nonvolatile / load image {}; runtime RAM {}. Comparability: {}.</p>\n",
        lead_change(&dto.memory.nonvolatile),
        lead_change(&dto.memory.runtime_ram),
        escape_html(dto.memory.comparability)
    ));

    render_sides(dto, &mut out);
    out.push_str(&crate::visual::summary_html(
        &crate::visual::VisualReport::diff(dto),
    ));
    render_memory(dto, &mut out);
    render_warnings(dto, &mut out);
    render_lto(dto, &mut out);
    render_counts(dto, &mut out);
    render_sections(dto, &mut out);
    render_symbols(dto, &mut out);
    render_objects(&dto.object_changes, &mut out);
    out.push_str(&crate::sources::html_diff(dto.sources.as_ref()));

    out.push_str(
        "<h2>Limits</h2>\n<ul class=\"limits\">\n\
<li>A dash is an absence, never a zero: a side that does not exist has no size and no delta.</li>\n\
<li>A row whose name repeats is left unpaired and is never counted as a change.</li>\n\
<li>Every delta, comparability and ranking here is Core&rsquo;s; this report decides nothing.</li>\n\
</ul>\n",
    );
    out.push_str(&format!(
        "<footer>Deterministic export: no timestamp, no scripts, no network requests. \
FirmwareSight {}.</footer>\n",
        env!("CARGO_PKG_VERSION")
    ));
    out.push_str("</main>\n</body>\n</html>\n");
    out
}

fn render_sides(dto: &DiffResultDto, out: &mut String) {
    out.push_str("<h2>Builds compared</h2>\n<div class=\"card\">\n");
    for (label, side) in [("Base (old)", &dto.base), ("Target (new)", &dto.target)] {
        out.push_str(&format!("<h3>{label}</h3>\n<dl class=\"side\">\n"));
        out.push_str(&term("Artifact", &escape_html(&side.artifact.file_name)));
        out.push_str(&term(
            "SHA-256",
            &format!(
                "<span class=\"sha\">{}</span>",
                escape_html(&side.artifact.sha256)
            ),
        ));
        out.push_str(&term("Size", &format!("{} bytes", side.artifact.byte_size)));
        out.push_str(&term(
            "Snapshot",
            &format!(
                "<span class=\"locator\">{}</span>",
                escape_html(&side.snapshot_id)
            ),
        ));
        let evidence = &side.memory.evidence;
        out.push_str(&term(
            "Layout",
            &format!(
                "{} &middot; {}",
                escape_html(&evidence.layout_source),
                evidence
                    .weakest_evidence_basis
                    .as_deref()
                    .map(escape_html)
                    .unwrap_or_else(|| "no recorded basis".to_owned())
            ),
        ));
        out.push_str(&term(
            "MAP",
            if evidence.map_backed {
                "stored for this build"
            } else {
                "no MAP stored for this build"
            },
        ));
        out.push_str("</dl>\n");
    }
    out.push_str("</div>\n");
}

fn term(label: &str, value: &str) -> String {
    format!("<dt>{label}</dt><dd>{value}</dd>\n")
}

fn render_memory(dto: &DiffResultDto, out: &mut String) {
    out.push_str("<h2>Memory totals</h2>\n");
    out.push_str(&format!(
        "<p class=\"meta\">Comparability: {} &mdash; the weaker side caps both budgets.</p>\n",
        escape_html(dto.memory.comparability)
    ));
    out.push_str("<table>\n<caption>Delta = target &minus; base. A dash is an absence, not a zero.</caption>\n");
    out.push_str("<thead><tr><th scope=\"col\">Budget</th><th scope=\"col\" class=\"num\">Base</th><th scope=\"col\" class=\"num\">Target</th><th scope=\"col\" class=\"num\">Delta</th><th scope=\"col\">Reading</th></tr></thead>\n<tbody>\n");
    out.push_str(&budget_row(
        "Nonvolatile / load image",
        &dto.memory.nonvolatile,
    ));
    out.push_str(&budget_row("Runtime RAM", &dto.memory.runtime_ram));
    out.push_str("</tbody>\n</table>\n");

    for (label, side) in [("Base", &dto.base), ("Target", &dto.target)] {
        out.push_str(&format!(
            "<p class=\"meta\">{label} side: nonvolatile {} ({}) &middot; runtime RAM {} ({})</p>\n",
            bytes_text(side.memory.nonvolatile.bytes),
            side.memory.nonvolatile.state,
            bytes_text(side.memory.runtime_ram.bytes),
            side.memory.runtime_ram.state,
        ));
    }
}

fn bytes_text(bytes: Option<u64>) -> String {
    match bytes {
        Some(value) => format!("{value} bytes"),
        None => "\u{2014} not recorded".to_owned(),
    }
}

fn budget_row(name: &str, change: &ByteChangeDto) -> String {
    let mut row = format!("<tr><th scope=\"row\">{name}</th>");
    row.push_str(&num_cell(change.base));
    row.push_str(&num_cell(change.target));
    row.push_str(&delta_cell(change.delta));
    row.push_str(&format!(
        "<td>{}</td></tr>\n",
        change
            .reason
            .as_deref()
            .map(escape_html)
            .unwrap_or_else(|| "exact on both sides".to_owned())
    ));
    row
}

fn num_cell(value: Option<u64>) -> String {
    match value {
        Some(bytes) => format!("<td class=\"num\">{bytes}</td>"),
        None => "<td class=\"num unknown\" aria-label=\"not recorded\">\u{2014}</td>".to_owned(),
    }
}

fn delta_cell(delta: Option<i64>) -> String {
    match delta {
        None => "<td class=\"num unknown\" aria-label=\"no delta\">\u{2014}</td>".to_owned(),
        Some(value) => format!("<td class=\"num delta\">{}</td>", delta_words(value)),
    }
}

/// A delta as neutral text: a glyph, the magnitude, and the words for a screen reader (R6).
fn delta_words(value: i64) -> String {
    match value {
        0 => "0".to_owned(),
        v if v > 0 => format!(
            "<span aria-hidden=\"true\">\u{25B2}{v}</span><span class=\"spoken\">increase of {v}</span>"
        ),
        v => format!(
            "<span aria-hidden=\"true\">\u{25BC}{m}</span><span class=\"spoken\">decrease of {m}</span>",
            m = v.unsigned_abs()
        ),
    }
}

/// One side of the lead: the delta in figure type, and what it moved between.
fn lead_change(change: &ByteChangeDto) -> String {
    let delta = match change.delta {
        Some(value) => format!("<strong>{} bytes</strong>", delta_words(value)),
        None => "<strong>no delta</strong>".to_owned(),
    };
    let side = |bytes: Option<u64>| bytes.map_or_else(|| "\u{2014}".to_owned(), |b| b.to_string());
    format!(
        "{delta} ({} &rarr; {} bytes)",
        side(change.base),
        side(change.target)
    )
}

fn render_warnings(dto: &DiffResultDto, out: &mut String) {
    if dto.warnings.is_empty() {
        return;
    }
    out.push_str(
        "<div class=\"notice\">\n<p><strong>Read this before the tables</strong></p>\n<ul>\n",
    );
    for warning in &dto.warnings {
        out.push_str(&format!(
            "<li><span class=\"mono\">{}</span> &mdash; {}</li>\n",
            escape_html(&warning.code),
            escape_html(&warning.message)
        ));
    }
    out.push_str("</ul>\n</div>\n");
}

fn render_counts(dto: &DiffResultDto, out: &mut String) {
    out.push_str("<h2>What moved</h2>\n<div class=\"card\"><p class=\"meta\">");
    out.push_str(&format!(
        "Sections: {} added, {} removed, {} changed, {} left unpaired because the name repeats.",
        dto.counts.sections_added,
        dto.counts.sections_removed,
        dto.counts.sections_changed,
        dto.counts.sections_ambiguous,
    ));
    out.push_str(&format!(
        " Symbols: {} added, {} removed, {} changed, {} left unpaired because the key repeats.",
        dto.counts.symbols_added,
        dto.counts.symbols_removed,
        dto.counts.symbols_changed,
        dto.counts.symbols_ambiguous,
    ));
    out.push_str("</p><p class=\"meta\">");
    out.push_str(&format!(
        "Found identical and left out of the tables: {} section(s), {} symbol(s).",
        dto.unchanged.sections, dto.unchanged.symbols
    ));
    out.push_str("</p>");
    // ADR-0043 D1, D2, A2: what the symbol comparison left out, and how its pairs were made.
    let comparison = &dto.symbol_comparison;
    let excluded =
        |side: &crate::diff::BookkeepingDto| side.mapping + side.file + side.section + side.debug;
    let bookkeeping = excluded(&comparison.excluded.base) + excluded(&comparison.excluded.target);
    if bookkeeping > 0 {
        let groups = if comparison.excluded.base.debug + comparison.excluded.target.debug > 0 {
            "ARM mapping, FILE, SECTION, in debug sections"
        } else {
            "ARM mapping, FILE, SECTION"
        };
        out.push_str(&format!(
            "<p class=\"meta\">Not compared: {bookkeeping} bookkeeping symbol(s) ({groups}).</p>"
        ));
    }
    let binding = comparison.binding_change.localized + comparison.binding_change.globalized;
    if comparison.pairing.renamed
        + binding
        + comparison.pairing.with_fragments
        + comparison.pairing.clone
        > 0
    {
        out.push_str(&format!(
            "<p class=\"meta\">Paired by the name before an LTO rename: {}. Binding changed: {} ({} localized, {} \
             globalized). With fragments folded: {}. Unpaired clones: {}.</p>",
            comparison.pairing.renamed,
            binding,
            comparison.binding_change.localized,
            comparison.binding_change.globalized,
            comparison.pairing.with_fragments,
            comparison.pairing.clone
        ));
    }
    out.push_str("</div>\n");
}

/// ADR-0043 D3: each side's LTO evidence and what it means for a per-function delta.
fn render_lto(dto: &DiffResultDto, out: &mut String) {
    if dto.lto.base.is_none() && dto.lto.target.is_none() {
        return;
    }
    let side = |evidence: &Option<crate::diff::LtoEvidenceDto>| match evidence {
        None => "no LTO evidence".to_owned(),
        Some(evidence) => {
            let mut parts = Vec::new();
            if evidence.partitions > 0 {
                parts.push(format!(
                    "{} ltrans partition(s) in the MAP",
                    evidence.partitions
                ));
            }
            if let Some(outside) = evidence.objects_outside {
                parts.push(format!("{outside} object(s) outside LTO"));
            }
            if evidence.renamed_symbols > 0 {
                parts.push(format!("{} .lto_priv symbol(s)", evidence.renamed_symbols));
            }
            parts.join(", ")
        }
    };
    let movement = &dto.lto.function_movement;
    out.push_str("<h2>Link-time optimization</h2>\n<div class=\"card\">");
    out.push_str(&format!(
        "<p class=\"meta\">Base: {}. Target: {}.</p>",
        escape_html(&side(&dto.lto.base)),
        escape_html(&side(&dto.lto.target))
    ));
    out.push_str(&format!(
        "<p class=\"meta\">Functions that disappeared total {} bytes; functions that grew total {} bytes{}. \
         LTO moves bytes between functions (inlining), so a per-function delta is not code growth; attributing \
         it per function needs DWARF. Which source objects an LTO partition holds is Unknown.</p>",
        movement.removed_bytes,
        movement.grown_bytes,
        if movement.removed_unknown + movement.changed_unknown > 0 {
            format!(
                " ({} more of unknown size or size change)",
                movement.removed_unknown + movement.changed_unknown
            )
        } else {
            String::new()
        }
    ));
    out.push_str("</div>\n");
}

fn render_sections(dto: &DiffResultDto, out: &mut String) {
    out.push_str("<h2>Section changes</h2>\n");
    if dto.section_changes.is_empty() {
        out.push_str("<p class=\"empty\">No section row differs between these two builds.</p>\n");
        return;
    }
    out.push_str("<table>\n<caption>Every changed row, not a truncated top list.</caption>\n");
    out.push_str("<thead><tr><th scope=\"col\">Change</th><th scope=\"col\">Section</th><th scope=\"col\" class=\"num\">Base size</th><th scope=\"col\" class=\"num\">Target size</th><th scope=\"col\" class=\"num\">Delta</th><th scope=\"col\">Fields</th><th scope=\"col\">Where to check</th></tr></thead>\n<tbody>\n");
    for row in &dto.section_changes {
        out.push_str(&change_row(
            row.change,
            &row.key,
            &row.file_size.base,
            &row.file_size.target,
            row.file_size.delta,
            &fields_text(&row.differing_fields, &row.indeterminate_fields),
            &locator_text(
                row.base.as_ref().map(|s| s.index),
                row.target.as_ref().map(|s| s.index),
            ),
            row.ambiguous,
        ));
    }
    out.push_str("</tbody>\n</table>\n");
}

fn render_symbols(dto: &DiffResultDto, out: &mut String) {
    out.push_str("<h2>Symbol changes</h2>\n");
    if dto.symbol_changes.is_empty() {
        out.push_str("<p class=\"empty\">No symbol row differs between these two builds.</p>\n");
        return;
    }
    out.push_str(
        "<table>\n<caption>Every changed row. Growth ranking never replaces this list.</caption>\n",
    );
    out.push_str("<thead><tr><th scope=\"col\">Change</th><th scope=\"col\">Symbol</th><th scope=\"col\" class=\"num\">Base size</th><th scope=\"col\" class=\"num\">Target size</th><th scope=\"col\" class=\"num\">Delta</th><th scope=\"col\">Fields</th><th scope=\"col\">Where to check</th></tr></thead>\n<tbody>\n");
    for row in &dto.symbol_changes {
        out.push_str(&change_row(
            row.change,
            &row.name,
            &row.size.base,
            &row.size.target,
            row.size.delta,
            &symbol_fields_text(row),
            &locator_text(
                row.base.as_ref().map(|s| s.ordinal),
                row.target.as_ref().map(|s| s.ordinal),
            ),
            row.ambiguous,
        ));
    }
    out.push_str("</tbody>\n</table>\n");
}

#[allow(clippy::too_many_arguments)]
fn change_row(
    change: &str,
    name: &str,
    base: &Option<u64>,
    target: &Option<u64>,
    delta: Option<i64>,
    fields: &str,
    locator: &str,
    ambiguous: bool,
) -> String {
    let mut row = format!(
        "<tr><td><span class=\"chip {}\">{} {}</span></td>",
        change_class(change),
        change_glyph(change),
        escape_html(change)
    );
    let label = if ambiguous {
        format!(
            "{} <span class=\"unknown\">(name repeats on one or both sides)</span>",
            escape_html(name)
        )
    } else {
        escape_html(name)
    };
    row.push_str(&format!("<td class=\"mono\">{label}</td>"));
    row.push_str(&num_cell(*base));
    row.push_str(&num_cell(*target));
    row.push_str(&delta_cell(delta));
    row.push_str(&format!("<td>{}</td>", escape_html(fields)));
    row.push_str(&format!(
        "<td class=\"locator\">{}</td></tr>\n",
        escape_html(locator)
    ));
    row
}

/// The Fields column of a symbol row, plus how ADR-0043 D2 paired it when that is more than an exact name. Plain
/// text: `change_row` escapes it.
fn symbol_fields_text(row: &crate::diff::SymbolChangeDto) -> String {
    let mut text = fields_text(&row.differing_fields, &row.indeterminate_fields);
    let mut notes = Vec::new();
    if row.pairing == Some("renamed")
        && let (Some(from), Some(to)) = (&row.base_name, &row.target_name)
    {
        notes.push(format!("renamed {from} → {to}"));
    }
    match row.binding_change {
        "localized" | "globalized" => notes.push(row.binding_change.to_owned()),
        _ => {}
    }
    match row.parent_absent {
        "base" => notes.push("parent absent in the base build".to_owned()),
        "target" => notes.push("parent absent in the target build".to_owned()),
        "both" => notes.push("parent absent in both builds".to_owned()),
        _ => {}
    }
    if let Some(of) = &row.clone_of {
        notes.push(format!("clone of {of}"));
    }
    let mut names: Vec<&String> = row
        .base_fragments
        .iter()
        .chain(&row.target_fragments)
        .collect();
    names.sort_unstable();
    names.dedup();
    let fragments = names.len();
    if fragments > 0 {
        notes.push(format!("with {fragments} fragment(s)"));
    }
    if !notes.is_empty() {
        if !text.is_empty() {
            text.push_str("; ");
        }
        text.push_str(&notes.join("; "));
    }
    text
}

fn change_class(change: &str) -> &'static str {
    match change {
        "Added" => "added",
        "Removed" => "removed",
        _ => "changed",
    }
}

fn change_glyph(change: &str) -> &'static str {
    match change {
        "Added" => "+",
        "Removed" => "\u{2212}",
        _ => "~",
    }
}

fn fields_text(differing: &[String], indeterminate: &[String]) -> String {
    let mut parts = Vec::new();
    if !differing.is_empty() {
        parts.push(format!("differs: {}", differing.join(", ")));
    }
    if !indeterminate.is_empty() {
        parts.push(format!("not decidable: {}", indeterminate.join(", ")));
    }
    if parts.is_empty() {
        "no recorded field differs".to_owned()
    } else {
        parts.join(" \u{00b7} ")
    }
}

fn locator_text(base_index: Option<i64>, target_index: Option<i64>) -> String {
    match (base_index, target_index) {
        (Some(from), Some(to)) => format!("base row {from} / target row {to}"),
        (Some(from), None) => format!("base row {from}"),
        (None, Some(to)) => format!("target row {to}"),
        (None, None) => String::new(),
    }
}

fn render_objects(attribution: &ObjectChangesDto, out: &mut String) {
    out.push_str("<h2>Object and module changes</h2>\n");
    if attribution.available {
        out.push_str(&format!(
            "<p class=\"meta\">{}</p>\n",
            escape_html(&attribution.reason)
        ));
        return;
    }
    out.push_str(&format!(
        "<p class=\"meta\">Not claimable here: {}</p>\n",
        escape_html(&attribution.reason)
    ));
}

/// The printed word for a freshness verdict (ADR-0044 D5).
#[must_use]
pub const fn verdict_word(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Fresh => "FRESH",
        Verdict::Stale => "STALE",
        Verdict::Review => "REVIEW",
        Verdict::Inconsistent => "INCONSISTENT",
        Verdict::ConfigIndistinguishable => "CONFIG INDISTINGUISHABLE",
        Verdict::Unknown => "UNKNOWN",
    }
}

/// The "Baseline freshness" block of the text report (ADR-0044 D6): one entry per side a commit was expected
/// for, empty when neither was. Every word is Core's.
#[must_use]
pub fn render_freshness(base: Option<&Freshness>, target: Option<&Freshness>) -> String {
    use crate::text::{heading, state_tag, wrap};

    if base.is_none() && target.is_none() {
        return String::new();
    }
    let mut out = heading("Baseline freshness");
    for (side, freshness) in [("Base", base), ("Target", target)] {
        let Some(freshness) = freshness else { continue };
        out.push_str(&format!(
            "  {side:<7}{} expected {}, {}\n",
            state_tag(verdict_word(freshness.verdict)),
            freshness.expected,
            freshness.basis.map_or_else(
                || "no provenance".to_owned(),
                |basis| format!("on {} evidence", basis.as_str())
            )
        ));
        for reason in &freshness.reasons {
            out.push_str(&wrap(reason, "           · ", "             "));
        }
    }
    out
}

/// The CLI's human default: summary plus the contributors a reader asks about first.
///
/// This reads the Core result directly rather than a re-derived view of the DTO, and its ranking
/// comes from Core's own `top_*_growth` / `largest_added_*` selectors. A renderer that ranked rows
/// itself would be a second definition of "major contributor" (`AGENTS.md` 3).
#[must_use]
pub fn render_human(result: &DiffResult) -> String {
    render_human_inner(result, None)
}

/// [`render_human`] plus the RAM each side's linker script reserved (ADR-0048), one line under Runtime RAM.
#[must_use]
pub fn render_human_with_reserve(result: &DiffResult, reserve: &ScriptReserveDiff) -> String {
    render_human_inner(result, Some(reserve))
}

fn render_human_inner(result: &DiffResult, reserve: Option<&ScriptReserveDiff>) -> String {
    use crate::text::{heading, masthead, wrap};

    // R6 report grammar: masthead, the answer, the subject, then the facts.
    let mut out = masthead("Comparison report");
    out.push_str(&wrap(
        &format!(
            "Nonvolatile / load image {}; runtime RAM {}.",
            human_change(&result.memory.nonvolatile),
            human_change(&result.memory.runtime_ram)
        ),
        "",
        "  ",
    ));
    out.push_str(&heading("Subject"));
    out.push_str(&format!(
        "  Base    {}  {}\n  Target  {}  {}\n",
        terminal_safe(&result.base_artifact.file_name),
        short_sha(&result.base_artifact.sha256),
        terminal_safe(&result.target_artifact.file_name),
        short_sha(&result.target_artifact.sha256),
    ));

    out.push_str(&heading("Memory"));
    out.push_str(&format!(
        "  Nonvolatile / load image: {}\n",
        human_change(&result.memory.nonvolatile)
    ));
    out.push_str(&format!(
        "  Runtime RAM:              {}\n",
        human_change(&result.memory.runtime_ram)
    ));
    out.push_str(&reserve.map_or_else(String::new, crate::reserve::diff_line));
    out.push_str(&format!(
        "  Comparability:            {}\n",
        result.memory.comparability.label()
    ));
    out.push_str(&format!(
        "  Base side states:         nonvolatile {} / RAM {}\n",
        result.memory.base.nonvolatile.state.as_str(),
        result.memory.base.runtime_ram.state.as_str()
    ));
    out.push_str(&format!(
        "  Target side states:       nonvolatile {} / RAM {}\n",
        result.memory.target.nonvolatile.state.as_str(),
        result.memory.target.runtime_ram.state.as_str()
    ));
    push_regions(&mut out, result);
    push_lto(&mut out, result);

    out.push_str(&heading("Counts"));
    out.push_str(&format!(
        "  Sections  +{} -{} ~{} ({} rows whose name repeats)\n",
        result.counts.sections_added,
        result.counts.sections_removed,
        result.counts.sections_changed,
        result.counts.sections_ambiguous
    ));
    out.push_str(&format!(
        "  Symbols   +{} -{} ~{} ({} rows whose key repeats)\n",
        result.counts.symbols_added,
        result.counts.symbols_removed,
        result.counts.symbols_changed,
        result.counts.symbols_ambiguous
    ));
    out.push_str(&format!(
        "  Identical, so left out of the tables: {} section(s), {} symbol(s)\n",
        result.unchanged.sections, result.unchanged.symbols
    ));
    push_symbol_comparison(&mut out, result);

    push_contributors(
        &mut out,
        "Top growth, sections that cost the device (Changed rows)",
        &result.top_section_growth(5),
    );
    push_contributors(
        &mut out,
        "Largest added sections that cost the device (absence, never 0)",
        &result.largest_added_sections(5),
    );
    if let Some(note) =
        section_exclusion_note(&result.section_ranking_exclusions(), "--json or --html")
    {
        out.push_str(&crate::text::wrap(&note, "  ", "  "));
    }
    push_contributors(
        &mut out,
        "Top symbol growth (Changed rows)",
        &result.top_symbol_growth(5),
    );
    push_contributors(
        &mut out,
        "Largest added symbols (absence, never 0)",
        &result.largest_added_symbols(5),
    );

    push_objects(&mut out, result);

    if !result.warnings.is_empty() {
        out.push_str(&heading("Warnings"));
        for warning in &result.warnings {
            out.push_str(&format!(
                "  [{}] {}\n",
                warning.code,
                terminal_safe(&warning.message)
            ));
        }
    }

    out
}

/// ADR-0033 D8: the per-object and per-library delta, or the one line that says why there is none.
fn push_objects(out: &mut String, result: &DiffResult) {
    let attribution = &result.attribution;
    if !attribution.available {
        out.push_str(&format!(
            "\nObject / library attribution\n  unavailable: {}\n",
            attribution.reason
        ));
        return;
    }
    let tally = |rows: &[ObjectChange], unchanged: usize| {
        let count = |kind: ChangeKind| rows.iter().filter(|row| row.change == kind).count();
        format!(
            "{} changed, {} added, {} removed, {unchanged} unchanged",
            count(ChangeKind::Changed),
            count(ChangeKind::Added),
            count(ChangeKind::Removed)
        )
    };
    out.push_str("\nObject / library attribution (linker MAP rows)\n");
    let unpaired = attribution
        .objects
        .iter()
        .chain(&attribution.libraries)
        .filter(|row| row.ambiguous)
        .count();
    out.push_str(&format!(
        "  Objects    {}\n  Libraries  {}\n",
        tally(&attribution.objects, attribution.unchanged_objects),
        tally(&attribution.libraries, attribution.unchanged_libraries)
    ));
    if unpaired > 0 {
        out.push_str(&format!(
            "  {unpaired} row(s) repeat a name in a build (main.o, main.o#2) and were left unpaired rather than matched by link order\n"
        ));
    }
    if let Some(group) = attribution
        .objects
        .iter()
        .find(|row| row.key == LTO_PARTITIONS_KEY && !row.folded.is_empty())
    {
        out.push_str(&crate::text::wrap(
            &format!(
                "{LTO_PARTITIONS_KEY}: {} object(s) of the build without partitions are compared as one group with \
                 the other build's partitions ({}). Which source objects a partition holds is Unknown: the MAP \
                 records partitions, not sources.",
                group.folded.len(),
                human_change(&group.nonvolatile)
            ),
            "  ",
            "  ",
        ));
    }
    if !attribution.libraries_in_lto.is_empty() {
        out.push_str(&crate::text::wrap(
            &format!(
                "Libraries whose members went into the partitions, so not counted as removed or added: {}",
                attribution
                    .libraries_in_lto
                    .iter()
                    .map(|name| terminal_safe(name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            "  ",
            "  ",
        ));
    }
    push_contributors(
        out,
        "Top object growth, Flash (Changed rows)",
        &result.top_object_growth(false, 5),
    );
    push_contributors(
        out,
        "Largest added objects, Flash (absence, never 0)",
        &result.largest_added_objects(false, 5),
    );
    push_contributors(
        out,
        "Top library growth, Flash (Changed rows)",
        &result.top_object_growth(true, 5),
    );
}

/// ADR-0043 D5: each region's section sum beside the span the linker's `--print-memory-usage` reports, and the
/// gaps between them. Printed only where the two figures differ or a side carries no regions.
fn push_regions(out: &mut String, result: &DiffResult) {
    let sides = [
        ("Base", &result.regions_base),
        ("Target", &result.regions_target),
    ];
    let mut lines = Vec::new();
    for (label, regions) in sides {
        let Some(regions) = regions else {
            lines.push(format!("{label}: {REGIONS_NOT_STORED_REASON}"));
            continue;
        };
        for region in regions {
            let (Some(used), Some(span)) = (region.used_bytes, region.span.as_ref()) else {
                continue;
            };
            if span.gaps.is_empty() {
                continue;
            }
            let gaps = span
                .gaps
                .iter()
                .map(|gap| format!("{} bytes at {:#x}", gap.bytes, gap.address))
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!(
                "{label} {}: sections {used} bytes; span {} bytes (as --print-memory-usage counts); gaps {gaps}",
                terminal_safe(&region.name),
                span.bytes()
            ));
        }
    }
    if lines.is_empty() {
        return;
    }
    out.push_str(&crate::text::heading("Regions: section sum and span"));
    for line in lines {
        out.push_str(&crate::text::wrap(&line, "  ", "    "));
    }
    out.push_str("  The budgets count the section sum.\n");
}

/// ADR-0043 D3: what says a side used LTO, and what a per-function delta means then.
fn push_lto(out: &mut String, result: &DiffResult) {
    if !result.involves_lto() {
        return;
    }
    out.push_str(&crate::text::heading("Link-time optimization"));
    for (label, evidence) in [("Base", result.lto_base), ("Target", result.lto_target)] {
        let text = match evidence {
            None => "no LTO evidence".to_owned(),
            Some(evidence) => {
                let mut parts = Vec::new();
                if evidence.partitions > 0 {
                    parts.push(format!(
                        "{} ltrans partition(s) in the MAP",
                        evidence.partitions
                    ));
                }
                if let Some(outside) = evidence.objects_outside {
                    parts.push(format!("{outside} object(s) outside LTO"));
                }
                if evidence.renamed_symbols > 0 {
                    parts.push(format!("{} .lto_priv symbol(s)", evidence.renamed_symbols));
                }
                parts.join(", ")
            }
        };
        out.push_str(&format!("  {label:<7}{text}\n"));
    }
    let movement = result.function_movement;
    let unknown = if movement.removed_unknown > 0 {
        format!(" ({} more of unknown size)", movement.removed_unknown)
    } else {
        String::new()
    };
    let changed_unknown = if movement.changed_unknown > 0 {
        format!(
            " ({} more whose size change is unknown)",
            movement.changed_unknown
        )
    } else {
        String::new()
    };
    out.push_str(&crate::text::wrap(
        &format!(
            "Functions that disappeared total {} bytes{unknown}; functions that grew total {} bytes{changed_unknown}. LTO moves \
             bytes between functions (inlining), so a per-function delta is not code growth; attributing it per \
             function needs DWARF.",
            movement.removed_bytes, movement.grown_bytes
        ),
        "  ",
        "  ",
    ));
}

/// ADR-0043 D1, D2, A2: what the symbol comparison left out and how its pairs were made. The debug-section
/// group is named only when it holds a symbol, so a build without `-g` reads as before.
fn push_symbol_comparison(out: &mut String, result: &DiffResult) {
    let comparison = &result.symbol_comparison;
    let excluded = comparison.excluded_base.total() + comparison.excluded_target.total();
    if excluded > 0 {
        let both = |pick: fn(&BookkeepingCounts) -> usize| {
            pick(&comparison.excluded_base) + pick(&comparison.excluded_target)
        };
        let debug = match both(|c| c.debug) {
            0 => String::new(),
            count => format!(", {count} in debug sections"),
        };
        out.push_str(&format!(
            "  Not compared: {excluded} bookkeeping symbol(s), {} ARM mapping, {} FILE, {} SECTION{debug} (both sides)\n",
            both(|c| c.mapping),
            both(|c| c.file),
            both(|c| c.section)
        ));
    }
    let binding = comparison.localized + comparison.globalized;
    if comparison.renamed + binding + comparison.clone + comparison.with_fragments > 0 {
        out.push_str(&crate::text::wrap(
            &format!(
                "Paired: {} by name, {} by name before an LTO rename; binding changed {} ({} localized, {} \
                 globalized); {} with fragments folded; {} unpaired clone(s)",
                comparison.exact,
                comparison.renamed,
                binding,
                comparison.localized,
                comparison.globalized,
                comparison.with_fragments,
                comparison.clone
            ),
            "  ",
            "  ",
        ));
    }
}

/// What the two section rankings leave out and why, for a reader who adds them up (NEXT-CORE-01). `None`
/// when nothing was left out. `where_full` names where every row of this comparison can be read.
#[must_use]
pub(crate) fn section_exclusion_note(
    left_out: &SectionRankingExclusions,
    where_full: &str,
) -> Option<String> {
    if left_out.total() == 0 {
        return None;
    }
    Some(format!(
        "Not ranked as sections that cost the device: {} host-metadata, {} not-loaded and {} undecided \
         section(s) that grew or were added, and {} added section(s) whose name repeats. Every one is a \
         row of the full comparison ({where_full}).",
        left_out.host_metadata,
        left_out.not_loaded,
        left_out.undecided,
        left_out.unpaired_additions
    ))
}

fn push_contributors(out: &mut String, title: &str, rows: &[Contributor]) {
    out.push_str(&crate::text::heading(title));
    if rows.is_empty() {
        out.push_str("  none\n");
        return;
    }
    for row in rows {
        let delta = match row.delta {
            Some(value) if value > 0 => format!("+{value}"),
            Some(value) => format!("{value}"),
            None => "-".to_owned(),
        };
        let bytes = row
            .bytes
            .map(|value| format!("{value} bytes"))
            .unwrap_or_else(|| "-".to_owned());
        out.push_str(&format!(
            "  {delta:>9}  {:<28} {bytes}  [{}]\n",
            terminal_safe(&row.key),
            row.change.label()
        ));
    }
}

/// D2C C1: a name read from a user's ELF or MAP may carry characters that drive or mislead a terminal.
/// One place for every value the human report takes from a file: artifact file names, section, symbol,
/// object and library keys, and warning text. Escaped:
///
/// - everything Rust's `char::escape_debug` treats as non-printable: C0/C1 controls and DEL, every
///   bidi control and mark (U+061C, U+200E/F, U+202A–E, U+2066–9), and the zero-width, soft-hyphen and
///   line-separator format characters (U+00AD, U+180E, U+200B–D, U+2028/9, U+FEFF…). A name therefore
///   cannot move the cursor, recolour the screen, or reorder or hide the text around it (review S2-1 of
///   `4cbdf74` and R1 of `dc58c21`). This is the same table `analyze --objects` uses, so the two reports
///   escape the same characters;
/// - the backslash, so the literal text `\u{1b}` in a name cannot pass for an escaped ESC.
///
/// Quotes print as they are (`escape_debug` alone would escape them), and so do spaces, CJK and accents.
#[must_use]
pub fn terminal_safe(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if c == '"' || c == '\'' {
            out.push(c);
        } else {
            out.extend(c.escape_debug());
        }
    }
    out
}

fn short_sha(sha: &str) -> &str {
    &sha[..12.min(sha.len())]
}

fn bytes_or_absence(bytes: Option<u64>) -> String {
    match bytes {
        Some(value) => format!("{value} bytes"),
        None => "\u{2014}".to_owned(),
    }
}

pub(crate) fn human_change(change: &ByteChange) -> String {
    let base = bytes_or_absence(change.base);
    let target = bytes_or_absence(change.target);
    let delta = match change.delta {
        Some(value) if value > 0 => format!("+{value}"),
        Some(value) => format!("{value}"),
        None => "\u{2014}".to_owned(),
    };
    let mut line = format!(
        "{base} \u{2192} {target}   delta {delta} [{}]",
        change.comparability.label()
    );
    if let Some(reason) = &change.reason {
        line.push_str(&format!(" ({reason})"));
    }
    line
}

/// Escape text that came from an artifact: section and symbol names, reasons, file names.
///
/// A firmware build can contain `<`, `&` and quote characters in a symbol name, and an exported
/// report is read in a browser. Escaping at the point of output means a name cannot inject markup.
#[must_use]
pub fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::terminal_safe;

    #[test]
    fn control_characters_are_escaped_and_printable_text_is_left_alone() {
        assert_eq!(terminal_safe("evil\u{1b}[2J.elf"), "evil\\u{1b}[2J.elf");
        assert_eq!(terminal_safe("a\nb\tc\u{7f}"), "a\\nb\\tc\\u{7f}");
        assert_eq!(
            terminal_safe("\u{9b}31m"),
            "\\u{9b}31m",
            "a C1 CSI is a control too"
        );
        assert_eq!(
            terminal_safe(".text \"quoted\" 'x'"),
            ".text \"quoted\" 'x'"
        );
        assert_eq!(terminal_safe("固件 main.o"), "固件 main.o");
    }

    #[test]
    fn bidi_and_invisible_characters_and_the_backslash_are_escaped() {
        // Review S2-1 of 4cbdf74.
        assert_eq!(terminal_safe("lib\u{202e}o.a"), r"lib\u{202e}o.a");
        assert_eq!(terminal_safe("a\u{200b}b\u{feff}"), r"a\u{200b}b\u{feff}");
        assert_eq!(terminal_safe("x\u{2066}y\u{2069}"), r"x\u{2066}y\u{2069}");
        assert_eq!(terminal_safe("p\u{2028}q"), r"p\u{2028}q");
        // Re-review R1 of dc58c21: the Arabic letter mark, the soft hyphen and the Mongolian vowel
        // separator are format characters too.
        assert_eq!(terminal_safe("a\u{61c}b"), r"a\u{61c}b");
        assert_eq!(terminal_safe("soft\u{ad}hy"), r"soft\u{ad}hy");
        assert_eq!(terminal_safe("m\u{180e}n"), r"m\u{180e}n");
        assert_eq!(
            terminal_safe(r"fake\u{1b}"),
            r"fake\\u{1b}",
            "a literal backslash cannot pass for an escaped ESC"
        );
    }
}
