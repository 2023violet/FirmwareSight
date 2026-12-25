//! Source files inside LTO partitions in the reports (ADR-0049 D6): the `sources` object of `diff:2`, and the
//! text, Markdown and HTML sections of `analyze` and `diff`.
//!
//! Every byte and every delta is Core's. When no side has partitions nothing is added, so such a report reads
//! exactly as before; a side that has them and cannot be split says why.

use serde::Serialize;

use firmwaresight_core::domain::sources::{
    SourceBytes, SourceChange, SourceDiff, SourceSplit, SourceTable,
};

use crate::diff_render::{escape_html, terminal_safe};
use crate::markdown::{cell_code, escape};
use crate::text;

const TITLE: &str = "Source files in LTO partitions (DWARF) [derived]";
/// How many files `analyze` lists without `--objects`.
const ANALYZE_LISTED: usize = 10;
/// How many changed files a rendered comparison lists. The JSON document has them all.
const DIFF_LISTED: usize = 30;
const RULE: &str =
    "Code counts for the file it was written in, also where it was inlined elsewhere.";
const EVIDENCE: &str = "The linker MAP records partitions, not files; the split comes from DWARF.";

/// Bytes charged to each budget; `null` is Unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceBytesDto {
    pub nonvolatile: Option<u64>,
    pub runtime_ram: Option<u64>,
}

impl SourceBytesDto {
    const fn from_bytes(bytes: SourceBytes) -> Self {
        Self {
            nonvolatile: bytes.nonvolatile,
            runtime_ram: bytes.runtime_ram,
        }
    }
}

/// A change of each budget; `null` where a side's figure is Unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDeltaDto {
    pub nonvolatile: Option<i64>,
    pub runtime_ram: Option<i64>,
}

/// One side's partitions as a whole.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSideDto {
    /// `available`, `unavailable`, or `no_partitions`.
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// How many files hold a partition byte; `null` unless the side is split, as are the two figures below.
    pub files: Option<usize>,
    /// The bytes no file is named for.
    pub unattributed: Option<SourceBytesDto>,
    /// The `LTO partitions` row of the object table: the files and `unattributed` together.
    pub total: Option<SourceBytesDto>,
}

impl SourceSideDto {
    fn from_split(split: &SourceSplit) -> Self {
        let (state, reason, table) = match split {
            SourceSplit::NoPartitions { reason } => ("no_partitions", Some(reason.clone()), None),
            SourceSplit::Unavailable { reason } => ("unavailable", Some(reason.clone()), None),
            SourceSplit::Available(table) => ("available", None, Some(table)),
        };
        Self {
            state,
            reason,
            files: table.map(|table| table.files.len()),
            unattributed: table.map(|table| SourceBytesDto::from_bytes(table.unattributed)),
            total: table.map(|table| SourceBytesDto::from_bytes(table.total)),
        }
    }

    fn describe(&self) -> String {
        match &self.reason {
            Some(reason) => format!("not available ({reason})"),
            None => format!("{} file(s)", self.files.unwrap_or_default()),
        }
    }
}

/// One changed file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceChangeDto {
    pub name: String,
    /// `null` when the file holds no partition byte on this side: not named there, never 0.
    pub base: Option<SourceBytesDto>,
    pub target: Option<SourceBytesDto>,
    pub delta: SourceDeltaDto,
}

impl SourceChangeDto {
    fn from_change(change: &SourceChange) -> Self {
        Self {
            name: change.name.clone(),
            base: change.base.map(SourceBytesDto::from_bytes),
            target: change.target.map(SourceBytesDto::from_bytes),
            delta: SourceDeltaDto {
                nonvolatile: change.nonvolatile_delta(),
                runtime_ram: change.runtime_ram_delta(),
            },
        }
    }
}

/// The `sources` object of a `diff:2` document (ADR-0049 D6). Additive within major 2: present only when at
/// least one side has LTO partitions.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcesDto {
    /// Always `derived`: observed addresses, and a rule that assigns them.
    pub classification: &'static str,
    /// Where the split comes from. Always `dwarf`.
    pub source: &'static str,
    pub base: SourceSideDto,
    pub target: SourceSideDto,
    /// Every file whose bytes changed, largest change first. Empty unless both sides are split.
    pub files: Vec<SourceChangeDto>,
    pub unchanged_files: usize,
}

impl SourcesDto {
    /// `None` when neither side has LTO partitions.
    #[must_use]
    pub fn from_diff(diff: &SourceDiff) -> Option<Self> {
        diff.any_partitions().then(|| Self {
            classification: "derived",
            source: "dwarf",
            base: SourceSideDto::from_split(&diff.base),
            target: SourceSideDto::from_split(&diff.target),
            files: diff
                .files
                .iter()
                .map(SourceChangeDto::from_change)
                .collect(),
            unchanged_files: diff.unchanged_files,
        })
    }

    fn compared(&self) -> bool {
        self.base.total.is_some() && self.target.total.is_some()
    }

    /// The listed files, and the rest as a count and a sum, so a list cut short still adds up.
    fn listed(&self) -> (&[SourceChangeDto], Option<(usize, SourceDeltaDto)>) {
        let (listed, rest) = self.files.split_at(self.files.len().min(DIFF_LISTED));
        let rest = (!rest.is_empty()).then(|| {
            (
                rest.len(),
                SourceDeltaDto {
                    nonvolatile: rest.iter().map(|file| file.delta.nonvolatile).sum(),
                    runtime_ram: rest.iter().map(|file| file.delta.runtime_ram).sum(),
                },
            )
        });
        (listed, rest)
    }
}

fn amount(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "unknown".to_owned(), |bytes| format!("{bytes} bytes"))
}

fn signed(delta: Option<i64>) -> String {
    match delta {
        Some(change) if change > 0 => format!("+{change} bytes"),
        Some(change) => format!("{change} bytes"),
        None => "unknown".to_owned(),
    }
}

/// One budget of one file on both sides.
fn sides(change: &SourceChangeDto, pick: fn(&SourceBytesDto) -> Option<u64>) -> String {
    let side = |bytes: &Option<SourceBytesDto>| {
        bytes
            .as_ref()
            .map_or_else(|| "not named".to_owned(), |bytes| amount(pick(bytes)))
    };
    format!("{} → {}", side(&change.base), side(&change.target))
}

fn line(flash: &str, ram: &str, name: &str) -> String {
    format!("  {flash:>16}  {ram:>14}  {name}\n")
}

/// The `analyze` text block (ADR-0049 D6). Empty without partitions; `all` lists every file.
#[must_use]
pub fn render_analysis(split: &SourceSplit, all: bool) -> String {
    let table: &SourceTable = match split {
        SourceSplit::NoPartitions { .. } => return String::new(),
        SourceSplit::Unavailable { reason } => {
            let mut out = text::heading(TITLE);
            out.push_str(&text::wrap(
                &format!("not available: {reason}"),
                "  ",
                "    ",
            ));
            return out;
        }
        SourceSplit::Available(table) => table,
    };
    let mut out = text::heading(TITLE);
    out.push_str(&text::wrap(&format!("{RULE} {EVIDENCE}"), "  ", "  "));
    out.push_str(&line("Flash", "RAM", "File"));
    let shown = if all {
        table.files.len()
    } else {
        table.files.len().min(ANALYZE_LISTED)
    };
    let (listed, rest) = table.files.split_at(shown);
    for file in listed {
        out.push_str(&line(
            &amount(file.bytes.nonvolatile),
            &amount(file.bytes.runtime_ram),
            &terminal_safe(&file.name),
        ));
    }
    if !rest.is_empty() {
        out.push_str(&format!(
            "  {} more file(s): {} Flash, {} RAM\n",
            rest.len(),
            amount(rest.iter().map(|file| file.bytes.nonvolatile).sum()),
            amount(rest.iter().map(|file| file.bytes.runtime_ram).sum())
        ));
    }
    out.push_str(&line(
        &amount(table.unattributed.nonvolatile),
        &amount(table.unattributed.runtime_ram),
        "not attributed",
    ));
    out
}

/// The changes of the two rows that are not files: the remainder, and the whole they add up to.
fn whole(sources: &SourcesDto, pick: fn(&SourceSideDto) -> Option<SourceBytesDto>) -> [String; 2] {
    let side = |side: &SourceSideDto, budget: fn(&SourceBytesDto) -> Option<u64>| {
        pick(side).as_ref().and_then(budget)
    };
    [
        (|bytes: &SourceBytesDto| bytes.nonvolatile) as fn(&SourceBytesDto) -> Option<u64>,
        |bytes: &SourceBytesDto| bytes.runtime_ram,
    ]
    .map(|budget| {
        let change = side(&sources.base, budget)
            .zip(side(&sources.target, budget))
            .and_then(|(base, target)| i64::try_from(i128::from(target) - i128::from(base)).ok());
        signed(change)
    })
}

const NO_CHANGE: &str = "No source file's bytes changed.";

/// The `diff` text block. Empty when neither side has partitions.
#[must_use]
pub fn render_diff(sources: Option<&SourcesDto>) -> String {
    let Some(sources) = sources else {
        return String::new();
    };
    let mut out = text::heading(TITLE);
    out.push_str(&text::wrap(
        &format!(
            "base: {} · target: {}",
            sources.base.describe(),
            sources.target.describe()
        ),
        "  ",
        "    ",
    ));
    if !sources.compared() {
        return out;
    }
    out.push_str(&text::wrap(&format!("{RULE} {EVIDENCE}"), "  ", "  "));
    out.push_str(&line("Flash Δ", "RAM Δ", "File"));
    let (listed, rest) = sources.listed();
    for file in listed {
        let note = match (&file.base, &file.target) {
            (None, _) => " (not named in the base)",
            (_, None) => " (not named in the target)",
            _ => "",
        };
        out.push_str(&line(
            &signed(file.delta.nonvolatile),
            &signed(file.delta.runtime_ram),
            &format!("{}{note}", terminal_safe(&file.name)),
        ));
    }
    if listed.is_empty() {
        out.push_str(&format!("  {NO_CHANGE}\n"));
    }
    if let Some((count, delta)) = rest {
        out.push_str(&format!(
            "  {count} more changed file(s): {} Flash, {} RAM\n",
            signed(delta.nonvolatile),
            signed(delta.runtime_ram)
        ));
    }
    let [flash, ram] = whole(sources, |side| side.unattributed);
    out.push_str(&line(&flash, &ram, "not attributed"));
    let [flash, ram] = whole(sources, |side| side.total);
    out.push_str(&line(&flash, &ram, "all LTO partitions"));
    out.push_str(&format!(
        "  {} file(s) unchanged\n",
        sources.unchanged_files
    ));
    out
}

/// The `diff` Markdown section. Empty when neither side has partitions.
#[must_use]
pub fn markdown_diff(sources: Option<&SourcesDto>) -> String {
    let Some(sources) = sources else {
        return String::new();
    };
    let mut out =
        String::from("\n## Source files in LTO partitions (DWARF)\n\nClassification: derived. ");
    out.push_str(&format!(
        "Base: {}. Target: {}.\n",
        escape(&sources.base.describe()),
        escape(&sources.target.describe())
    ));
    if !sources.compared() {
        return out;
    }
    out.push_str(&format!("\n{RULE} {EVIDENCE}\n\n"));
    out.push_str("| File | Flash (base → target) | Flash Δ | RAM (base → target) | RAM Δ |\n");
    out.push_str("|---|---:|---:|---:|---:|\n");
    let (listed, rest) = sources.listed();
    for file in listed {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            cell_code(&file.name),
            sides(file, |bytes| bytes.nonvolatile),
            signed(file.delta.nonvolatile),
            sides(file, |bytes| bytes.runtime_ram),
            signed(file.delta.runtime_ram)
        ));
    }
    if let Some((count, delta)) = rest {
        out.push_str(&format!(
            "| {count} more changed file(s) | | {} | | {} |\n",
            signed(delta.nonvolatile),
            signed(delta.runtime_ram)
        ));
    }
    let [flash, ram] = whole(sources, |side| side.unattributed);
    out.push_str(&format!("| not attributed | | {flash} | | {ram} |\n"));
    let [flash, ram] = whole(sources, |side| side.total);
    out.push_str(&format!("| all LTO partitions | | {flash} | | {ram} |\n"));
    if listed.is_empty() {
        out.push_str(&format!("\n{NO_CHANGE}"));
    }
    out.push_str(&format!(
        "\n{} file(s) unchanged.\n",
        sources.unchanged_files
    ));
    out
}

/// The section of the detailed HTML report. Empty when neither side has partitions.
#[must_use]
pub(crate) fn html_diff(sources: Option<&SourcesDto>) -> String {
    let Some(sources) = sources else {
        return String::new();
    };
    let mut out = String::from("<h2>Source files in LTO partitions</h2>\n");
    out.push_str(&format!(
        "<p class=\"meta\">Derived from DWARF. Base: {}. Target: {}.</p>\n",
        escape_html(&sources.base.describe()),
        escape_html(&sources.target.describe())
    ));
    if !sources.compared() {
        return out;
    }
    out.push_str(&format!("<p class=\"meta\">{RULE} {EVIDENCE}</p>\n"));
    out.push_str(
        "<table>\n<thead><tr><th scope=\"col\">File</th>\
         <th scope=\"col\" class=\"num\">Flash (base &rarr; target)</th><th scope=\"col\" class=\"num\">Flash delta</th>\
         <th scope=\"col\" class=\"num\">RAM (base &rarr; target)</th><th scope=\"col\" class=\"num\">RAM delta</th>\
         </tr></thead>\n<tbody>\n",
    );
    let row = |name: &str, cells: [&str; 4]| {
        let mut row = format!("<tr>{name}");
        for cell in cells {
            row.push_str(&format!("<td class=\"num\">{cell}</td>"));
        }
        row.push_str("</tr>\n");
        row
    };
    let (listed, rest) = sources.listed();
    for file in listed {
        out.push_str(&row(
            &format!(
                "<td class=\"mono\">{}</td>",
                escape_html(&terminal_safe(&file.name))
            ),
            [
                &sides(file, |bytes| bytes.nonvolatile),
                &signed(file.delta.nonvolatile),
                &sides(file, |bytes| bytes.runtime_ram),
                &signed(file.delta.runtime_ram),
            ],
        ));
    }
    if let Some((count, delta)) = rest {
        out.push_str(&row(
            &format!("<td>{count} more changed file(s)</td>"),
            [
                "",
                &signed(delta.nonvolatile),
                "",
                &signed(delta.runtime_ram),
            ],
        ));
    }
    for (name, [flash, ram]) in [
        ("not attributed", whole(sources, |side| side.unattributed)),
        ("all LTO partitions", whole(sources, |side| side.total)),
    ] {
        out.push_str(&row(&format!("<td>{name}</td>"), ["", &flash, "", &ram]));
    }
    out.push_str("</tbody>\n</table>\n");
    if listed.is_empty() {
        out.push_str(&format!("<p class=\"empty\">{NO_CHANGE}</p>\n"));
    }
    out.push_str(&format!(
        "<p class=\"meta\">{} file(s) unchanged.</p>\n",
        sources.unchanged_files
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use firmwaresight_core::domain::sources::{SourceFile, compare};

    fn split(files: &[(String, u64)]) -> SourceSplit {
        let bytes = |nonvolatile: u64| SourceBytes {
            nonvolatile: Some(nonvolatile),
            runtime_ram: Some(0),
        };
        SourceSplit::Available(SourceTable {
            files: files
                .iter()
                .map(|(name, size)| SourceFile {
                    name: name.clone(),
                    bytes: bytes(*size),
                })
                .collect(),
            unattributed: bytes(1),
            total: bytes(files.iter().map(|(_, size)| size).sum::<u64>() + 1),
        })
    }

    #[test]
    fn a_list_cut_short_counts_the_rest_and_the_document_has_them_all() {
        let named = |size: u64| -> Vec<(String, u64)> {
            (0..33).map(|n| (format!("f{n:02}.c"), size + n)).collect()
        };
        let base: Vec<(String, u64)> = named(10).into_iter().map(|(n, _)| (n, 10)).collect();
        let (base, target) = (split(&base), split(&named(11)));
        // f00.c grew by 1 byte, f32.c by 33: the three smallest changes are 1, 2 and 3 bytes.
        let dto = SourcesDto::from_diff(&compare(base, target.clone())).expect("partitions");
        assert_eq!(dto.files.len(), 33);
        let report = render_diff(Some(&dto));
        assert!(report.contains("  3 more changed file(s): +6 bytes Flash, 0 bytes RAM\n"));
        assert!(!report.contains("f02.c") && report.contains("f03.c"));
        assert!(
            markdown_diff(Some(&dto))
                .contains("| 3 more changed file(s) | | +6 bytes | | 0 bytes |")
        );
        assert!(html_diff(Some(&dto)).contains("<td>3 more changed file(s)</td>"));

        let short = render_analysis(&target, false);
        assert_eq!(short.matches(".c\n").count(), 10);
        assert!(short.contains("  23 more file(s): "), "{short}");
        let all = render_analysis(&target, true);
        assert_eq!(all.matches(".c\n").count(), 33);
        assert!(!all.contains("more file(s)"));
    }

    #[test]
    fn a_name_from_dwarf_cannot_break_a_report() {
        let evil = "a|<b>\u{1b}[2J`\u{202e}.c".to_owned();
        let dto = SourcesDto::from_diff(&compare(split(&[]), split(&[(evil.clone(), 4)])))
            .expect("partitions");
        let markdown = markdown_diff(Some(&dto));
        let row = markdown
            .lines()
            .find(|line| line.contains("[2J"))
            .expect("row");
        assert_eq!(row.replace("\\|", "").matches('|').count(), 6, "{row}");
        assert!(row.contains("not named → 4 bytes"));
        for output in [
            render_diff(Some(&dto)),
            markdown,
            html_diff(Some(&dto)),
            render_analysis(&split(&[(evil, 4)]), false),
        ] {
            assert!(!output.contains(['\u{1b}', '\u{202e}']), "{output}");
        }
        assert!(!html_diff(Some(&dto)).contains("<b>"));
    }
}
