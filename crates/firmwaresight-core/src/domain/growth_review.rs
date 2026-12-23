//! Which numbers a growth review is about, and whether an acceptance names them (ADR-0047 D2).
//!
//! `diff.growth` answers `REVIEW` when a side grew past its threshold. A person accepts *those numbers*:
//! the base, the target and the threshold of every side that is over. This module says which numbers a run
//! is asking about and compares an acceptance with them. It never changes a finding, and it reads no file:
//! who accepted, when and why are declared facts the caller holds.

use super::diff::{ByteChange, Comparability};
use super::gate::{FindingState, GateContext, GateEvaluation, GateRuleId};

/// One side over its threshold, to the byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GrowthNumbers {
    pub base: u64,
    pub target: u64,
    pub threshold: u64,
}

impl GrowthNumbers {
    /// Whether the target is above the base by more than the threshold. Numbers for which this is false
    /// describe no growth review, so no acceptance may carry them.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.target
            .checked_sub(self.base)
            .is_some_and(|growth| growth > self.threshold)
    }

    /// The growth in bytes; 0 when the target is not above the base.
    #[must_use]
    pub fn growth(&self) -> u64 {
        self.target.saturating_sub(self.base)
    }
}

/// The sides a growth review is about. A side that is within its threshold, or has none, is `None`.
///
/// An acceptance has the same shape, and it accepts a review only when the two are equal: a side missing
/// from either one, or one number that differs, is a different review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct GrowthReview {
    /// Flash: the nonvolatile image.
    pub nonvolatile: Option<GrowthNumbers>,
    /// RAM: the runtime footprint.
    pub runtime_ram: Option<GrowthNumbers>,
}

impl GrowthReview {
    /// Whether no side is named. An empty review matches no run.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.nonvolatile.is_none() && self.runtime_ram.is_none()
    }
}

/// Whether a comparable change grew past `threshold`. The growth rule and [`GateContext::growth_review`]
/// both ask here, so the numbers an acceptance is compared with are the ones the rule judged.
pub(crate) fn grew_past(delta: i64, threshold: u64) -> bool {
    // Negative growth is not a failure: a smaller build is what the threshold wants.
    u64::try_from(delta).is_ok_and(|growth| growth > threshold)
}

fn over(threshold: Option<u64>, change: Option<&ByteChange>) -> Option<GrowthNumbers> {
    let (threshold, change) = (threshold?, change?);
    if change.comparability != Comparability::Exact || !grew_past(change.delta?, threshold) {
        return None;
    }
    Some(GrowthNumbers {
        base: change.base?,
        target: change.target?,
        threshold,
    })
}

impl GateContext {
    /// The numbers this run's `diff.growth` finding asks a person about, or `None` when the finding is not
    /// a `REVIEW`. An `UNKNOWN` mapped to review is not one: it is about evidence that never arrived.
    #[must_use]
    pub fn growth_review(&self, evaluation: &GateEvaluation) -> Option<GrowthReview> {
        let finding = evaluation.finding(GateRuleId::BaselineGrowth)?;
        if finding.state != FindingState::Review {
            return None;
        }
        let review = GrowthReview {
            nonvolatile: over(
                self.policy.flash_growth_review_bytes,
                self.growth.nonvolatile.as_ref(),
            ),
            runtime_ram: over(
                self.policy.ram_growth_review_bytes,
                self.growth.runtime_ram.as_ref(),
            ),
        };
        (!review.is_empty()).then_some(review)
    }

    /// The id of the finding `accepted` accepts in this run, for
    /// [`GateEvaluation::aggregate_with_acceptances`]. `None` unless it names exactly the sides that are
    /// over their threshold, with exactly this run's numbers.
    #[must_use]
    pub fn accepted_growth_finding(
        &self,
        evaluation: &GateEvaluation,
        accepted: &GrowthReview,
    ) -> Option<String> {
        if self.growth_review(evaluation)? != *accepted {
            return None;
        }
        evaluation
            .finding(GateRuleId::BaselineGrowth)
            .map(|finding| finding.id.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::gate::{
        EffectiveSeverity, GateGitFacts, GateGrowthFacts, GatePolicy, GateUnknownEvidence,
    };

    const FLASH: GrowthNumbers = GrowthNumbers {
        base: 122_760,
        target: 124_008,
        threshold: 1_024,
    };
    const RAM: GrowthNumbers = GrowthNumbers {
        base: 14_956,
        target: 21_116,
        threshold: 512,
    };

    fn exact(base: u64, target: u64) -> Option<ByteChange> {
        Some(ByteChange::between(
            Some(base),
            Some(target),
            Comparability::Exact,
        ))
    }

    /// A context in which only the growth rule has anything to ask.
    fn context(flash: Option<ByteChange>, ram: Option<ByteChange>) -> GateContext {
        GateContext {
            snapshot_id: "snap-target".to_owned(),
            artifacts: Vec::new(),
            attachments: Vec::new(),
            memory: None,
            git: GateGitFacts::unavailable("not consulted"),
            version: None,
            release_notes: None,
            growth: GateGrowthFacts {
                baseline_snapshot_id: Some("snap-base".to_owned()),
                nonvolatile: flash,
                runtime_ram: ram,
            },
            unknown_evidence: GateUnknownEvidence::default(),
            policy: GatePolicy {
                flash_growth_review_bytes: Some(FLASH.threshold),
                ram_growth_review_bytes: Some(RAM.threshold),
                ..GatePolicy::default()
            },
        }
    }

    fn accepts(context: &GateContext, accepted: GrowthReview) -> bool {
        let evaluation = context.evaluate("gate-x");
        let id = context.accepted_growth_finding(&evaluation, &accepted);
        if let Some(id) = &id {
            assert_eq!(id, "gate-x#diff.growth");
        }
        id.is_some()
    }

    fn flash_only(numbers: GrowthNumbers) -> GrowthReview {
        GrowthReview {
            nonvolatile: Some(numbers),
            runtime_ram: None,
        }
    }

    #[test]
    fn the_run_s_own_numbers_accept_it_and_the_finding_stays_review() {
        let context = context(exact(FLASH.base, FLASH.target), exact(100, 100));
        let evaluation = context.evaluate("gate-x");
        assert_eq!(context.growth_review(&evaluation), Some(flash_only(FLASH)));
        assert!(accepts(&context, flash_only(FLASH)));
        let finding = evaluation.finding(GateRuleId::BaselineGrowth).expect("one");
        assert_eq!(finding.state, FindingState::Review);
        assert_eq!(finding.effective_severity, EffectiveSeverity::Review);
    }

    #[test]
    fn one_different_number_is_another_review() {
        let context = context(exact(FLASH.base, FLASH.target), exact(1, 1));
        assert!(accepts(&context, flash_only(FLASH)));
        for other in [
            GrowthNumbers {
                base: FLASH.base - 1,
                ..FLASH
            },
            GrowthNumbers {
                target: FLASH.target + 1,
                ..FLASH
            },
            GrowthNumbers {
                target: FLASH.target - 1,
                ..FLASH
            },
            GrowthNumbers {
                threshold: FLASH.threshold - 1,
                ..FLASH
            },
        ] {
            assert!(!accepts(&context, flash_only(other)), "{other:?}");
        }
    }

    #[test]
    fn the_sides_named_must_be_exactly_the_sides_over() {
        let both = GrowthReview {
            nonvolatile: Some(FLASH),
            runtime_ram: Some(RAM),
        };
        let ram_only = GrowthReview {
            nonvolatile: None,
            runtime_ram: Some(RAM),
        };
        let two_over = context(exact(FLASH.base, FLASH.target), exact(RAM.base, RAM.target));
        assert!(accepts(&two_over, both));
        assert!(!accepts(&two_over, flash_only(FLASH)));
        assert!(!accepts(&two_over, ram_only));
        assert!(!accepts(&two_over, GrowthReview::default()));

        // Flash moves by 8 B, below its threshold: the RAM entry holds whatever that number is.
        for flash_target in [FLASH.base, FLASH.base + 8, FLASH.base - 8] {
            let ram_over = context(exact(FLASH.base, flash_target), exact(RAM.base, RAM.target));
            assert!(accepts(&ram_over, ram_only));
            assert!(!accepts(&ram_over, both));
        }
    }

    #[test]
    fn growth_exactly_at_the_threshold_asks_nothing() {
        let at = context(exact(FLASH.base, FLASH.base + FLASH.threshold), exact(1, 1));
        assert_eq!(at.growth_review(&at.evaluate("gate-x")), None);
        assert!(
            !GrowthNumbers {
                target: FLASH.base + FLASH.threshold,
                ..FLASH
            }
            .is_over()
        );
        assert!(!GrowthNumbers { target: 0, ..FLASH }.is_over());
        assert!(
            GrowthNumbers {
                base: 0,
                target: u64::MAX,
                threshold: 0
            }
            .is_over()
        );
    }

    #[test]
    fn missing_or_partial_evidence_is_never_accepted() {
        let mut no_baseline = context(exact(FLASH.base, FLASH.target), None);
        no_baseline.growth = GateGrowthFacts::without_baseline();
        let partial = Some(ByteChange::between(
            Some(FLASH.base),
            Some(FLASH.target),
            Comparability::Partial,
        ));
        // Flash is exactly the accepted growth, and RAM cannot be judged: the finding is UNKNOWN.
        let ram_gap = context(exact(FLASH.base, FLASH.target), None);
        for context in [no_baseline, context(partial, exact(1, 1)), ram_gap] {
            let evaluation = context.evaluate("gate-x");
            let finding = evaluation.finding(GateRuleId::BaselineGrowth).expect("one");
            assert_eq!(finding.state, FindingState::Unknown);
            assert!(!accepts(&context, flash_only(FLASH)));
        }
    }
}
