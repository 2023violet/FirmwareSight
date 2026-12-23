//! `--summary-md` (ADR-0040 D2): a short Markdown block for a pull-request comment or a CI job summary.
//!
//! The full Markdown reports in [`crate::markdown`] are several screens long. This is the part a reviewer
//! reads in a PR: the two budgets, the largest five movers, and the Gate's verdict with what is not PASS.
//! The block follows the report rules: it is deterministic, contains no HTML apart from its marker,
//! escapes every name, and writes Unknown and absent values as words, never as 0.
//!
//! Every block starts with [`MARKER`], so a script can find the comment it wrote earlier and update it.
//! A name is cut to [`NAME_LIMIT`] characters, so the block stays far below GitHub's 65,536-character
//! comment limit whatever the input holds.

use firmwaresight_core::domain::composition::Side;
use firmwaresight_core::domain::diff::DiffResult;
use firmwaresight_core::domain::provenance::Freshness;
use firmwaresight_core::domain::waterfall::{StepKind, growth_waterfall};

use crate::gate::{GateAcceptedDto, GateFindingDto, GateResultsDto};
use crate::gate_render::sentence_of;
use crate::markdown::{cell_code, delta_text, escape, side};

/// The first line of every summary: an HTML comment GitHub does not render, used to find the comment again.
pub const MARKER: &str = "<!-- firmwaresight-summary -->";

/// The longest name shown, in characters; the rest is replaced by an ellipsis.
pub const NAME_LIMIT: usize = 120;

/// How many movers each budget lists.
const MOVERS: usize = 5;

pub(crate) fn short(raw: &str) -> String {
    if raw.chars().count() <= NAME_LIMIT {
        raw.to_owned()
    } else {
        let mut cut: String = raw.chars().take(NAME_LIMIT - 1).collect();
        cut.push('…');
        cut
    }
}

pub(crate) fn footer(out: &mut String) {
    out.push_str(&format!(
        "\n_FirmwareSight {} · analysed locally, nothing uploaded._\n",
        env!("CARGO_PKG_VERSION")
    ));
}

/// `fwsight diff --summary-md`: the two budgets, the largest movers, and the warning codes.
#[must_use]
pub fn comparison(result: &DiffResult) -> String {
    comparison_with_freshness(result, None, None)
}

/// [`comparison`] with one line per side a commit was expected for (ADR-0044 D6).
#[must_use]
pub fn comparison_with_freshness(
    result: &DiffResult,
    base: Option<&Freshness>,
    target: Option<&Freshness>,
) -> String {
    let memory = &result.memory;
    let mut out = format!("{MARKER}\n### FirmwareSight · size change\n\n");
    out.push_str(&format!(
        "{} → {}\n\n",
        cell_code(&short(&result.base_artifact.file_name)),
        cell_code(&short(&result.target_artifact.file_name))
    ));
    out.push_str("| Budget | Base | Target | Δ | Comparability |\n|---|---:|---:|---:|---|\n");
    for (label, change) in [
        ("Flash (load image)", &memory.nonvolatile),
        ("RAM (runtime)", &memory.runtime_ram),
    ] {
        out.push_str(&format!(
            "| {label} | {} | {} | **{}** | {} |\n",
            side(change.base),
            side(change.target),
            delta_text(change.delta),
            change.comparability.label()
        ));
    }

    details(&mut out, result, base, target);
    footer(&mut out);
    out
}

/// The part of a comparison summary below its budget table: the largest movers (or section growth), the LTO
/// note, the warning codes and the freshness lines. Shared with the multi-image summary (ADR-0045 D6).
pub(crate) fn details(
    out: &mut String,
    result: &DiffResult,
    base: Option<&Freshness>,
    target: Option<&Freshness>,
) {
    let mut any = false;
    for (budget, name) in [(Side::Nonvolatile, "Flash"), (Side::Runtime, "RAM")] {
        let fall = growth_waterfall(result, budget, false, MOVERS);
        if !fall.available {
            continue;
        }
        let items: Vec<_> = fall
            .steps
            .iter()
            .filter(|step| step.kind == StepKind::Item)
            .collect();
        if items.is_empty() {
            continue;
        }
        any = true;
        out.push_str(&format!(
            "\n**Largest movers · {name}** (by object)\n\n| Object | Change | Δ |\n|---|---|---:|\n"
        ));
        for step in items {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                cell_code(&short(&step.label)),
                step.change
                    .map_or("—".to_owned(), |c| c.label().to_ascii_lowercase()),
                delta_text(step.delta)
            ));
        }
    }
    if !any {
        let rows = result.top_section_growth(MOVERS);
        if rows.is_empty() {
            out.push_str("\nNo section that costs the device grew.\n");
        } else {
            out.push_str(&format!(
                "\n**Largest section growth** (object attribution: {})\n\n| Section | Δ |\n|---|---:|\n",
                if result.attribution.available {
                    "no object moved".to_owned()
                } else {
                    escape(&short(&result.attribution.reason))
                }
            ));
            for row in rows {
                out.push_str(&format!(
                    "| {} | {} |\n",
                    cell_code(&short(&row.key)),
                    delta_text(row.delta)
                ));
            }
        }
    }

    if result.involves_lto() {
        // ADR-0043 D3: the one sentence a reviewer needs before reading a per-function or per-object delta.
        out.push_str(
            "\n> Link-time optimization: bytes move between functions, so a per-function delta is not code \
             growth, and LTO partitions do not name their source objects.\n",
        );
    }

    if !result.warnings.is_empty() {
        let codes: Vec<String> = result
            .warnings
            .iter()
            .map(|warning| cell_code(&short(&warning.code)))
            .collect();
        out.push_str(&format!("\nWarnings: {}\n", codes.join(", ")));
    }
    let sides: Vec<(&str, &Freshness)> = [("Base", base), ("Target", target)]
        .into_iter()
        .filter_map(|(side, freshness)| freshness.map(|f| (side, f)))
        .collect();
    if !sides.is_empty() {
        out.push('\n');
        for (side, freshness) in sides {
            out.push_str(&format!(
                "**{side} freshness: {}** · expected {} · {}\n\n",
                crate::diff_render::verdict_word(freshness.verdict),
                cell_code(freshness.expected.get(..12).unwrap_or(&freshness.expected)),
                escape(&short(freshness.reasons.first().map_or("", String::as_str)))
            ));
        }
    }
}

/// A finding's summary cell, followed by who accepted it when the project has (ADR-0047 D4).
pub(crate) fn summary_cell(results: &GateResultsDto, finding: &GateFindingDto) -> String {
    let mut cell = escape(&short(&finding.summary));
    if let Some(accepted) = results.accepted(finding) {
        let sentence = GateAcceptedDto {
            by: short(&accepted.by),
            reason: short(&accepted.reason),
            ..accepted.clone()
        }
        .sentence();
        cell.push_str(&format!(" · {}", escape(&sentence)));
    }
    cell
}

/// `fwsight gate --summary-md`: the verdict, the sentence that explains it, and every finding that is
/// neither PASS nor N/A.
#[must_use]
pub fn gate(results: &GateResultsDto) -> String {
    let mut out = format!(
        "{MARKER}\n### FirmwareSight · release Gate: **{}**\n\n{}\n",
        results.verdict(),
        escape(&sentence_of(results))
    );
    let open: Vec<_> = results
        .findings
        .iter()
        .filter(|finding| finding.state != "PASS" && finding.state != "N/A")
        .collect();
    if !open.is_empty() {
        out.push_str("\n| Rule | State | Effective | Summary |\n|---|---|---|---|\n");
        for finding in open {
            out.push_str(&format!(
                "| {} | **{}** | **{}** | {} |\n",
                cell_code(&finding.rule_id),
                finding.state,
                finding.effective_severity,
                summary_cell(results, finding)
            ));
        }
    }
    out.push_str(&format!(
        "\nRun {} · policy readiness, not a certification.\n",
        cell_code(&results.run_id)
    ));
    footer(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_is_cut_and_says_so() {
        let long = "x".repeat(500);
        let cut = short(&long);
        assert_eq!(cut.chars().count(), NAME_LIMIT);
        assert!(cut.ends_with('…'));
        assert_eq!(short("main.o"), "main.o");
    }
}
