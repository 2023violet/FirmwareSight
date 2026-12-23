//! `firmwaresight-accepted.toml` in `fwsight gate` (ADR-0047): read it before any image, let Core say which
//! entry accepts which run's growth review, and tell the reader what was applied.
//!
//! Nothing here compares a number. The project crate reads the file, Core compares, the report prints.

use std::process::ExitCode;

use firmwaresight_core::domain::gate::{GateContext, GateEvaluation, GateRuleId};
use firmwaresight_core::domain::growth_review::GrowthReview;
use firmwaresight_project::{
    ACCEPTED_FILE_NAME, ACCEPTED_SCHEMA_VERSION, AcceptedEntry, GitObservation, LoadedProject,
    entry_to_complete, load_accepted,
};
use firmwaresight_report::{GateAcceptedDto, GateResultsDto};

use super::report_config_error;

/// The accepted reviews of one `gate` run, and what became of them.
pub(crate) struct Acceptances {
    /// `None` when the project has no file.
    entries: Option<Vec<AcceptedEntry>>,
    /// One flag per entry: whether it accepted a review in this run.
    applied: Vec<bool>,
    /// The growth reviews no entry accepts, with the image they belong to.
    open: Vec<(Option<String>, GrowthReview)>,
}

impl Acceptances {
    /// Read the project's file. A file that cannot be read in full ends the run at exit 2, before any image
    /// is read (ADR-0047 D6).
    pub(crate) fn load(
        project: &LoadedProject,
        json: bool,
        operation_id: &str,
    ) -> Result<Self, ExitCode> {
        let entries = load_accepted(&project.root)
            .map_err(|err| report_config_error(&err, json, operation_id))?;
        Ok(Self {
            applied: vec![false; entries.as_ref().map_or(0, Vec::len)],
            entries,
            open: Vec::new(),
        })
    }

    /// Add to one image's Gate document what the project accepted in it. `image` is the `[[images]]` name
    /// under `--images` and `None` for a single artifact; an entry applies only where the two agree (D5).
    pub(crate) fn apply(
        &mut self,
        image: Option<&str>,
        context: &GateContext,
        evaluation: &GateEvaluation,
        dto: GateResultsDto,
    ) -> GateResultsDto {
        let mut accepted = Vec::new();
        for (entry, applied) in self.entries.iter().flatten().zip(&mut self.applied) {
            if entry.image.as_deref() != image {
                continue;
            }
            if let Some(finding_id) = context.accepted_growth_finding(evaluation, &entry.growth) {
                *applied = true;
                accepted.push(GateAcceptedDto {
                    finding_id,
                    rule_id: GateRuleId::BaselineGrowth.as_str().to_owned(),
                    by: entry.by.clone(),
                    date: entry.date.clone(),
                    reason: entry.reason.clone(),
                });
            }
        }
        if accepted.is_empty()
            && let Some(growth) = context.growth_review(evaluation)
        {
            self.open.push((image.map(str::to_owned), growth));
        }
        dto.with_acceptance(evaluation, accepted)
    }

    /// The stderr half: how many entries applied, whether Git may be missing them, and the entry to complete
    /// for each growth review still open (D3, D4, D7).
    pub(crate) fn print_diagnostics(&self, git: &GitObservation) {
        if self.entries.is_some() {
            let applied = self.applied.iter().filter(|applied| **applied).count();
            eprintln!(
                "diagnostics: {ACCEPTED_FILE_NAME}: {applied} accepted, {} matching nothing in this run",
                self.applied.len() - applied
            );
            let doubt = match git.facts.dirty.value() {
                Some(false) => None,
                Some(true) => Some("the workspace has uncommitted changes"),
                None => Some("the workspace's Git state is unknown"),
            };
            if applied > 0
                && let Some(doubt) = doubt
            {
                eprintln!(
                    "diagnostics: {doubt}, so the acceptance may not be in Git, which is its record"
                );
            }
        }
        if self.open.is_empty() {
            return;
        }
        eprintln!(
            "diagnostics: to accept the growth, complete and add to {ACCEPTED_FILE_NAME}, beside firmwaresight.toml:"
        );
        if self.entries.is_none() {
            eprintln!("\nschema_version = {ACCEPTED_SCHEMA_VERSION}");
        }
        for (image, growth) in &self.open {
            eprintln!(
                "\n{}",
                entry_to_complete(image.as_deref(), growth).trim_end()
            );
        }
        eprintln!();
    }
}
