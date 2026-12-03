//! Per-function frame sizes in the CLI (ADR-0046 D11-3): the glue between the pipeline's call frame
//! evidence, the user's `.su` files, Core's join, and the diagnostics line. Every rule lives in Core.

use firmwaresight_artifact::pipeline;
use firmwaresight_core::domain::frames::{self, Frames, SuRow};

/// One analyzed image's frames, checked against `.su` rows when the user gave them.
pub(crate) fn frames(analysis: &pipeline::Analysis, su: Option<&[SuRow]>) -> Frames {
    frames::frames(&analysis.frames, analysis.snapshot.symbols(), su)
}

/// A base read from the store: the store keeps the snapshot, not the image's call frame information.
pub(crate) fn stored() -> Frames {
    Frames::Unavailable {
        reason: crate::inline::STORED_BASE.to_owned(),
    }
}

/// The `diagnostics: frames …` text for one side.
pub(crate) fn state(frames: &Frames) -> String {
    match (frames, frames.known()) {
        (Frames::Unavailable { reason }, _) => format!("not available ({reason})"),
        (_, Some((known, all))) => format!("{known} of {all} function(s) with a frame size"),
        (_, None) => "not available".to_owned(),
    }
}
