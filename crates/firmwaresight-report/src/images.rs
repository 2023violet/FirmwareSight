//! Multi-image outputs (ADR-0045 D6): one row per `[[images]]` entry, rendered as a text table, the portable
//! `images:1` document, a summary block, one Markdown file and, for `gate`, one JUnit suite per image.
//!
//! The CLI judges each image with the single-image pipeline and hands this module finished rows. Nothing here
//! compares, recomputes or reorders: a row is printed the way it arrived, in config order. Each row carries
//! only entry names, file names and the single-image documents, so no output names a root or a host path.

use serde::Serialize;
pub use serde_json::Value;

use firmwaresight_core::domain::build_snapshot::BuildSnapshot;
use firmwaresight_core::domain::diff::{ByteChange, DiffResult};
use firmwaresight_core::domain::provenance::Freshness;

use crate::diff::{DiffResultDto, FreshnessDto, FreshnessPairDto};
use crate::diff_render::verdict_word;
use crate::dto::{AnalyzeResultDto, BudgetDto};
use crate::gate::{GateFindingDto, GateResultsDto};
use crate::markdown::{cell_code, delta_text, escape};
use crate::summary::{MARKER, details, footer, short, summary_cell};

/// The stable URN of the multi-image document.
pub const IMAGES_SCHEMA_ID: &str = "urn:firmwaresight:schema:images:1";

/// The major version this build emits.
pub const IMAGES_SCHEMA_VERSION: u32 = 1;

/// Which verb produced the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImagesVerb {
    Analyze,
    Diff,
    Gate,
}

/// The Gate rules whose facts are observed once per run and shared by every image (ADR-0045 D4): Git and the
/// Release Notes. Every other rule depends on the image.
pub const PROJECT_WIDE_RULES: [&str; 4] = [
    "git.clean",
    "release.commit_matches_expected",
    "release.version_matches_policy",
    "release.notes",
];

/// Whether a finding is one of [`PROJECT_WIDE_RULES`].
#[must_use]
pub fn is_project_wide(finding: &GateFindingDto) -> bool {
    PROJECT_WIDE_RULES.contains(&finding.rule_id.as_str())
}

/// What became of one image (ADR-0045 D2, D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ImageStatus {
    /// Judged; the row carries its document.
    Ok,
    /// The declared ELF is not under the root.
    Missing,
    /// The ELF is there but could not be analyzed.
    Unreadable,
    /// `diff`, `gate`: the image is new in this build tree; there is no base at the same path. A `gate` row
    /// is still judged, with growth unknown.
    NoBaseline,
    /// `diff`, `gate`: base and target are the same bytes. A `diff` row carries the image's analysis; a
    /// `gate` row is judged with Core's zero growth. A single run refuses this; in a set it is ordinary.
    Unchanged,
    /// Judged, but its embedded `config=` names another configuration than its entry.
    ConfigMismatch,
}

impl ImageStatus {
    /// The printed and serialized word.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Missing => "missing",
            Self::Unreadable => "unreadable",
            Self::NoBaseline => "noBaseline",
            Self::Unchanged => "unchanged",
            Self::ConfigMismatch => "configMismatch",
        }
    }

    /// Whether the image was never judged, which makes the run exit 3 (ADR-0045 D7).
    #[must_use]
    pub const fn is_incomplete(self) -> bool {
        matches!(self, Self::Missing | Self::Unreadable)
    }
}

/// One image as every output shows it.
#[derive(Debug, Clone)]
pub struct ImageRow {
    /// The `[[images]]` entry name.
    pub name: String,
    /// The leaf of the entry's ELF path.
    pub file_name: String,
    pub status: ImageStatus,
    /// Why the row is not `ok`; `None` for `ok`.
    pub reason: Option<String>,
    /// The verb's single-image portable document: `analysis:1` for `analyze`, `diff:2` for `diff`,
    /// `gate-results:1` for `gate`.
    pub document: Option<Value>,
    /// `noBaseline` and `unchanged`: the judged image's `analysis:1` document, so its sizes are not lost.
    pub analysis: Option<Value>,
    /// The Flash and RAM table cells.
    pub flash: String,
    pub ram: String,
    /// `diff` with an expected commit: the freshness cell.
    pub freshness: Option<String>,
    /// `noBaseline` and `unchanged` with an expected commit: the verdicts a diff document would have carried.
    pub freshness_pair: Option<FreshnessPairDto>,
    /// The single-image human report, printed below the table.
    pub text: Option<String>,
    /// The single-image Markdown report, a section of `--markdown`.
    pub markdown: Option<String>,
    /// `diff`: the summary details below the table (movers, warnings, freshness).
    pub summary: Option<String>,
    /// `gate`: the image's Gate document, for the verdict cell, the summary and JUnit.
    pub gate: Option<GateResultsDto>,
}

impl ImageRow {
    /// A row with no judged document: `missing` or `unreadable`.
    #[must_use]
    pub fn unjudged(name: &str, file_name: &str, status: ImageStatus, reason: String) -> Self {
        Self {
            name: name.to_owned(),
            file_name: file_name.to_owned(),
            status,
            reason: Some(reason),
            document: None,
            analysis: None,
            flash: "—".to_owned(),
            ram: "—".to_owned(),
            freshness: None,
            freshness_pair: None,
            text: None,
            markdown: None,
            summary: None,
            gate: None,
        }
    }

    /// The Gate verdict of a judged `gate` row, naming its accepted reviews (ADR-0047 D4).
    #[must_use]
    pub fn verdict(&self) -> Option<String> {
        self.gate.as_ref().map(GateResultsDto::verdict)
    }
}

/// An `analyze` budget cell: bytes with their state, or the word *unknown*. Never 0 for unknown.
#[must_use]
pub fn budget_cell(budget: &BudgetDto) -> String {
    match (budget.bytes, budget.state) {
        (Some(bytes), "exact") => format!("{bytes} bytes"),
        (Some(bytes), state) => format!("{bytes} bytes ({state})"),
        (None, _) => "unknown".to_owned(),
    }
}

/// A snapshot's portable `analysis:1` document, as a row carries it.
#[must_use]
pub fn analysis_value(snapshot: &BuildSnapshot) -> Value {
    serde_json::to_value(crate::analysis::AnalysisDocumentDto::from_snapshot(
        snapshot,
        &[],
    ))
    .expect("a portable analysis document always serializes")
}

/// A `diff:2` document, as a row carries it.
#[must_use]
pub fn diff_value(dto: &DiffResultDto) -> Value {
    serde_json::to_value(dto).expect("a diff document always serializes")
}

/// A `gate-results:1` document, as a row carries it: the same value `gate --json` prints for that image.
#[must_use]
pub fn gate_value(dto: &GateResultsDto) -> Value {
    serde_json::to_value(dto).expect("a gate document always serializes")
}

/// The two `analyze` cells of one image.
#[must_use]
pub fn analysis_cells(dto: &AnalyzeResultDto) -> (String, String) {
    (
        budget_cell(&dto.memory.nonvolatile_image_footprint),
        budget_cell(&dto.memory.runtime_ram_footprint),
    )
}

fn change_cell(change: &ByteChange) -> String {
    let side =
        |bytes: Option<u64>| bytes.map_or_else(|| "not present".to_owned(), |b| b.to_string());
    format!(
        "{} → {} ({})",
        side(change.base),
        side(change.target),
        delta_text(change.delta)
    )
}

/// The two `diff` cells of one image: base → target and Δ.
#[must_use]
pub fn diff_cells(result: &DiffResult) -> (String, String) {
    (
        change_cell(&result.memory.nonvolatile),
        change_cell(&result.memory.runtime_ram),
    )
}

/// The freshness cell, one word per side a commit was expected for.
#[must_use]
pub fn freshness_cell(base: Option<&Freshness>, target: Option<&Freshness>) -> Option<String> {
    let words: Vec<String> = [("base", base), ("target", target)]
        .into_iter()
        .filter_map(|(side, freshness)| {
            freshness.map(|f| format!("{side} {}", verdict_word(f.verdict)))
        })
        .collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

/// The verdicts of a row that has no diff document (`noBaseline`, `unchanged`), in the diff document's own
/// shape; `None` when no commit was expected.
#[must_use]
pub fn freshness_pair(
    base: Option<&Freshness>,
    target: Option<&Freshness>,
) -> Option<FreshnessPairDto> {
    (base.is_some() || target.is_some()).then(|| FreshnessPairDto {
        base: base.map(FreshnessDto::from_freshness),
        target: target.map(FreshnessDto::from_freshness),
    })
}

/// The `diff` summary details of one compared image.
#[must_use]
pub fn summary_details(
    result: &DiffResult,
    base: Option<&Freshness>,
    target: Option<&Freshness>,
) -> String {
    let mut out = String::new();
    details(&mut out, result, base, target);
    out
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DocumentDto<'a> {
    schema: &'static str,
    schema_version: u32,
    verb: ImagesVerb,
    images: Vec<RowDto<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RowDto<'a> {
    name: &'a str,
    file_name: &'a str,
    status: ImageStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    analysis: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    freshness: Option<&'a FreshnessPairDto>,
}

/// The portable `images:1` document, compact, with one trailing newline (`--json`).
#[must_use]
pub fn document_json(verb: ImagesVerb, rows: &[ImageRow]) -> String {
    crate::render::document_json(&DocumentDto {
        schema: IMAGES_SCHEMA_ID,
        schema_version: IMAGES_SCHEMA_VERSION,
        verb,
        images: rows
            .iter()
            .map(|row| RowDto {
                name: &row.name,
                file_name: &row.file_name,
                status: row.status,
                reason: row.reason.as_deref(),
                document: row.document.as_ref(),
                analysis: row.analysis.as_ref(),
                freshness: row.freshness_pair.as_ref(),
            })
            .collect(),
    })
}

fn heading(verb: ImagesVerb) -> &'static str {
    match verb {
        ImagesVerb::Analyze => "FirmwareSight · images",
        ImagesVerb::Diff => "FirmwareSight · images · size change",
        ImagesVerb::Gate => "FirmwareSight · images · release Gate",
    }
}

fn status_note(row: &ImageRow) -> String {
    match &row.reason {
        Some(reason) => format!("{}: {}", row.status.as_str(), short(reason)),
        None => row.status.as_str().to_owned(),
    }
}

/// The text table, followed by each judged image's single-image report in config order.
#[must_use]
pub fn render_human(verb: ImagesVerb, rows: &[ImageRow]) -> String {
    let fresh = rows.iter().any(|row| row.freshness.is_some());
    // As wide as the longest verdict, and never narrower than a plain word needs.
    let width = rows
        .iter()
        .filter_map(|row| row.verdict().map(|verdict| verdict.chars().count()))
        .fold(8, usize::max);
    let mut out = format!("{}: {} image(s)\n\n", heading(verb), rows.len());
    for row in rows {
        let verdict = if verb == ImagesVerb::Gate {
            format!("{:<width$} ", row.verdict().as_deref().unwrap_or("—"))
        } else {
            String::new()
        };
        let mut line = format!(
            "  {:<24} {:<14} {verdict}Flash {:<32} RAM {:<32}",
            row.name,
            row.status.as_str(),
            row.flash,
            row.ram
        );
        if fresh {
            line.push_str(&format!(" {}", row.freshness.as_deref().unwrap_or("—")));
        }
        out.push_str(line.trim_end());
        out.push_str(&format!("\n  {:<24} {}\n", "", row.file_name));
        if let Some(reason) = &row.reason {
            out.push_str(&format!("  {:<24} {}\n", "", short(reason)));
        }
    }
    for row in rows {
        if let Some(text) = &row.text {
            out.push_str(&format!("\n== image {} ==\n{text}", row.name));
        }
    }
    out
}

/// `--summary-md` for a multi-image run: one block with the usual marker, the image table, then each compared
/// image's details.
#[must_use]
pub fn summary(verb: ImagesVerb, rows: &[ImageRow]) -> String {
    if verb == ImagesVerb::Gate {
        return gate_summary(rows);
    }
    let fresh = rows.iter().any(|row| row.freshness.is_some());
    let mut out = format!(
        "{MARKER}\n### {} ({} images)\n\n| Image | Status | Flash | RAM |{}\n|---|---|---|---|{}\n",
        heading(verb),
        rows.len(),
        if fresh { " Freshness |" } else { "" },
        if fresh { "---|" } else { "" }
    );
    for row in rows {
        out.push_str(&format!(
            "| {} | {} | {} | {} |",
            cell_code(&short(&row.name)),
            escape(&status_note(row)),
            escape(&row.flash),
            escape(&row.ram)
        ));
        if fresh {
            out.push_str(&format!(
                " {} |",
                escape(row.freshness.as_deref().unwrap_or("—"))
            ));
        }
        out.push('\n');
    }
    for row in rows {
        if let Some(detail) = &row.summary {
            out.push_str(&format!(
                "\n#### {}\n{detail}",
                cell_code(&short(&row.name))
            ));
        }
    }
    footer(&mut out);
    out
}

fn findings_table(out: &mut String, results: &GateResultsDto, findings: &[&GateFindingDto]) {
    out.push_str("\n| Rule | State | Effective | Summary |\n|---|---|---|---|\n");
    for finding in findings {
        out.push_str(&format!(
            "| {} | **{}** | **{}** | {} |\n",
            cell_code(&finding.rule_id),
            finding.state,
            finding.effective_severity,
            summary_cell(results, finding)
        ));
    }
}

fn is_open(finding: &GateFindingDto) -> bool {
    finding.state != "PASS" && finding.state != "N/A"
}

/// `gate --images --summary-md` (ADR-0045 D6): the image table with each verdict, the project-wide findings
/// once, then per image only its own findings that are neither PASS nor N/A.
fn gate_summary(rows: &[ImageRow]) -> String {
    let mut out = format!(
        "{MARKER}\n### {} ({} images)\n\n| Image | Status | Verdict | Flash | RAM |\n|---|---|---|---|---|\n",
        heading(ImagesVerb::Gate),
        rows.len()
    );
    for row in rows {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            cell_code(&short(&row.name)),
            escape(&status_note(row)),
            row.verdict()
                .map_or_else(|| "—".to_owned(), |verdict| format!("**{verdict}**")),
            escape(&row.flash),
            escape(&row.ram)
        ));
    }
    // Git and the Release Notes were observed once and given to every image, so any judged image holds the
    // run's project-wide findings. They are printed once, not once per image.
    if let Some(gate) = rows.iter().find_map(|row| row.gate.as_ref()) {
        let shared: Vec<&GateFindingDto> = gate
            .findings
            .iter()
            .filter(|finding| is_project_wide(finding) && is_open(finding))
            .collect();
        out.push_str("\n**Project-wide** (Git and Release Notes, shared by every image)\n");
        if shared.is_empty() {
            out.push_str("\nNo project-wide finding needs attention.\n");
        } else {
            findings_table(&mut out, gate, &shared);
        }
    }
    for row in rows {
        let Some(gate) = &row.gate else { continue };
        let own: Vec<&GateFindingDto> = gate
            .findings
            .iter()
            .filter(|finding| !is_project_wide(finding) && is_open(finding))
            .collect();
        if own.is_empty() {
            continue;
        }
        out.push_str(&format!("\n#### {}\n", cell_code(&short(&row.name))));
        findings_table(&mut out, gate, &own);
        out.push_str(&format!("\nRun {}\n", cell_code(&gate.run_id)));
    }
    out.push_str("\nPolicy readiness per image, not a certification.\n");
    footer(&mut out);
    out
}

/// `--markdown` for a multi-image run: the table, then each judged image's report as its own section.
#[must_use]
pub fn markdown(verb: ImagesVerb, rows: &[ImageRow]) -> String {
    let mut out = format!(
        "# {}\n\n{} image(s), in the order `firmwaresight.toml` declares them.\n\n| Image | File | Status | Flash | RAM |\n|---|---|---|---|---|\n",
        heading(verb),
        rows.len()
    );
    for row in rows {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            cell_code(&row.name),
            cell_code(&row.file_name),
            escape(&status_note(row)),
            escape(&row.flash),
            escape(&row.ram)
        ));
    }
    for row in rows {
        if let Some(section) = &row.markdown {
            out.push_str(&format!(
                "\n---\n\n## Image {}\n\n{section}",
                cell_code(&row.name)
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, status: ImageStatus) -> ImageRow {
        let mut row = ImageRow::unjudged(name, "fw.elf", status, "reason".to_owned());
        if status == ImageStatus::Ok {
            row.reason = None;
            row.flash = "100 bytes".to_owned();
            row.ram = "unknown".to_owned();
            row.document = Some(serde_json::json!({ "schemaVersion": 2 }));
        }
        row
    }

    #[test]
    fn rows_keep_config_order_and_unknown_stays_a_word() {
        let rows = [row("b", ImageStatus::Ok), row("a", ImageStatus::Missing)];
        let text = render_human(ImagesVerb::Analyze, &rows);
        assert!(text.find("  b ").expect("b") < text.find("  a ").expect("a"));
        assert!(text.contains("unknown"));
        assert!(!text.contains(" 0 bytes"));
    }

    #[test]
    fn the_document_names_its_contract_and_omits_what_a_row_lacks() {
        let doc: Value = serde_json::from_str(&document_json(
            ImagesVerb::Diff,
            &[
                row("res-default", ImageStatus::Ok),
                row("boot", ImageStatus::Missing),
            ],
        ))
        .expect("json");
        assert_eq!(doc["schema"], IMAGES_SCHEMA_ID);
        assert_eq!(doc["verb"], "diff");
        assert!(doc["images"][0].get("reason").is_none());
        assert_eq!(doc["images"][1]["status"], "missing");
        assert!(doc["images"][1].get("document").is_none());
    }

    #[test]
    fn the_summary_carries_the_marker_and_escapes_names() {
        let mut odd = row("x|y", ImageStatus::Ok);
        odd.freshness = Some("base STALE".to_owned());
        let text = summary(ImagesVerb::Diff, &[odd]);
        assert!(text.starts_with(MARKER));
        assert!(text.contains("x\\|y"));
        assert!(text.contains("| Freshness |"));
    }

    #[test]
    fn only_missing_and_unreadable_are_incomplete() {
        assert!(ImageStatus::Missing.is_incomplete());
        assert!(ImageStatus::Unreadable.is_incomplete());
        for status in [
            ImageStatus::Ok,
            ImageStatus::NoBaseline,
            ImageStatus::Unchanged,
            ImageStatus::ConfigMismatch,
        ] {
            assert!(!status.is_incomplete());
        }
    }
}
