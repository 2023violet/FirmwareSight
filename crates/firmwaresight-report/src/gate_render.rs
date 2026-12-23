//! Text and JSON rendering of a Gate run.
//!
//! The human form orders findings by the five states in the sequence a release owner reads them —
//! `BLOCK`, `REVIEW`, `UNKNOWN`, `PASS`, `N/A` — because the first three are the work and the last two
//! are the reassurance (prompt §37). Inside a state the canonical rule order is kept, so two runs of
//! the same build print the same lines in the same order.
//!
//! Where a finding's factual state and its effective severity are different words, both are printed.
//! An `UNKNOWN` whose disposition is `BLOCK` must not read as a soft answer, and that distinction is
//! the whole content of ADR-0023's two-field rule.
//!
//! The Markdown form lives in `markdown.rs` (R6) and reads in the same order.

use firmwaresight_core::domain::gate::{FindingState, GateEvaluation};

use crate::diff_render::terminal_safe;
use crate::gate::{ACCEPTED_FILE_NAME, AcceptedReviewsDto, GateAcceptanceDto, GateResultsDto};

/// The `--json` contract: exactly one JSON document on stdout, nothing else.
#[must_use]
pub fn render_json(dto: &GateResultsDto) -> String {
    let mut out = crate::render::to_json(dto);
    out.push('\n');
    out
}

/// The accepted-reviews document, for a run whose trail is exported beside its verdict.
#[must_use]
pub fn render_reviews_json(dto: &AcceptedReviewsDto) -> String {
    let mut out = crate::render::to_json(dto);
    out.push('\n');
    out
}

/// The state order a person reads, not the order the rules were evaluated in.
///
/// Shared with the release report so one document type has one reading order; a second order would be a
/// second definition of "what to look at first" (`AGENTS.md` 3).
pub(crate) const STATE_ORDER: [FindingState; 5] = [
    FindingState::Block,
    FindingState::Review,
    FindingState::Unknown,
    FindingState::Pass,
    FindingState::NotApplicable,
];

/// The default human-readable rendering, in the report grammar (R6): masthead, the answer, the subject,
/// the findings by state, and the limit. Diagnostics never go here; they go to stderr.
///
/// The answer counts the findings whose effective severity carries the verdict, so a REVIEW reached
/// through `[gate.on_unknown]` is counted, and it says how many of them are missing evidence. A finding's
/// effective severity is printed beside it only when it says something its state does not; an `N/A`
/// finding never shows one, because its `PASS` is a schema filler rather than a verdict (`03_DESIGN/09`
/// §8.2, the old `[PASS]` under N/A).
#[must_use]
pub fn render_human(evaluation: &GateEvaluation, policy_sha256: &str) -> String {
    render_human_accepted(evaluation, policy_sha256, None)
}

/// [`render_human`] for a run some of whose reviews the project has accepted (ADR-0047 D4). The answer
/// names the acceptance, and each accepted finding is still listed under REVIEW, with who accepted it in
/// place of its next step.
#[must_use]
pub fn render_human_accepted(
    evaluation: &GateEvaluation,
    policy_sha256: &str,
    acceptance: Option<&GateAcceptanceDto>,
) -> String {
    use crate::text::{heading, masthead, state_tag, wrap};

    let accepted = |id: &str| acceptance.and_then(|acceptance| acceptance.of(id));
    let verdict = acceptance.map_or(
        evaluation.overall_effective_severity.as_str(),
        |acceptance| acceptance.disposition,
    );
    let sentence = sentence_from_words(
        verdict,
        evaluation
            .findings
            .iter()
            .filter(|finding| accepted(&finding.id).is_none())
            .map(|finding| (finding.state.as_str(), finding.effective_severity.as_str())),
        evaluation.counts.pass,
    );
    let mut out = masthead("Release Gate report");
    out.push_str(&wrap(
        &acceptance.map_or_else(
            || sentence.clone(),
            |acceptance| format!("{}. {sentence}", acceptance.verdict()),
        ),
        &state_tag(verdict),
        "          ",
    ));
    out.push_str(&format!(
        "          BLOCK {} · REVIEW {} · UNKNOWN {} · PASS {} · N/A {}\n",
        evaluation.counts.block,
        evaluation.counts.review,
        evaluation.counts.unknown,
        evaluation.counts.pass,
        evaluation.counts.not_applicable
    ));
    out.push_str(&wrap(
        "FirmwareSight policy readiness: the answer of this project's policy, not a certification and not a permission to release.",
        "          ",
        "          ",
    ));

    out.push_str(&heading("Subject"));
    out.push_str(&format!("  Run        {}\n", evaluation.run_id));
    out.push_str(&format!("  Snapshot   {}\n", evaluation.snapshot_id));
    out.push_str(&format!(
        "  Baseline   {}\n",
        evaluation
            .baseline_snapshot_id
            .as_deref()
            .unwrap_or("none (no comparison in this run)")
    ));
    out.push_str(&format!("  Policy     sha256 {policy_sha256}\n"));

    for state in STATE_ORDER {
        let findings: Vec<_> = evaluation
            .findings
            .iter()
            .filter(|finding| finding.state == state)
            .collect();
        if findings.is_empty() {
            continue;
        }
        out.push_str(&heading(&format!(
            "{} ({})",
            state.as_str(),
            findings.len()
        )));
        for finding in findings {
            let carried = state != FindingState::NotApplicable
                && finding.effective_severity.as_str() != state.as_str();
            let rule = if carried {
                format!(
                    "{}  -> effective {}",
                    finding.rule_id.as_str(),
                    finding.effective_severity
                )
            } else {
                finding.rule_id.as_str().to_owned()
            };
            out.push_str(&format!("  {}{rule}\n", state_tag(state.as_str())));
            // Summaries, remediations and refs quote policy values and file names, so a control character in
            // one prints as its escape, never as a terminal instruction (R6 review S3).
            out.push_str(&wrap(&terminal_safe(&finding.summary), INDENT, INDENT));
            if let Some(accepted) = accepted(&finding.id) {
                out.push_str(&wrap(&terminal_safe(&accepted.sentence()), INDENT, INDENT));
            } else if let Some(remediation) = &finding.remediation {
                out.push_str(&wrap(
                    &format!("next: {}", terminal_safe(remediation)),
                    INDENT,
                    INDENT,
                ));
            }
            if !finding.evidence_refs.is_empty() {
                out.push_str(&wrap(
                    &format!("refs: {}", terminal_safe(&finding.evidence_refs.join(", "))),
                    INDENT,
                    INDENT,
                ));
            }
        }
    }

    if evaluation
        .findings
        .iter()
        .any(|finding| finding.state == FindingState::Review && accepted(&finding.id).is_none())
    {
        out.push_str(&heading("Next"));
        out.push_str(&wrap(
            &format!(
                "A REVIEW is disposed of by accepting it with a reason in the desktop Release page, or, for a growth review, in {ACCEPTED_FILE_NAME} beside firmwaresight.toml. Either one records who accepted it and never rewrites this finding."
            ),
            "  ",
            "  ",
        ));
    }
    out
}

/// The hanging indent under a finding: two spaces and the width of a state tag.
const INDENT: &str = "            ";

/// The sentence of a portable run, for the Markdown report and the summary. A finding the project has
/// accepted waits on nobody, so it is not counted (ADR-0047 D4).
pub(crate) fn sentence_of(results: &GateResultsDto) -> String {
    sentence_from_words(
        results.disposition(),
        results
            .findings
            .iter()
            .filter(|finding| results.accepted(finding).is_none())
            .map(|finding| (finding.state, finding.effective_severity)),
        results
            .findings
            .iter()
            .filter(|finding| finding.state == "PASS")
            .count(),
    )
}

/// One sentence that answers the run, over the words Core, a stored run or a portable run carries, so the
/// CLI, the Markdown report and the desktop's export say one thing about one run.
///
/// It counts the findings whose effective severity is the verdict's word, leaving N/A out, and says how
/// many of those are UNKNOWN: Core's own fields, counted, never re-judged.
fn sentence_from_words<'a>(
    verdict: &str,
    rows: impl Iterator<Item = (&'a str, &'a str)>,
    pass: impl std::fmt::Display,
) -> String {
    let carrying: Vec<(&str, &str)> = rows
        .filter(|(state, effective)| *state != "N/A" && *effective == verdict)
        .collect();
    let unknown = carrying
        .iter()
        .filter(|(state, _)| *state == "UNKNOWN")
        .count();
    let missing = if unknown == 0 {
        String::new()
    } else {
        format!(", {unknown} of them because their evidence is missing")
    };
    match verdict {
        "BLOCK" => format!(
            "Blocked: {} finding(s) block this build{missing}. A blocked build cannot produce a release bundle.",
            carrying.len()
        ),
        "REVIEW" => format!(
            "Needs a decision: {} finding(s) wait on an explicit acceptance{missing}. Nothing is blocked.",
            carrying.len()
        ),
        _ => {
            format!("Clear: {pass} rule(s) pass, nothing is blocked and nothing waits on a review.")
        }
    }
}
