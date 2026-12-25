//! The frame size reader (ADR-0046 D11-3) on the committed `-g -fstack-usage` builds in
//! `fixtures/elf/frames`, checked against the `.su` files GCC wrote for them, and on a build without `-g`.

use std::path::{Path, PathBuf};

use firmwaresight_artifact::dwarf;
use firmwaresight_core::domain::frames::FrameEvidence;
#[cfg(feature = "dwarf")]
use firmwaresight_core::domain::frames::{Frame, Frames, SuCheck, frames};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/elf")
}

fn fixture(relative: &str) -> Vec<u8> {
    let path = root().join(relative);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[cfg(feature = "dwarf")]
fn read(variant: &str) -> Frames {
    let bytes = fixture(&format!("frames/{variant}/firmware.elf"));
    let request = firmwaresight_artifact::AnalysisRequest::new(
        root().join(format!("frames/{variant}/firmware.elf")),
    );
    let analysis = firmwaresight_artifact::analyze(&request).expect("the fixture analyzes");
    let su = firmwaresight_artifact::stack_usage::read(&[root().join(format!("frames/{variant}"))])
        .expect("the fixture's .su files read");
    assert_eq!(su.malformed, 0);
    assert_eq!(dwarf::frame_evidence(&bytes), analysis.frames);
    frames(
        &analysis.frames,
        analysis.snapshot.symbols(),
        Some(&su.rows),
    )
}

#[cfg(feature = "dwarf")]
fn frame(frames: &Frames, name: &str) -> Frame {
    let Frames::Available { functions, .. } = frames else {
        panic!("the fixture carries .debug_frame");
    };
    functions
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("{name}"))
        .frame
}

#[cfg(feature = "dwarf")]
fn check(frames: &Frames) -> &SuCheck {
    let Frames::Available {
        su: Some(check), ..
    } = frames
    else {
        panic!(".su was given");
    };
    check
}

#[cfg(feature = "dwarf")]
#[test]
fn every_frame_equals_the_su_row_gcc_wrote_for_it() {
    let v1 = read("v1");
    let check = check(&v1);
    assert_eq!(check.rows, 9);
    // The two `static helper` share a name with each other: their rows are not joined. Every other row is.
    assert_eq!((check.compared, check.agree, check.ambiguous), (7, 7, 2));
    assert!(check.mismatches.is_empty(), "{:?}", check.mismatches);
    assert_eq!(check.dynamic, 1, "scratch grows its frame with alloca");
    assert_eq!(frame(&v1, "big_local"), Frame::Bytes(264));
    assert_eq!(
        frame(&v1, "leaf"),
        Frame::Bytes(0),
        "a leaf reserves nothing: a known 0"
    );
    assert_eq!(
        frame(&v1, "asm_step"),
        Frame::NoFde,
        "assembly without CFI: unknown, never 0"
    );
}

#[cfg(feature = "dwarf")]
#[test]
fn a_frame_pointer_build_still_gives_the_frame_gcc_reserved() {
    // At -O0 GCC moves the CFA to r7 after the prologue, in every function.
    let o0 = read("v1-O0");
    let Frames::Available { functions, .. } = &o0 else {
        panic!("the fixture carries .debug_frame");
    };
    assert!(
        functions
            .iter()
            .filter(|f| f.frame != Frame::NoFde)
            .all(|f| f.frame_pointer)
    );
    let check = check(&o0);
    assert_eq!((check.compared, check.agree), (7, 7));
    assert_eq!(frame(&o0, "big_local"), Frame::Bytes(288));
}

#[cfg(feature = "dwarf")]
#[test]
fn weak_aliases_are_one_function() {
    let v1 = read("v1");
    let Frames::Available { functions, .. } = &v1 else {
        panic!("the fixture carries .debug_frame");
    };
    let handler = functions
        .iter()
        .find(|f| f.name == "Default_Handler")
        .expect("listed under its strong name");
    assert_eq!(handler.aliases, ["IRQ_Timer", "IRQ_Uart"]);
}

#[cfg(feature = "dwarf")]
#[test]
fn reading_twice_gives_the_same_frames() {
    assert_eq!(read("v2"), read("v2"));
}

#[test]
fn a_build_without_g_has_no_frames_and_says_why() {
    let evidence = dwarf::frame_evidence(&fixture("lto/nolto/firmware.elf"));
    let FrameEvidence::Unavailable { reason } = evidence else {
        panic!("fixtures/elf/lto is built without -g");
    };
    #[cfg(feature = "dwarf")]
    assert_eq!(reason, dwarf::NO_DEBUG_FRAME);
    #[cfg(not(feature = "dwarf"))]
    assert_eq!(reason, dwarf::NOT_BUILT_IN);
}

#[cfg(feature = "dwarf")]
#[test]
fn a_discarded_function_gives_no_frame_to_a_function_at_address_0() {
    use firmwaresight_core::domain::identity::Fact;

    // `hal_unused` reserves 16 B. The linker discarded it and left its entry at address 0, inside `.text`.
    let elf = root().join("sources/zero/firmware.elf");
    let analysis =
        firmwaresight_artifact::analyze(&firmwaresight_artifact::AnalysisRequest::new(elf))
            .expect("the fixture analyzes");
    let mut symbols = analysis.snapshot.symbols().to_vec();
    let mut reset = symbols
        .iter()
        .find(|symbol| symbol.name.value().is_some_and(|name| name == "hal_ready"))
        .expect("hal_ready is in the image")
        .clone();
    reset.name = Fact::known("reset".to_owned());
    reset.address = Fact::known(1);
    symbols.push(reset);

    let frames = frames(&analysis.frames, &symbols, None);
    assert_eq!(frame(&frames, "reset"), Frame::NoFde);
    assert_eq!(frame(&frames, "control_step"), Frame::Bytes(24));
}
