//! Source files inside LTO partitions in the CLI (ADR-0049): the glue between the pipeline's evidence and
//! Core's split, and the diagnostics line. Every rule lives in Core.

use firmwaresight_artifact::pipeline;
use firmwaresight_core::domain::attribution::AttributionSummary;
use firmwaresight_core::domain::sources::{self, SourceSplit};

/// One analyzed image's partitions, split by source file.
pub(crate) fn split(analysis: &pipeline::Analysis) -> SourceSplit {
    sources::split(
        &analysis.sources,
        analysis
            .map_evidence
            .is_some()
            .then(|| analysis.snapshot.objects()),
        analysis.snapshot.memory(),
    )
}

/// A base read from the store, which keeps the object rows and not the image's DWARF.
pub(crate) fn stored(attribution: Option<&AttributionSummary>) -> SourceSplit {
    SourceSplit::without_dwarf(attribution, crate::inline::STORED_BASE)
}

/// The `diagnostics: sources …` text for one side.
pub(crate) fn state(split: &SourceSplit) -> String {
    match split {
        SourceSplit::NoPartitions { reason } | SourceSplit::Unavailable { reason } => {
            format!("not available ({reason})")
        }
        SourceSplit::Available(table) => format!("{} file(s)", table.files.len()),
    }
}
