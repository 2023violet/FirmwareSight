//! Inline attribution in the reports (ADR-0046 D11-1): the `diff:2` `inlining` object, and the text and
//! Markdown sections of `analyze` and `diff`.
//!
//! A side without DWARF is named with its reason and its numbers are absent, never 0. When neither side of
//! a comparison has DWARF, nothing is added: a report reads exactly as before.

use serde::Serialize;

use firmwaresight_core::domain::inlining::{
    FunctionInlineChange, InlineAttribution, InlineDiff, SideSplit, SideState,
};

use crate::text;

/// How many functions the `analyze` section lists.
const ANALYZE_LISTED: usize = 10;
/// How many inlined functions an `analyze` row names.
const ANALYZE_ORIGINS: usize = 3;
/// What "unknown" means in the comparison tables.
const UNKNOWN_LEGEND: &str = "\"unknown\" is a side that is not split: it has no DWARF, lacks the \
                              function, or its DWARF does not cover the function.";

/// One side's DWARF state.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineSideDto {
    /// `available` or `unavailable`.
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl InlineSideDto {
    pub(crate) fn from_state(state: &SideState) -> Self {
        match state {
            SideState::Available => Self {
                state: "available",
                reason: None,
            },
            SideState::Unavailable { reason } => Self {
                state: "unavailable",
                reason: Some(reason.clone()),
            },
        }
    }
}

/// One side of a function, split.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitDto {
    pub size: u64,
    pub own: u64,
    pub inlined: u64,
}

impl SplitDto {
    fn from_split(split: &SideSplit) -> Self {
        Self {
            size: split.size,
            own: split.own,
            inlined: split.inlined,
        }
    }
}

/// One inlined function's bytes on each side; `null` where the side is not split.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginChangeDto {
    pub origin: String,
    pub base: Option<u64>,
    pub target: Option<u64>,
}

/// One changed function.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionInlineDto {
    pub name: String,
    /// The comparison's size change for this function, as in its symbol row; `null` where unknown.
    pub size_delta: Option<i64>,
    /// `null` where the side has no DWARF, lacks the function, or DWARF does not cover it.
    pub base: Option<SplitDto>,
    pub target: Option<SplitDto>,
    pub origins: Vec<OriginChangeDto>,
    pub omitted_origins: usize,
}

/// The `inlining` object of a `diff:2` document (ADR-0046 D11-1). Additive within major 2: present only
/// when at least one side has DWARF.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InliningDto {
    /// Where the split comes from. Always `dwarf`.
    pub source: &'static str,
    pub base: InlineSideDto,
    pub target: InlineSideDto,
    pub functions: Vec<FunctionInlineDto>,
    pub omitted_functions: usize,
}

impl InliningDto {
    /// `None` when neither side has DWARF.
    #[must_use]
    pub fn from_diff(diff: &InlineDiff) -> Option<Self> {
        diff.any_available().then(|| Self {
            source: "dwarf",
            base: InlineSideDto::from_state(&diff.base),
            target: InlineSideDto::from_state(&diff.target),
            functions: diff
                .functions
                .iter()
                .map(|change| FunctionInlineDto {
                    name: change.name.clone(),
                    size_delta: change.size_delta,
                    base: change.base.as_ref().map(SplitDto::from_split),
                    target: change.target.as_ref().map(SplitDto::from_split),
                    origins: change
                        .origins
                        .iter()
                        .map(|origin| OriginChangeDto {
                            origin: origin.origin.clone(),
                            base: origin.base,
                            target: origin.target,
                        })
                        .collect(),
                    omitted_origins: change.omitted_origins,
                })
                .collect(),
            omitted_functions: diff.omitted_functions,
        })
    }
}

fn delta(base: Option<u64>, target: Option<u64>) -> String {
    match (base, target) {
        (Some(base), Some(target)) => {
            let change = i128::from(target) - i128::from(base);
            if change > 0 {
                format!("+{change} B")
            } else {
                format!("{change} B")
            }
        }
        _ => "unknown".to_owned(),
    }
}

fn signed(delta: Option<i64>) -> String {
    match delta {
        Some(change) if change > 0 => format!("+{change} B"),
        Some(change) => format!("{change} B"),
        None => "unknown".to_owned(),
    }
}

fn side_word(state: &SideState) -> String {
    match state {
        SideState::Available => "available".to_owned(),
        SideState::Unavailable { reason } => format!("not available ({reason})"),
    }
}

fn amount(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "unknown".to_owned(), |bytes| format!("{bytes} B"))
}

fn part(change: &FunctionInlineChange, pick: fn(&SideSplit) -> u64) -> (Option<u64>, Option<u64>) {
    (
        change.base.as_ref().map(pick),
        change.target.as_ref().map(pick),
    )
}

/// The `diff` text section. Empty when neither side has DWARF.
#[must_use]
pub fn render_diff(diff: &InlineDiff) -> String {
    if !diff.any_available() {
        return String::new();
    }
    let mut out = text::heading("Inlining (DWARF)");
    out.push_str(&text::wrap(
        &format!(
            "base: {} · target: {}",
            side_word(&diff.base),
            side_word(&diff.target)
        ),
        "  ",
        "    ",
    ));
    out.push_str(&text::wrap(
        &format!(
            "Each changed function's size change, split into its own code and the code inlined into \
             it. {UNKNOWN_LEGEND}"
        ),
        "  ",
        "  ",
    ));
    if diff.functions.is_empty() {
        out.push_str("  No changed function holds inlined code on either side.\n");
        return out;
    }
    out.push_str(&format!(
        "  {:<34} {:>11} {:>11} {:>11}\n",
        "Function", "Size Δ", "Own Δ", "Inlined Δ"
    ));
    for change in &diff.functions {
        let (own_b, own_t) = part(change, |s| s.own);
        let (in_b, in_t) = part(change, |s| s.inlined);
        out.push_str(&format!(
            "  {:<34} {:>11} {:>11} {:>11}\n",
            clip(&printable(&change.name), 34),
            signed(change.size_delta),
            delta(own_b, own_t),
            delta(in_b, in_t)
        ));
        for origin in &change.origins {
            out.push_str(&format!(
                "      {:<30} {} → {}\n",
                clip(&printable(&origin.origin), 30),
                amount(origin.base),
                amount(origin.target)
            ));
        }
        if change.omitted_origins > 0 {
            out.push_str(&format!(
                "      {} more inlined function(s) not listed\n",
                change.omitted_origins
            ));
        }
    }
    if diff.omitted_functions > 0 {
        out.push_str(&format!(
            "  {} more changed function(s) with inlined code not listed\n",
            diff.omitted_functions
        ));
    }
    out
}

/// The `diff` Markdown section. Empty when neither side has DWARF.
#[must_use]
pub fn markdown_diff(diff: &InlineDiff) -> String {
    if !diff.any_available() {
        return String::new();
    }
    let mut out = String::from("\n## Inlining (DWARF)\n\n");
    out.push_str(&format!(
        "Base: {}. Target: {}.\n\n",
        md_escape(&side_word(&diff.base)),
        md_escape(&side_word(&diff.target))
    ));
    if diff.functions.is_empty() {
        out.push_str("No changed function holds inlined code on either side.\n");
        return out;
    }
    out.push_str(UNKNOWN_LEGEND);
    out.push_str("\n\n");
    out.push_str("| Function | Size Δ | Own Δ | Inlined Δ | Inlined functions (base → target) |\n");
    out.push_str("|---|---:|---:|---:|---|\n");
    for change in &diff.functions {
        let (own_b, own_t) = part(change, |s| s.own);
        let (in_b, in_t) = part(change, |s| s.inlined);
        let mut origins: Vec<String> = change
            .origins
            .iter()
            .map(|origin| {
                format!(
                    "`{}` {} → {}",
                    md_name(&origin.origin),
                    amount(origin.base),
                    amount(origin.target)
                )
            })
            .collect();
        if change.omitted_origins > 0 {
            origins.push(format!("{} more", change.omitted_origins));
        }
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            md_name(&change.name),
            signed(change.size_delta),
            delta(own_b, own_t),
            delta(in_b, in_t),
            origins.join("; ")
        ));
    }
    if diff.omitted_functions > 0 {
        out.push_str(&format!(
            "\n{} more changed function(s) with inlined code are not listed.\n",
            diff.omitted_functions
        ));
    }
    out
}

/// The `analyze` text section. Empty without DWARF; the caller says why on stderr.
#[must_use]
pub fn render_analysis(attribution: &InlineAttribution) -> String {
    let InlineAttribution::Available {
        functions,
        unattributed_functions,
        unattributed_bytes,
        function_bytes,
        sites_without_code,
        unresolved_origins,
        ..
    } = attribution
    else {
        return String::new();
    };
    let inlined: u64 = functions.iter().map(|f| f.inlined).sum();
    let holding = functions.iter().filter(|f| f.inlined > 0).count();
    let mut out = text::heading("Inlining (DWARF)");
    let share = if *function_bytes > 0 {
        format!(
            " ({:.1} %)",
            100.0 * inlined as f64 / *function_bytes as f64
        )
    } else {
        String::new()
    };
    out.push_str(&text::wrap(
        &format!(
            "{inlined} of {function_bytes} function bytes{share} are code inlined into {holding} function(s)."
        ),
        "  ",
        "  ",
    ));
    if *unattributed_functions > 0 {
        out.push_str(&text::wrap(
            &format!(
                "{unattributed_functions} function(s), {unattributed_bytes} bytes, have no DWARF and are not split."
            ),
            "  ",
            "  ",
        ));
    }
    if *sites_without_code > 0 || *unresolved_origins > 0 {
        out.push_str(&text::wrap(
            &format!(
                "{sites_without_code} inline record(s) left no code; {unresolved_origins} name no function."
            ),
            "  ",
            "  ",
        ));
    }
    let mut largest: Vec<_> = functions.iter().filter(|f| f.inlined > 0).collect();
    largest.sort_by(|a, b| b.inlined.cmp(&a.inlined).then_with(|| a.name.cmp(&b.name)));
    for function in largest.iter().take(ANALYZE_LISTED) {
        let names: Vec<String> = function
            .origins
            .iter()
            .take(ANALYZE_ORIGINS)
            .map(|origin| format!("{} {} B", printable(&origin.origin), origin.bytes))
            .collect();
        let more = function.origins.len().saturating_sub(ANALYZE_ORIGINS);
        let tail = if more > 0 {
            format!(", {more} more")
        } else {
            String::new()
        };
        out.push_str(&text::wrap(
            &format!(
                "{}: {} of {} B inlined: {}{tail}",
                printable(&function.name),
                function.inlined,
                function.size,
                names.join(", ")
            ),
            "  ",
            "      ",
        ));
    }
    if largest.len() > ANALYZE_LISTED {
        out.push_str(&format!(
            "  {} more function(s) hold inlined code\n",
            largest.len() - ANALYZE_LISTED
        ));
    }
    out
}

pub(crate) fn clip(value: &str, width: usize) -> String {
    if value.chars().count() <= width {
        value.to_owned()
    } else {
        let mut out: String = value.chars().take(width - 1).collect();
        out.push('…');
        out
    }
}

pub(crate) fn md_escape(value: &str) -> String {
    value.replace('|', "\\|")
}

/// A name read from DWARF, which is untrusted input: control characters cannot reach a terminal or a
/// table row.
pub(crate) fn printable(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// A name inside a Markdown code span in a table cell: `operator|` must not open a column.
pub(crate) fn md_name(value: &str) -> String {
    md_escape(&printable(value)).replace('`', "'")
}

#[cfg(test)]
mod tests {
    use super::*;
    use firmwaresight_core::domain::inlining::OriginChange;

    #[test]
    fn names_from_dwarf_cannot_break_a_table_or_a_terminal() {
        let diff = InlineDiff {
            base: SideState::Available,
            target: SideState::Available,
            functions: vec![FunctionInlineChange {
                name: "operator|".to_owned(),
                size_delta: Some(4),
                base: Some(SideSplit {
                    size: 8,
                    own: 8,
                    inlined: 0,
                }),
                target: Some(SideSplit {
                    size: 12,
                    own: 8,
                    inlined: 4,
                }),
                origins: vec![OriginChange {
                    origin: "evil\n| x |\u{1b}[2J".to_owned(),
                    base: Some(0),
                    target: Some(4),
                }],
                omitted_origins: 0,
            }],
            omitted_functions: 0,
        };
        let markdown = markdown_diff(&diff);
        let row = markdown
            .lines()
            .find(|line| line.contains("operator"))
            .expect("row");
        // Five columns: six unescaped borders, none added by a name.
        let borders = row.replace("\\|", "").matches('|').count();
        assert_eq!(borders, 6, "{row}");
        assert!(!markdown.contains('\u{1b}'));
        assert!(!render_diff(&diff).contains('\u{1b}'));
    }
}
