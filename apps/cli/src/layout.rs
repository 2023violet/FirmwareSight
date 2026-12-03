//! Struct and union layout in the CLI (ADR-0046 D11-2): the glue between the pipeline's DWARF evidence,
//! Core's layouts, and the diagnostics line. Every rule lives in Core.

use firmwaresight_artifact::pipeline;
use firmwaresight_core::domain::layout::{self, Layouts};

/// One analyzed image's types.
pub(crate) fn layouts(analysis: &pipeline::Analysis) -> Layouts {
    layout::layouts(&analysis.layout)
}

/// A base read from the store: the store keeps the snapshot, not the image's DWARF.
pub(crate) fn stored() -> Layouts {
    Layouts::Unavailable {
        reason: crate::inline::STORED_BASE.to_owned(),
    }
}

/// The `diagnostics: layout …` text for one side.
pub(crate) fn state(layouts: &Layouts) -> String {
    match layouts {
        Layouts::Unavailable { reason } => format!("not available ({reason})"),
        Layouts::Available {
            types, ambiguous, ..
        } => format!(
            "{} struct and union type(s), {} ambiguous name(s)",
            types.len(),
            ambiguous.len()
        ),
    }
}
