//! Per-function frame sizes in the reports (ADR-0046 D11-3): the `diff:2` `frames` object, the text and
//! Markdown sections of `analyze` and `diff`, and the full list of `analyze --frames`.
//!
//! A frame is one function's own static frame, saved registers included. Frames are never added up: a
//! worst-case stack depth needs the call graph, which FirmwareSight does not build (ADR-0046 P3). A function
//! without call frame information has an unknown frame, never 0. When neither side of a comparison has
//! `.debug_frame`, nothing is added: a report reads exactly as before.

use serde::Serialize;

use firmwaresight_core::domain::frames::{
    Frame, FrameChange, FrameDiff, Frames, FunctionFrame, SuCheck, SuEntry,
};
use firmwaresight_core::domain::inlining::SideState;

use crate::inlining::{InlineSideDto, clip, md_escape, md_name, printable};
use crate::text;

/// How many functions the `analyze` section lists.
const ANALYZE_LISTED: usize = 10;

const TITLE: &str = "Frames (.debug_frame)";
const WHAT: &str = "Each function's own static frame, saved registers included. Frames are not added up: a stack depth needs the call graph.";
const BOTH_SIDES: &str = "Frames are compared only when both sides have call frame information.";

/// One function whose frame differs.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameChangeDto {
    pub name: String,
    /// The base's name, when an LTO rename was paired.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_name: Option<String>,
    /// `added`, `removed` or `changed`.
    pub change: &'static str,
    /// Bytes; `null` when the function is absent on that side.
    pub base: Option<u64>,
    pub target: Option<u64>,
    /// `null` for an added or removed function.
    pub delta: Option<i64>,
}

/// The `frames` object of a `diff:2` document (ADR-0046 D11-3). Additive within major 2: present only when
/// at least one side has `.debug_frame`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FramesDto {
    /// Where the frames come from. Always `debugFrame`.
    pub source: &'static str,
    pub base: InlineSideDto,
    pub target: InlineSideDto,
    /// Empty unless both sides are available.
    pub functions: Vec<FrameChangeDto>,
    pub omitted_functions: usize,
    pub unchanged_functions: usize,
    /// Functions whose frame is unknown on a side, or whose name two functions share.
    pub not_compared: usize,
}

fn change_word(change: &FrameChange) -> &'static str {
    match (change.base, change.target) {
        (None, _) => "added",
        (_, None) => "removed",
        _ => "changed",
    }
}

impl FramesDto {
    /// `None` when neither side has `.debug_frame`.
    #[must_use]
    pub fn from_diff(diff: &FrameDiff) -> Option<Self> {
        diff.any_available().then(|| Self {
            source: "debugFrame",
            base: InlineSideDto::from_state(&diff.base),
            target: InlineSideDto::from_state(&diff.target),
            functions: diff
                .functions
                .iter()
                .map(|change| FrameChangeDto {
                    name: change.name.clone(),
                    base_name: change.base_name.clone(),
                    change: change_word(change),
                    base: change.base,
                    target: change.target,
                    delta: change.delta(),
                })
                .collect(),
            omitted_functions: diff.omitted_functions,
            unchanged_functions: diff.unchanged_functions,
            not_compared: diff.not_compared,
        })
    }
}

fn side_word(state: &SideState) -> String {
    match state {
        SideState::Available => "available".to_owned(),
        SideState::Unavailable { reason } => format!("not available ({reason})"),
    }
}

fn frame_text(frame: Frame) -> String {
    match frame {
        Frame::Bytes(bytes) => format!("{bytes} B"),
        Frame::Unknown => "unknown".to_owned(),
        Frame::NoFde => "no CFI".to_owned(),
    }
}

fn su_text(su: Option<SuEntry>) -> String {
    su.map_or_else(String::new, |su| {
        format!(".su {} B {}", su.bytes, su.qualifier.word())
    })
}

fn signed(delta: Option<i64>) -> String {
    match delta {
        Some(change) if change > 0 => format!("+{change} B"),
        Some(change) => format!("{change} B"),
        None => String::new(),
    }
}

fn change_text(change: &FrameChange) -> (String, String) {
    let bytes = |side: Option<u64>| side.map_or_else(|| "—".to_owned(), |b| format!("{b} B"));
    let delta = match (change.base, change.target) {
        (None, _) => "added".to_owned(),
        (_, None) => "removed".to_owned(),
        _ => signed(change.delta()),
    };
    (
        format!("{} → {}", bytes(change.base), bytes(change.target)),
        delta,
    )
}

fn display_name(change: &FrameChange) -> String {
    match &change.base_name {
        Some(base) => format!("{} (was {})", printable(&change.name), printable(base)),
        None => printable(&change.name),
    }
}

fn counts_line(diff: &FrameDiff) -> String {
    let changed = diff.functions.len() + diff.omitted_functions;
    let mut line = format!(
        "{changed} function frame(s) differ, {} unchanged.",
        diff.unchanged_functions
    );
    if diff.not_compared > 0 {
        line.push_str(&format!(
            " {} not compared: the frame is unknown on a side, or two functions share the name.",
            diff.not_compared
        ));
    }
    line
}

/// The `diff` text section. Empty when neither side has `.debug_frame`.
#[must_use]
pub fn render_diff(diff: &FrameDiff) -> String {
    if !diff.any_available() {
        return String::new();
    }
    let mut out = text::heading(TITLE);
    out.push_str(&text::wrap(
        &format!(
            "base: {} · target: {}",
            side_word(&diff.base),
            side_word(&diff.target)
        ),
        "  ",
        "    ",
    ));
    if diff.base != SideState::Available || diff.target != SideState::Available {
        out.push_str(&format!("  {BOTH_SIDES}\n"));
        return out;
    }
    out.push_str(&text::wrap(&counts_line(diff), "  ", "  "));
    if diff.functions.is_empty() {
        return out;
    }
    out.push_str(&format!(
        "  {:<44} {:>20} {:>10}\n",
        "Function", "Frame", "Δ"
    ));
    for change in &diff.functions {
        let (frames, delta) = change_text(change);
        out.push_str(&format!(
            "  {:<44} {:>20} {:>10}\n",
            clip(&display_name(change), 44),
            frames,
            delta
        ));
    }
    if diff.omitted_functions > 0 {
        out.push_str(&format!("  … {} more\n", diff.omitted_functions));
    }
    out
}

/// The `diff` Markdown section. Empty when neither side has `.debug_frame`.
#[must_use]
pub fn markdown_diff(diff: &FrameDiff) -> String {
    if !diff.any_available() {
        return String::new();
    }
    let mut out = format!("\n## {TITLE}\n\n");
    out.push_str(&format!(
        "Base: {}. Target: {}.\n\n",
        md_escape(&side_word(&diff.base)),
        md_escape(&side_word(&diff.target))
    ));
    if diff.base != SideState::Available || diff.target != SideState::Available {
        out.push_str(BOTH_SIDES);
        out.push('\n');
        return out;
    }
    out.push_str(&md_escape(&counts_line(diff)));
    out.push('\n');
    if diff.functions.is_empty() {
        return out;
    }
    out.push_str("\n| Function | Frame (base → target) | Δ |\n|---|---:|---:|\n");
    for change in &diff.functions {
        let (frames, delta) = change_text(change);
        let name = match &change.base_name {
            Some(base) => format!("`{}` (was `{}`)", md_name(&change.name), md_name(base)),
            None => format!("`{}`", md_name(&change.name)),
        };
        out.push_str(&format!("| {name} | {frames} | {delta} |\n"));
    }
    if diff.omitted_functions > 0 {
        out.push_str(&format!("\n{} more not listed.\n", diff.omitted_functions));
    }
    out
}

fn notes(function: &FunctionFrame) -> String {
    let mut notes = Vec::new();
    if function.frame_pointer {
        notes.push("frame pointer".to_owned());
    }
    if !function.aliases.is_empty() {
        notes.push(format!("{} alias(es)", function.aliases.len()));
    }
    notes.join(", ")
}

fn su_lines(check: &SuCheck) -> String {
    let mut out = String::new();
    let mut line = format!(
        ".su: {} row(s); {} compared, {} agree, {} differ.",
        check.rows,
        check.compared,
        check.agree,
        check.mismatches.len() + check.omitted_mismatches
    );
    if check.su_only > 0 {
        line.push_str(&format!(
            " {} give the only frame size of a function without call frame information.",
            check.su_only
        ));
    }
    if check.not_in_image > 0 {
        line.push_str(&format!(
            " {} name no function of this image (inlined everywhere or removed).",
            check.not_in_image
        ));
    }
    if check.ambiguous > 0 {
        line.push_str(&format!(
            " {} not joined: two rows or two functions share the name.",
            check.ambiguous
        ));
    }
    if check.dynamic > 0 {
        line.push_str(&format!(
            " {} marked dynamic: the frame grows at run time beyond its static size.",
            check.dynamic
        ));
    }
    out.push_str(&text::wrap(&line, "  ", "  "));
    if !check.mismatches.is_empty() {
        out.push_str("  Differ (reported, not resolved):\n");
        for mismatch in &check.mismatches {
            out.push_str(&format!(
                "    {:<40} .debug_frame {:>7} B   .su {:>7} B {}\n",
                clip(&printable(&mismatch.name), 40),
                mismatch.frame,
                mismatch.su.bytes,
                mismatch.su.qualifier.word()
            ));
        }
        if check.omitted_mismatches > 0 {
            out.push_str(&format!("    … {} more\n", check.omitted_mismatches));
        }
    }
    out
}

/// The `analyze` text section. Empty when the image has no `.debug_frame`, unless the user asked for frames
/// (`--frames` or `--su`): then it says why there are none.
#[must_use]
pub fn render_analysis(frames: &Frames, asked: bool) -> String {
    let Frames::Available {
        functions,
        unmatched_fdes,
        outside_code,
        at_zero,
        su,
    } = frames
    else {
        if let (Frames::Unavailable { reason }, true) = (frames, asked) {
            let mut out = text::heading(TITLE);
            out.push_str(&text::wrap(
                &format!("Not available: {reason}."),
                "  ",
                "  ",
            ));
            return out;
        }
        return String::new();
    };
    let mut out = text::heading(TITLE);
    let known = functions
        .iter()
        .filter(|f| f.frame.bytes().is_some())
        .count();
    let no_fde = functions.iter().filter(|f| f.frame == Frame::NoFde).count();
    let mut first = format!(
        "{} function(s), {known} with a frame size.",
        functions.len()
    );
    if no_fde > 0 {
        first.push_str(&format!(
            " {no_fde} without call frame information (assembly, or a library built without it): unknown."
        ));
    }
    let unknown = functions.len() - known - no_fde;
    if unknown > 0 {
        first.push_str(&format!(
            " {unknown} whose frame DWARF gives as an expression: unknown."
        ));
    }
    if *unmatched_fdes > 0 {
        first.push_str(&format!(
            " {unmatched_fdes} entry(ies) start at no function symbol."
        ));
    }
    if *outside_code > 0 {
        first.push_str(&format!(
            " {outside_code} entry(ies) lie outside the image's code sections (code the linker discarded, typically)."
        ));
    }
    if *at_zero > 0 {
        first.push_str(&format!(
            " {at_zero} entry(ies) at address 0 not used: the linker leaves a discarded function's entry there, so the frame of a function at address 0 is unknown."
        ));
    }
    out.push_str(&text::wrap(&first, "  ", "  "));
    out.push_str(&text::wrap(WHAT, "  ", "  "));
    let largest: Vec<&FunctionFrame> = functions
        .iter()
        .filter(|f| f.frame.bytes().is_some())
        .take(ANALYZE_LISTED)
        .collect();
    if !largest.is_empty() {
        out.push_str("  Largest frames:\n");
    }
    for function in largest {
        out.push_str(&format!(
            "    {:<44} {:>9}\n",
            clip(&printable(&function.name), 44),
            frame_text(function.frame)
        ));
    }
    if let Some(check) = su {
        out.push_str(&su_lines(check));
    }
    out.push_str("  fwsight analyze <ELF> --frames lists every function; --su <PATH> checks GCC's .su files.\n");
    out
}

/// Every function's frame (`analyze --frames`): largest first, unknown last.
#[must_use]
pub fn render_frames(frames: &Frames) -> String {
    let mut out = text::heading("Frame of every function");
    let Frames::Available { functions, .. } = frames else {
        if let Frames::Unavailable { reason } = frames {
            out.push_str(&text::wrap(
                &format!("Not available: {reason}."),
                "  ",
                "  ",
            ));
        }
        return out;
    };
    out.push_str(&format!(
        "  {:<44} {:>10}  {:<24} {}\n",
        "Function", "Frame", ".su", "Notes"
    ));
    for function in functions {
        out.push_str(
            format!(
                "  {:<44} {:>10}  {:<24} {}\n",
                clip(&printable(&function.name), 44),
                frame_text(function.frame),
                su_text(function.su),
                notes(function)
            )
            .trim_end(),
        );
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use firmwaresight_core::domain::frames::{SuMismatch, SuQualifier};

    fn function(name: &str, frame: Frame) -> FunctionFrame {
        FunctionFrame {
            name: name.to_owned(),
            aliases: Vec::new(),
            address: 0x100,
            frame,
            frame_pointer: false,
            su: None,
        }
    }

    #[test]
    fn analyze_lists_the_largest_frames_and_says_what_is_unknown() {
        let frames = Frames::Available {
            functions: vec![
                function("big", Frame::Bytes(264)),
                function("leaf", Frame::Bytes(0)),
                function("asm_reset", Frame::NoFde),
            ],
            unmatched_fdes: 0,
            outside_code: 2,
            at_zero: 0,
            su: Some(SuCheck {
                rows: 3,
                compared: 2,
                agree: 1,
                mismatches: vec![SuMismatch {
                    name: "big".to_owned(),
                    su: SuEntry {
                        bytes: 520,
                        qualifier: SuQualifier::Static,
                    },
                    frame: 264,
                }],
                omitted_mismatches: 0,
                su_only: 0,
                not_in_image: 1,
                ambiguous: 0,
                dynamic: 0,
            }),
        };
        let text = render_analysis(&frames, false);
        assert!(
            text.contains("3 function(s), 2 with a frame size."),
            "{text}"
        );
        assert!(text.contains("1 without call frame information"), "{text}");
        assert!(text.contains("2 entry(ies) lie outside"), "{text}");
        assert!(text.contains("264 B"), "{text}");
        assert!(text.contains("Frames are not"), "{text}");
        assert!(text.contains("1 agree, 1 differ"), "{text}");
        assert!(
            text.contains(".debug_frame     264 B   .su     520 B static"),
            "{text}"
        );
    }

    #[test]
    fn analyze_says_nothing_without_debug_frame_unless_asked() {
        let frames = Frames::Unavailable {
            reason: "no .debug_frame".to_owned(),
        };
        assert_eq!(render_analysis(&frames, false), "");
        assert!(render_analysis(&frames, true).contains("Not available: no .debug_frame."));
        assert!(render_frames(&frames).contains("Not available"));
    }

    #[test]
    fn a_diff_with_neither_side_available_adds_nothing() {
        let diff = FrameDiff {
            base: SideState::Unavailable {
                reason: "x".to_owned(),
            },
            target: SideState::Unavailable {
                reason: "y".to_owned(),
            },
            functions: Vec::new(),
            omitted_functions: 0,
            unchanged_functions: 0,
            not_compared: 0,
        };
        assert_eq!(render_diff(&diff), "");
        assert_eq!(markdown_diff(&diff), "");
        assert!(FramesDto::from_diff(&diff).is_none());
    }

    #[test]
    fn a_diff_lists_changes_renames_added_and_removed() {
        let diff = FrameDiff {
            base: SideState::Available,
            target: SideState::Available,
            functions: vec![
                FrameChange {
                    name: "big".to_owned(),
                    base_name: None,
                    base: Some(264),
                    target: Some(520),
                },
                FrameChange {
                    name: "trip.lto_priv.0".to_owned(),
                    base_name: Some("trip".to_owned()),
                    base: Some(16),
                    target: Some(24),
                },
                FrameChange {
                    name: "gone".to_owned(),
                    base_name: None,
                    base: Some(8),
                    target: None,
                },
            ],
            omitted_functions: 0,
            unchanged_functions: 5,
            not_compared: 1,
        };
        let text = render_diff(&diff);
        assert!(
            text.contains("3 function frame(s) differ, 5 unchanged. 1 not compared"),
            "{text}"
        );
        assert!(text.contains("264 B → 520 B"), "{text}");
        assert!(text.contains("+256 B"), "{text}");
        assert!(text.contains("trip.lto_priv.0 (was trip)"), "{text}");
        assert!(text.contains("8 B → —"), "{text}");
        let markdown = markdown_diff(&diff);
        assert!(
            markdown.contains("| `trip.lto_priv.0` (was `trip`) | 16 B → 24 B | +8 B |"),
            "{markdown}"
        );
        let dto = FramesDto::from_diff(&diff).expect("both sides are available");
        assert_eq!(dto.functions[2].change, "removed");
        assert_eq!(dto.functions[2].delta, None);
        assert_eq!(dto.functions[0].delta, Some(256));
    }
}
