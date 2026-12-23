//! RAM reserved by the linker script in the reports (ADR-0048 D4): one line under Runtime RAM in `analyze`
//! and `diff`, and the `memory.scriptReserve` object of `diff:2`.
//!
//! The figure is a part of the runtime RAM total and is never taken out of it. Core decides what is reserved;
//! nothing is added when no build has a reserved section, so such a report reads exactly as before.

use serde::Serialize;

use firmwaresight_core::domain::script_reserve::{ScriptReserve, ScriptReserveDiff};

use crate::markdown::escape;
use crate::render::safe_display_text;

const LABEL: &str = "reserved by the linker script";

/// One section the script reserved.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReservedSectionDto {
    pub name: String,
    pub bytes: u64,
}

/// One side of the comparison.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReserveSideDto {
    /// `reserved`, `none_found` or `unknown`.
    pub state: &'static str,
    /// `null` unless the state is `reserved`: finding none is not a zero.
    pub bytes: Option<u64>,
    pub sections: Vec<ReservedSectionDto>,
    /// Why the side is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl ReserveSideDto {
    fn from_side(side: &ScriptReserve) -> Self {
        let (state, sections, reason) = match side {
            ScriptReserve::Reserved { sections } => ("reserved", sections.as_slice(), None),
            ScriptReserve::NoneFound => ("none_found", [].as_slice(), None),
            ScriptReserve::Unknown { reason } => ("unknown", [].as_slice(), Some(reason.clone())),
        };
        Self {
            state,
            bytes: side.bytes(),
            sections: sections
                .iter()
                .map(|section| ReservedSectionDto {
                    name: section.name.clone(),
                    bytes: section.bytes,
                })
                .collect(),
            reason,
        }
    }
}

/// The `memory.scriptReserve` object of a `diff:2` document. Additive within major 2: present only when at
/// least one side has a reserved section.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptReserveDto {
    /// Always `derived`: observed sizes, and a rule applied to the MAP.
    pub classification: &'static str,
    pub base: ReserveSideDto,
    pub target: ReserveSideDto,
    /// `null` unless both sides have a reserved section.
    pub delta: Option<i64>,
}

impl ScriptReserveDto {
    /// `None` when neither side has a reserved section.
    #[must_use]
    pub fn from_diff(diff: &ScriptReserveDiff) -> Option<Self> {
        diff.any_reserved().then(|| Self {
            classification: "derived",
            base: ReserveSideDto::from_side(&diff.base),
            target: ReserveSideDto::from_side(&diff.target),
            delta: diff.delta(),
        })
    }
}

fn side_text(side: &ScriptReserve) -> String {
    match (side, side.bytes()) {
        (_, Some(bytes)) => format!("{bytes} bytes"),
        (ScriptReserve::Unknown { .. }, None) => "unknown".to_owned(),
        (_, None) => "none found".to_owned(),
    }
}

fn delta_text(diff: &ScriptReserveDiff) -> String {
    match diff.delta() {
        Some(delta) if delta > 0 => format!("+{delta}"),
        Some(delta) => delta.to_string(),
        None => "\u{2014}".to_owned(),
    }
}

/// Why a side is unknown, for the end of a line; empty when neither is.
fn reasons(diff: &ScriptReserveDiff) -> String {
    let parts: Vec<String> = [("base", &diff.base), ("target", &diff.target)]
        .into_iter()
        .filter_map(|(label, side)| match side {
            ScriptReserve::Unknown { reason } => Some(format!("{label}: {reason}")),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join("; "))
    }
}

/// The total and the escaped section names, when there is a reserved section.
fn found(reserve: &ScriptReserve, escaped: fn(&str) -> String) -> Option<(u64, String)> {
    let ScriptReserve::Reserved { sections } = reserve else {
        return None;
    };
    let names: Vec<String> = sections.iter().map(|s| escaped(&s.name)).collect();
    reserve.bytes().map(|bytes| (bytes, names.join(", ")))
}

/// The line under Runtime RAM in `analyze`; empty when no section is reserved.
#[must_use]
pub fn analysis_line(reserve: &ScriptReserve) -> String {
    found(reserve, safe_display_text).map_or_else(String::new, |(bytes, names)| {
        format!("    {LABEL}: {bytes} bytes [derived], {names}\n")
    })
}

/// The line under Runtime RAM in `diff`; empty when neither side has a reserved section.
#[must_use]
pub fn diff_line(diff: &ScriptReserveDiff) -> String {
    if !diff.any_reserved() {
        return String::new();
    }
    format!(
        "    {LABEL}: {} \u{2192} {}   delta {} [derived]{}\n",
        side_text(&diff.base),
        side_text(&diff.target),
        delta_text(diff),
        reasons(diff)
    )
}

/// The Facts row of `analyze --markdown`; empty when no section is reserved.
#[must_use]
pub fn analysis_row(reserve: &ScriptReserve) -> String {
    found(reserve, escape).map_or_else(String::new, |(bytes, names)| {
        format!("| Runtime RAM {LABEL} | {bytes} bytes (derived), {names} |\n")
    })
}

/// The Memory row of `diff --markdown`, under Runtime RAM; empty when neither side has a reserved section.
#[must_use]
pub fn diff_row(diff: &ScriptReserveDiff) -> String {
    if !diff.any_reserved() {
        return String::new();
    }
    format!(
        "| Runtime RAM {LABEL} | {} | {} | {} | derived{} |\n",
        side_text(&diff.base),
        side_text(&diff.target),
        crate::markdown::delta_text(diff.delta()),
        escape(&reasons(diff))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use firmwaresight_core::domain::script_reserve::ReservedSection;

    fn reserved(name: &str, bytes: u64) -> ScriptReserve {
        ScriptReserve::Reserved {
            sections: vec![ReservedSection {
                name: name.to_owned(),
                bytes,
            }],
        }
    }

    fn unknown() -> ScriptReserve {
        ScriptReserve::Unknown {
            reason: "no linker MAP".to_owned(),
        }
    }

    #[test]
    fn nothing_is_printed_without_a_reserved_section() {
        for side in [ScriptReserve::NoneFound, unknown()] {
            assert_eq!(analysis_line(&side), "");
            assert_eq!(analysis_row(&side), "");
            let diff = ScriptReserveDiff {
                base: side,
                target: ScriptReserve::NoneFound,
            };
            assert_eq!(diff_line(&diff), "");
            assert_eq!(diff_row(&diff), "");
            assert!(ScriptReserveDto::from_diff(&diff).is_none());
        }
    }

    #[test]
    fn a_side_without_a_figure_is_words_and_never_a_zero() {
        let diff = ScriptReserveDiff {
            base: unknown(),
            target: reserved("tail", 1028),
        };
        assert_eq!(
            diff_line(&diff),
            "    reserved by the linker script: unknown → 1028 bytes   delta — [derived] (base: no linker MAP)\n"
        );
        let diff = ScriptReserveDiff {
            base: reserved("tail", 1028),
            target: ScriptReserve::NoneFound,
        };
        assert_eq!(
            diff_line(&diff),
            "    reserved by the linker script: 1028 bytes → none found   delta — [derived]\n"
        );
        let dto = ScriptReserveDto::from_diff(&diff).expect("one side has one");
        assert_eq!(dto.target.state, "none_found");
        assert_eq!((dto.target.bytes, dto.delta), (None, None));
    }

    #[test]
    fn a_section_name_from_the_image_cannot_break_a_report() {
        let hostile = reserved("a|b\n\u{1b}[31m", 8);
        let line = analysis_line(&hostile);
        assert_eq!(line.matches('\n').count(), 1, "{line:?}");
        assert!(!line.contains('\u{1b}'), "{line:?}");
        let row = analysis_row(&hostile);
        assert_eq!(row.matches('\n').count(), 1, "{row:?}");
        assert!(row.contains("a\\|b"), "{row:?}");
    }
}
