//! Inline attribution in the CLI (ADR-0046 D11-1): the glue between the pipeline's DWARF evidence, Core's
//! split, and the diagnostics line. Every rule lives in Core.

use firmwaresight_artifact::pipeline;
use firmwaresight_core::domain::inlining::{self, InlineAttribution};

/// Why a base read from the store cannot be split: the store keeps the snapshot, not the image's DWARF.
pub(crate) const STORED_BASE: &str = "a stored build keeps no DWARF facts";

/// One analyzed image, split by inlining.
pub(crate) fn attribution(analysis: &pipeline::Analysis) -> InlineAttribution {
    inlining::attribute(&analysis.inlining, analysis.snapshot.symbols())
}

/// A base read from the store.
pub(crate) fn stored() -> InlineAttribution {
    InlineAttribution::Unavailable {
        reason: STORED_BASE.to_owned(),
    }
}

/// The `diagnostics: inlining …` text for one side.
pub(crate) fn state(attribution: &InlineAttribution) -> String {
    match attribution {
        InlineAttribution::Unavailable { reason } => format!("not available ({reason})"),
        InlineAttribution::Available { function_bytes, .. } => format!(
            "{} of {function_bytes} function bytes inlined",
            attribution.inlined_bytes().unwrap_or_default()
        ),
    }
}
