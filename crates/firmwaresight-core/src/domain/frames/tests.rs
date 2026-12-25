//! Frame size semantics (ADR-0046 P2, P3, D11-3), each test named for the claim it protects.

use super::*;
use crate::domain::diff::{BindingChange, ByteChange, ChangeKind, Comparability, ParentAbsent};
use crate::domain::identity::Fact;
use crate::domain::symbol::SymbolSectionRef;

fn symbol(name: &str, address: u64, binding: SymbolBinding) -> Symbol {
    Symbol {
        name: Fact::known(name.to_owned()),
        address: Fact::known(address),
        size: Fact::known(0x20),
        kind: SymbolKind::Function,
        binding,
        section: SymbolSectionRef::Index(1),
    }
}

fn function(name: &str, address: u64) -> Symbol {
    symbol(name, address, SymbolBinding::Global)
}

fn fde(start: u64, frame: FdeFrame) -> FdeRecord {
    FdeRecord {
        start,
        end: start + 0x20,
        frame,
        frame_pointer: false,
    }
}

fn evidence(fdes: Vec<FdeRecord>) -> FrameEvidence {
    FrameEvidence::Available(FrameRecords {
        fdes,
        outside_code: 0,
        at_zero: 0,
    })
}

fn su(function: &str, bytes: u64) -> SuRow {
    SuRow {
        function: function.to_owned(),
        bytes,
        qualifier: SuQualifier::Static,
    }
}

fn available(frames: &Frames) -> (&[FunctionFrame], u64, Option<&SuCheck>) {
    let Frames::Available {
        functions,
        unmatched_fdes,
        su,
        ..
    } = frames
    else {
        panic!("frames are available");
    };
    (functions, *unmatched_fdes, su.as_ref())
}

fn frame_of<'a>(functions: &'a [FunctionFrame], name: &str) -> &'a FunctionFrame {
    functions
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("{name} is listed"))
}

#[test]
fn a_function_s_frame_is_its_fde_s_and_a_thumb_symbol_still_meets_its_fde() {
    let frames = frames(
        &evidence(vec![
            fde(0x100, FdeFrame::Bytes(24)),
            fde(0x200, FdeFrame::Bytes(0)),
        ]),
        // Thumb functions carry bit 0 in their symbol value; FDEs do not.
        &[function("step", 0x101), function("leaf", 0x201)],
        None,
    );
    let (functions, unmatched, su) = available(&frames);
    assert_eq!(frame_of(functions, "step").frame, Frame::Bytes(24));
    // A leaf that reserves nothing has a known 0, not an unknown.
    assert_eq!(frame_of(functions, "leaf").frame, Frame::Bytes(0));
    assert_eq!(unmatched, 0);
    assert!(su.is_none(), "no .su was given");
    assert_eq!(functions[0].name, "step", "largest frame first");
}

#[test]
fn a_function_without_an_fde_is_unknown_never_zero() {
    let frames = frames(
        &evidence(vec![fde(0x100, FdeFrame::Bytes(8))]),
        &[function("step", 0x101), function("asm_reset", 0x301)],
        None,
    );
    let (functions, ..) = available(&frames);
    assert_eq!(frame_of(functions, "asm_reset").frame, Frame::NoFde);
    assert_eq!(frame_of(functions, "asm_reset").frame.bytes(), None);
    assert_eq!(
        functions.last().map(|f| f.name.as_str()),
        Some("asm_reset"),
        "unknown last"
    );
    assert_eq!(frames.known(), Some((1, 2)));
}

#[test]
fn a_cfa_expression_or_an_fde_without_rows_makes_the_frame_unknown() {
    let frames = frames(
        &evidence(vec![fde(0x100, FdeFrame::Unknown)]),
        &[function("odd", 0x100)],
        None,
    );
    let (functions, ..) = available(&frames);
    assert_eq!(functions[0].frame, Frame::Unknown);
    assert_eq!(functions[0].frame.bytes(), None);
}

#[test]
fn weak_aliases_at_one_address_are_one_function_under_its_strong_name() {
    let frames = frames(
        &evidence(vec![fde(0x100, FdeFrame::Bytes(0))]),
        &[
            symbol("ADC_IRQHandler", 0x101, SymbolBinding::Weak),
            symbol("Default_Handler", 0x101, SymbolBinding::Global),
            symbol("CAN_IRQHandler", 0x101, SymbolBinding::Weak),
        ],
        None,
    );
    let (functions, ..) = available(&frames);
    assert_eq!(functions.len(), 1);
    assert_eq!(functions[0].name, "Default_Handler");
    assert_eq!(functions[0].aliases, ["ADC_IRQHandler", "CAN_IRQHandler"]);
}

#[test]
fn an_fde_at_no_function_symbol_is_counted_and_two_fdes_at_one_start_keep_the_larger_frame() {
    let frames = frames(
        &evidence(vec![
            fde(0x100, FdeFrame::Bytes(8)),
            fde(0x100, FdeFrame::Bytes(16)),
            fde(0x400, FdeFrame::Bytes(32)),
        ]),
        &[function("step", 0x101)],
        None,
    );
    let (functions, unmatched, _) = available(&frames);
    assert_eq!(frame_of(functions, "step").frame, Frame::Bytes(16));
    assert_eq!(unmatched, 1);
}

#[test]
fn su_rows_agree_differ_or_give_the_only_frame_and_each_is_counted() {
    let frames = frames(
        &evidence(vec![
            fde(0x100, FdeFrame::Bytes(24)),
            fde(0x200, FdeFrame::Bytes(16)),
        ]),
        &[
            function("step", 0x101),
            function("drift", 0x201),
            function("asm_reset", 0x301),
        ],
        Some(&[
            su("step", 24),
            su("drift", 40),
            su("asm_reset", 8),
            su("inlined_away", 12),
        ]),
    );
    let (functions, _, check) = available(&frames);
    let check = check.expect(".su was given");
    assert_eq!(check.rows, 4);
    assert_eq!((check.compared, check.agree), (2, 1));
    assert_eq!(
        check.mismatches,
        [SuMismatch {
            name: "drift".to_owned(),
            su: SuEntry {
                bytes: 40,
                qualifier: SuQualifier::Static
            },
            frame: 16,
        }],
        "a mismatch is reported, not resolved"
    );
    assert_eq!(check.su_only, 1, "asm_reset has a .su row and no FDE");
    assert_eq!(check.not_in_image, 1);
    // The frame stays what the FDE says; the row is shown beside it.
    assert_eq!(frame_of(functions, "drift").frame, Frame::Bytes(16));
    assert_eq!(frame_of(functions, "drift").su.map(|s| s.bytes), Some(40));
    assert_eq!(frame_of(functions, "asm_reset").frame, Frame::NoFde);
}

#[test]
fn a_name_two_rows_or_two_functions_share_is_not_joined() {
    let frames = frames(
        &evidence(vec![
            fde(0x100, FdeFrame::Bytes(8)),
            fde(0x200, FdeFrame::Bytes(16)),
            fde(0x300, FdeFrame::Bytes(4)),
        ]),
        // Two `static helper` in two files.
        &[
            function("helper", 0x101),
            function("helper", 0x201),
            function("init", 0x301),
        ],
        Some(&[
            su("helper", 8),
            su("helper", 16),
            su("init", 4),
            su("init", 4),
        ]),
    );
    let (functions, _, check) = available(&frames);
    let check = check.expect(".su was given");
    assert_eq!(check.ambiguous, 4);
    assert_eq!(check.compared, 0);
    assert!(functions.iter().all(|f| f.su.is_none()));
}

#[test]
fn a_dynamic_su_row_is_counted_as_dynamic() {
    let frames = frames(
        &evidence(vec![fde(0x100, FdeFrame::Bytes(16))]),
        &[function("scratch", 0x101)],
        Some(&[SuRow {
            function: "scratch".to_owned(),
            bytes: 16,
            qualifier: SuQualifier::Dynamic,
        }]),
    );
    let (_, _, check) = available(&frames);
    let check = check.expect(".su was given");
    assert_eq!((check.dynamic, check.agree), (1, 1));
}

#[test]
fn without_call_frame_information_there_are_no_frames_and_the_reason_is_kept() {
    let frames = frames(
        &FrameEvidence::unavailable("no .debug_frame"),
        &[function("step", 0x101)],
        Some(&[su("step", 8)]),
    );
    assert_eq!(
        frames,
        Frames::Unavailable {
            reason: "no .debug_frame".to_owned()
        }
    );
    assert_eq!(frames.known(), None);
}

fn row(name: &str, base: Option<&str>, target: Option<&str>) -> SymbolChange {
    SymbolChange {
        change: match (base, target) {
            (Some(_), Some(_)) => ChangeKind::Changed,
            (None, _) => ChangeKind::Added,
            _ => ChangeKind::Removed,
        },
        name: name.to_owned(),
        name_known: true,
        ambiguous: false,
        kind: "Function".to_owned(),
        binding: "Global".to_owned(),
        base: None,
        target: None,
        size: ByteChange {
            base: None,
            target: None,
            delta: None,
            comparability: Comparability::Unknown,
            reason: None,
        },
        differing_fields: Vec::new(),
        indeterminate_fields: Vec::new(),
        pairing: None,
        binding_change: BindingChange::None,
        base_name: base.map(str::to_owned),
        target_name: target.map(str::to_owned),
        clone_of: None,
        base_fragments: Vec::new(),
        target_fragments: Vec::new(),
        parent_absent: ParentAbsent::None,
    }
}

fn side(entries: &[(&str, u64, Option<u64>)]) -> Frames {
    let symbols: Vec<Symbol> = entries
        .iter()
        .map(|&(name, address, _)| function(name, address))
        .collect();
    let fdes = entries
        .iter()
        .filter_map(|&(_, address, frame)| frame.map(|bytes| fde(address, FdeFrame::Bytes(bytes))))
        .collect();
    frames(&evidence(fdes), &symbols, None)
}

#[test]
fn a_frame_that_grew_without_the_code_moving_is_still_a_change() {
    // `sub sp, #16` → `sub sp, #32` keeps the size and the address, so the symbol comparison calls the
    // function unchanged and lists no row for it. Frames are matched by name, not by those rows.
    let base = side(&[("step", 0x100, Some(16)), ("same", 0x200, Some(8))]);
    let target = side(&[("step", 0x100, Some(32)), ("same", 0x200, Some(8))]);
    let diff = compare(&base, &target, &[]);
    assert_eq!(
        diff.functions,
        [FrameChange {
            name: "step".to_owned(),
            base_name: None,
            base: Some(16),
            target: Some(32),
        }]
    );
    assert_eq!(diff.functions[0].delta(), Some(16));
    assert_eq!(diff.unchanged_functions, 1);
}

#[test]
fn an_lto_rename_core_paired_is_one_function() {
    let base = side(&[("trip_resolve", 0x100, Some(16))]);
    let target = side(&[("trip_resolve.lto_priv.0", 0x180, Some(24))]);
    let diff = compare(
        &base,
        &target,
        &[row(
            "trip_resolve",
            Some("trip_resolve"),
            Some("trip_resolve.lto_priv.0"),
        )],
    );
    assert_eq!(
        diff.functions,
        [FrameChange {
            name: "trip_resolve.lto_priv.0".to_owned(),
            base_name: Some("trip_resolve".to_owned()),
            base: Some(16),
            target: Some(24),
        }]
    );
}

#[test]
fn added_and_removed_functions_carry_their_frame_and_no_delta() {
    let base = side(&[("old", 0x100, Some(40))]);
    let target = side(&[("new", 0x100, Some(8))]);
    let diff = compare(&base, &target, &[]);
    assert_eq!(diff.functions.len(), 2);
    assert_eq!(diff.functions[0].name, "old", "the larger frame first");
    assert_eq!(
        (diff.functions[0].base, diff.functions[0].target),
        (Some(40), None)
    );
    assert_eq!(diff.functions[0].delta(), None);
    assert_eq!(
        (diff.functions[1].base, diff.functions[1].target),
        (None, Some(8))
    );
}

#[test]
fn a_frame_unknown_on_either_side_or_a_shared_name_is_not_compared() {
    let base = side(&[
        ("asm_reset", 0x100, None),
        ("helper", 0x200, Some(8)),
        ("helper", 0x300, Some(8)),
    ]);
    let target = side(&[
        ("asm_reset", 0x100, None),
        ("helper", 0x200, Some(8)),
        ("helper", 0x300, Some(12)),
    ]);
    let diff = compare(&base, &target, &[]);
    assert!(diff.functions.is_empty());
    assert_eq!(diff.not_compared, 2);
    // An added function whose frame is unknown is not listed either: "added, frame unknown" says nothing.
    let target = side(&[("asm_new", 0x100, None)]);
    let diff = compare(&side(&[]), &target, &[]);
    assert!(diff.functions.is_empty());
    assert_eq!(diff.not_compared, 1);
}

#[test]
fn with_a_side_unavailable_nothing_is_compared_and_the_side_says_why() {
    let base = Frames::Unavailable {
        reason: "a stored build keeps no DWARF facts".to_owned(),
    };
    let diff = compare(&base, &side(&[("step", 0x100, Some(8))]), &[]);
    assert!(diff.functions.is_empty());
    assert_eq!((diff.unchanged_functions, diff.not_compared), (0, 0));
    assert!(diff.any_available());
    assert!(matches!(diff.base, SideState::Unavailable { .. }));
}

#[test]
fn a_long_list_is_cut_and_counted() {
    let base_entries: Vec<(String, u64, Option<u64>)> = (0..40u64)
        .map(|i| (format!("f{i:02}"), 0x100 * (i + 1), Some(8)))
        .collect();
    let target_entries: Vec<(String, u64, Option<u64>)> = (0..40u64)
        .map(|i| (format!("f{i:02}"), 0x100 * (i + 1), Some(8 + 4 * (i + 1))))
        .collect();
    let to_side = |entries: &[(String, u64, Option<u64>)]| {
        side(
            &entries
                .iter()
                .map(|(n, a, f)| (n.as_str(), *a, *f))
                .collect::<Vec<_>>(),
        )
    };
    let diff = compare(&to_side(&base_entries), &to_side(&target_entries), &[]);
    assert_eq!(diff.functions.len(), MAX_LISTED_FUNCTIONS);
    assert_eq!(diff.omitted_functions, 10);
    assert_eq!(diff.functions[0].name, "f39", "the largest change first");
}

fn with_aliases(
    name: &str,
    aliases: &[&str],
    address: u64,
    bytes: u64,
) -> (Vec<Symbol>, FdeRecord) {
    let mut symbols = vec![function(name, address)];
    symbols.extend(
        aliases
            .iter()
            .map(|alias| symbol(alias, address, SymbolBinding::Weak)),
    );
    (symbols, fde(address, FdeFrame::Bytes(bytes)))
}

#[test]
fn a_function_with_aliases_is_counted_once_and_an_alias_gone_is_not_a_removal() {
    let (base_symbols, base_fde) =
        with_aliases("Default_Handler", &["IRQ_Timer", "IRQ_Uart"], 0x100, 0);
    // The target keeps the handler but no longer aliases IRQ_Uart to it.
    let (target_symbols, target_fde) = with_aliases("Default_Handler", &["IRQ_Timer"], 0x100, 0);
    let base = frames(&evidence(vec![base_fde]), &base_symbols, None);
    let target = frames(&evidence(vec![target_fde]), &target_symbols, None);
    let diff = compare(&base, &target, &[]);
    assert!(diff.functions.is_empty(), "{:?}", diff.functions);
    assert_eq!(diff.unchanged_functions, 1);
}

#[test]
fn a_removed_function_is_named_once_without_a_was() {
    let diff = compare(&side(&[("retired", 0x100, Some(16))]), &side(&[]), &[]);
    assert_eq!(diff.functions.len(), 1);
    assert_eq!(diff.functions[0].name, "retired");
    assert_eq!(diff.functions[0].base_name, None);
}

#[test]
fn a_weak_and_a_strong_symbol_of_one_name_at_one_address_are_one_name() {
    let frames = frames(
        &evidence(vec![fde(0x100, FdeFrame::Bytes(8))]),
        &[
            symbol("SysTick_Handler", 0x101, SymbolBinding::Weak),
            symbol("SysTick_Handler", 0x101, SymbolBinding::Global),
        ],
        Some(&[su("SysTick_Handler", 8)]),
    );
    let (functions, _, check) = available(&frames);
    assert_eq!(functions.len(), 1);
    assert!(
        functions[0].aliases.is_empty(),
        "{:?}",
        functions[0].aliases
    );
    assert_eq!(check.map(|c| (c.agree, c.ambiguous)), Some((1, 0)));
    let diff = compare(&frames, &frames, &[]);
    assert_eq!(diff.unchanged_functions, 1);
}

#[test]
fn a_function_whose_aliases_meet_two_functions_is_not_compared() {
    let (base_symbols, base_fde) = with_aliases("f", &["a", "b"], 0x100, 8);
    let base = frames(&evidence(vec![base_fde]), &base_symbols, None);
    let target = side(&[("a", 0x100, Some(8)), ("b", 0x200, Some(16))]);
    let diff = compare(&base, &target, &[]);
    assert!(diff.functions.is_empty(), "{:?}", diff.functions);
    assert_eq!(diff.unchanged_functions, 0);
    assert_eq!(diff.not_compared, 2);
}

// A large comparison stays linear: the split check once counted over every pair for each pair, which
// took 5 s at 50,000 functions in a release build (this test: 14 s in debug, now 0.3 s).
#[test]
fn a_large_comparison_counts_every_function_without_quadratic_work() {
    let entries = |grow: u64| -> Vec<(String, u64, Option<u64>)> {
        (0..20_000u64)
            .map(|i| {
                (
                    format!("f{i:05}"),
                    0x100 * (i + 1),
                    Some(8 + grow * (i % 2)),
                )
            })
            .collect()
    };
    let to_side = |entries: &[(String, u64, Option<u64>)]| {
        side(
            &entries
                .iter()
                .map(|(n, a, f)| (n.as_str(), *a, *f))
                .collect::<Vec<_>>(),
        )
    };
    let diff = compare(&to_side(&entries(0)), &to_side(&entries(4)), &[]);
    assert_eq!(diff.unchanged_functions, 10_000);
    assert_eq!(diff.not_compared, 0);
    assert_eq!(diff.functions.len(), MAX_LISTED_FUNCTIONS);
    assert_eq!(diff.omitted_functions, 10_000 - MAX_LISTED_FUNCTIONS);
}
