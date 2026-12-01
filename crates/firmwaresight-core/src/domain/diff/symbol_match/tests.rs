//! Pairing rules, one case each (ADR-0043 D1, D2). The names are the shapes the user report and the
//! `fixtures/elf/lto` builds actually produced.

use super::*;

fn sym(ordinal: i64, name: &str, kind: &str, binding: &str, size: u64) -> DiffSymbol {
    DiffSymbol {
        ordinal,
        name: Fact::known(name.to_owned()),
        address: Some(0x0800_0000 + ordinal as u64 * 0x40),
        size: Fact::known(size),
        kind: kind.to_owned(),
        binding: binding.to_owned(),
        section_ref: "Index(1)".to_owned(),
    }
}

fn func(ordinal: i64, name: &str, binding: &str, size: u64) -> DiffSymbol {
    sym(ordinal, name, "Function", binding, size)
}

fn rows_named<'a>(rows: &'a [SymbolChange], name: &str) -> Vec<&'a SymbolChange> {
    rows.iter()
        .filter(|row| {
            row.name == name
                || row.base_name.as_deref() == Some(name)
                || row.target_name.as_deref() == Some(name)
        })
        .collect()
}

#[test]
fn bookkeeping_symbols_are_counted_and_left_out() {
    let base = vec![
        sym(0, "$t", "NotType", "Local", 0),
        sym(1, "$t", "NotType", "Local", 0),
        sym(2, "$d", "NotType", "Local", 0),
        sym(3, "main.c", "File", "Local", 0),
        sym(4, ".text", "Section", "Local", 0),
        func(5, "main", "Global", 8),
        sym(6, "$foo", "NotType", "Local", 4),
    ];
    // Same ordinal on both sides, so `main` sits at the same address.
    let target = vec![
        sym(0, "$t", "NotType", "Local", 0),
        func(5, "main", "Global", 8),
    ];
    let (rows, unchanged, comparison) = diff_symbols(&base, &target);
    assert_eq!(unchanged, 1, "main");
    assert_eq!(
        comparison.excluded_base,
        BookkeepingCounts {
            mapping: 3,
            file: 1,
            section: 1
        }
    );
    assert_eq!(comparison.excluded_target.mapping, 1);
    assert_eq!(
        (comparison.raw_total_base, comparison.raw_total_target),
        (7, 2)
    );
    // `$foo` is not a mapping symbol: it is compared, and removed.
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "$foo");
    assert!(
        rows.iter().all(|row| !row.ambiguous),
        "no mapping symbol reaches ambiguity"
    );
}

#[test]
fn a_global_and_a_static_of_one_name_still_pair_separately() {
    let base = vec![
        func(0, "scale", "Global", 10),
        func(1, "scale", "Local", 20),
    ];
    let target = vec![
        func(0, "scale", "Global", 12),
        func(1, "scale", "Local", 20),
    ];
    let (rows, unchanged, comparison) = diff_symbols(&base, &target);
    assert_eq!(unchanged, 1);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].binding.as_str(), rows[0].size.delta),
        ("Global", Some(2))
    );
    assert_eq!(comparison.exact, 2);
}

#[test]
fn a_binding_change_pairs_in_round_two_in_both_directions() {
    let base = vec![
        sym(0, "foc_parameter_table", "Object", "Global", 2260),
        func(1, "gain_of.isra.0", "Local", 24),
    ];
    let target = vec![
        sym(0, "foc_parameter_table", "Object", "Local", 2260),
        func(1, "gain_of.isra.0", "Global", 24),
    ];
    let (rows, _, comparison) = diff_symbols(&base, &target);
    let table = rows_named(&rows, "foc_parameter_table");
    assert_eq!(table.len(), 1);
    assert_eq!(table[0].change, ChangeKind::Changed);
    assert_eq!(table[0].binding_change, BindingChange::Localized);
    assert_eq!(table[0].differing_fields, ["binding"]);
    let clone = rows_named(&rows, "gain_of.isra.0");
    assert_eq!(clone[0].binding_change, BindingChange::Globalized);
    assert_eq!(clone[0].pairing, Some(SymbolPairing::Exact));
    assert_eq!((comparison.localized, comparison.globalized), (1, 1));
}

#[test]
fn an_lto_rename_pairs_in_round_three_with_its_binding_change() {
    // `t foo` -> `T foo.lto_priv.0`: the user report's foc_current_step_internal.
    let base = vec![func(0, "foc_current_step_internal", "Local", 1300)];
    let target = vec![func(
        0,
        "foc_current_step_internal.lto_priv.0",
        "Global",
        1360,
    )];
    let (rows, _, comparison) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.change, ChangeKind::Changed);
    assert_eq!(row.name, "foc_current_step_internal");
    assert_eq!(row.pairing, Some(SymbolPairing::Renamed));
    assert_eq!(row.binding_change, BindingChange::Globalized);
    assert_eq!(
        row.target_name.as_deref(),
        Some("foc_current_step_internal.lto_priv.0")
    );
    assert_eq!(row.size.delta, Some(60));
    assert!(row.differing_fields.contains(&"name".to_owned()));
    assert_eq!(comparison.renamed, 1);
}

#[test]
fn a_stacked_fragment_rename_pairs_as_a_rename_when_its_parent_is_gone() {
    let base = vec![func(0, "trip_resolve.part.0", "Local", 200)];
    let target = vec![func(0, "trip_resolve.part.0.lto_priv.0", "Global", 196)];
    let (rows, _, _) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].pairing, Some(SymbolPairing::Renamed));
    assert_eq!(rows[0].name, "trip_resolve.part.0");
    assert!(rows[0].base_fragments.is_empty() && rows[0].target_fragments.is_empty());
}

#[test]
fn a_clone_is_never_paired_with_the_function_it_was_cloned_from() {
    let base = vec![func(0, "shaped", "Local", 40)];
    let target = vec![
        func(0, "shaped", "Local", 40),
        func(1, "shaped.constprop.0", "Local", 16),
    ];
    let (rows, unchanged, comparison) = diff_symbols(&base, &target);
    assert_eq!(unchanged, 1, "the original pairs with itself");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].change, ChangeKind::Added);
    assert_eq!(rows[0].pairing, Some(SymbolPairing::Clone));
    assert_eq!(rows[0].clone_of.as_deref(), Some("shaped"));
    assert_eq!(comparison.clone, 1);
}

#[test]
fn fragments_fold_into_their_parent_on_each_side() {
    let base = vec![func(0, "calibration_poll", "Global", 100)];
    let target = vec![
        func(0, "calibration_poll", "Global", 60),
        func(1, "calibration_poll.part.0", "Local", 50),
        func(2, "calibration_poll.cold", "Local", 6),
    ];
    let (rows, _, comparison) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 1, "one function, one row");
    let row = &rows[0];
    assert_eq!(row.pairing, Some(SymbolPairing::WithFragments));
    assert_eq!(
        (row.size.base, row.size.target, row.size.delta),
        (Some(100), Some(116), Some(16))
    );
    assert_eq!(
        row.target_fragments,
        ["calibration_poll.cold", "calibration_poll.part.0"]
    );
    assert_eq!(comparison.with_fragments, 1);
}

#[test]
fn a_fragment_with_an_unknown_size_makes_the_parent_unknown_not_smaller() {
    let base = vec![func(0, "f", "Global", 10)];
    let mut fragment = func(1, "f.part.0", "Local", 0);
    fragment.size = Fact::unknown("size 0");
    let target = vec![func(0, "f", "Global", 10), fragment];
    let (rows, _, _) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].size.delta, None);
    assert!(rows[0].indeterminate_fields.contains(&"size".to_owned()));
}

#[test]
fn a_rename_whose_name_repeats_on_a_whole_side_is_ambiguous_not_paired() {
    // Base: a global and a static `scale`. Target: the global, and `scale.lto_priv.0`. The static could be the
    // renamed one, but "scale" repeats on the base side, so nothing proves it.
    let base = vec![
        func(0, "scale", "Global", 12),
        func(1, "scale", "Local", 20),
    ];
    let target = vec![
        func(0, "scale", "Global", 12),
        func(1, "scale.lto_priv.0", "Global", 20),
    ];
    let (rows, unchanged, comparison) = diff_symbols(&base, &target);
    assert_eq!(unchanged, 1, "the global pairs exactly");
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|row| row.ambiguous && row.pairing.is_none())
    );
    assert_eq!(comparison.renamed, 0);
}

#[test]
fn a_renamed_copy_beside_its_original_is_added_not_paired() {
    let base = vec![func(0, "step", "Local", 40)];
    let target = vec![
        func(0, "step", "Local", 40),
        func(1, "step.lto_priv.0", "Global", 40),
    ];
    let (rows, unchanged, _) = diff_symbols(&base, &target);
    assert_eq!(unchanged, 1);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].change, ChangeKind::Added);
    assert_eq!(rows[0].pairing, None);
}

#[test]
fn a_lone_row_whose_counterpart_is_ambiguous_is_ambiguous_too() {
    // Two file-local `foo` in the base, one global `foo` in the target: the global may be either of them.
    let base = vec![func(0, "foo", "Local", 8), func(1, "foo", "Local", 12)];
    let target = vec![func(0, "foo", "Global", 12)];
    let (rows, _, _) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter().all(|row| row.ambiguous),
        "the target row is not a clean addition: {rows:?}"
    );
}

#[test]
fn an_exact_key_that_repeats_stays_ambiguous_and_goes_no_further() {
    let base = vec![func(0, "isr", "Local", 4), func(1, "isr", "Local", 4)];
    let target = vec![func(0, "isr", "Local", 4)];
    let (rows, unchanged, _) = diff_symbols(&base, &target);
    assert_eq!(unchanged, 0);
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.ambiguous));
}

// ---------------------------------------------------------------- round 4 (ADR-0043 A1)

#[test]
fn a_parent_only_in_the_base_pairs_with_its_fragment_in_the_target() {
    // The FalconFOC case: LTO inlined `foc_board_encoder_lut_fit` away and kept only its split-off body.
    let base = vec![func(0, "foc_board_encoder_lut_fit", "Global", 1068)];
    let target = vec![func(0, "foc_board_encoder_lut_fit.part.0", "Local", 932)];
    let (rows, _, comparison) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 1, "one function, one row: {rows:?}");
    let row = &rows[0];
    assert_eq!(row.change, ChangeKind::Changed);
    assert_eq!(row.name, "foc_board_encoder_lut_fit");
    assert_eq!(row.pairing, Some(SymbolPairing::WithFragments));
    assert_eq!(row.parent_absent, ParentAbsent::Target);
    assert_eq!(row.target_fragments, ["foc_board_encoder_lut_fit.part.0"]);
    assert_eq!(
        (row.size.base, row.size.target, row.size.delta),
        (Some(1068), Some(932), Some(-136))
    );
    assert_eq!((comparison.with_fragments, comparison.exact), (1, 0));
    // A global parent against a local fragment is not a binding change, and the target holds no symbol named
    // `foc_board_encoder_lut_fit`.
    assert_eq!(row.binding_change, BindingChange::None);
    assert!(!row.differing_fields.contains(&"binding".to_owned()));
    assert_eq!(comparison.localized + comparison.globalized, 0);
    assert_eq!(row.base_name.as_deref(), Some("foc_board_encoder_lut_fit"));
    assert_eq!(row.target_name, None);
}

#[test]
fn a_parent_only_in_the_target_pairs_the_other_way() {
    let base = vec![
        func(0, "f.part.0", "Local", 40),
        func(1, "f.cold", "Local", 8),
    ];
    let target = vec![func(0, "f", "Global", 60)];
    let (rows, _, _) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].parent_absent, ParentAbsent::Base);
    assert_eq!(rows[0].base_fragments, ["f.cold", "f.part.0"]);
    assert_eq!(
        (rows[0].size.base, rows[0].size.target),
        (Some(48), Some(60))
    );
}

#[test]
fn fragments_of_one_parent_pair_when_neither_side_has_the_parent() {
    let base = vec![func(0, "g.part.0", "Local", 30)];
    let target = vec![func(0, "g.part.1", "Local", 34)];
    let (rows, _, _) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].parent_absent, ParentAbsent::Both);
    assert_eq!(rows[0].size.delta, Some(4));
}

#[test]
fn a_stacked_rename_still_pairs_as_a_rename_not_as_a_fragment_group() {
    let base = vec![func(0, "trip_resolve.part.0", "Local", 200)];
    let target = vec![func(0, "trip_resolve.part.0.lto_priv.0", "Global", 196)];
    let (rows, _, _) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].pairing, Some(SymbolPairing::Renamed));
    assert_eq!(rows[0].parent_absent, ParentAbsent::None);
}

#[test]
fn a_parent_stem_held_by_two_plain_functions_is_never_grouped() {
    // Two `h` on the base side (a static in each of two files): which one the fragment belongs to is unknown.
    let base = vec![func(0, "h", "Local", 10), func(1, "h", "Local", 12)];
    let target = vec![func(0, "h.part.0", "Local", 9)];
    let (rows, _, _) = diff_symbols(&base, &target);
    assert!(
        rows.iter()
            .all(|row| row.pairing != Some(SymbolPairing::WithFragments)),
        "{rows:?}"
    );
    assert_eq!(rows.len(), 3);
}

#[test]
fn a_clone_is_never_part_of_a_fragment_group() {
    let base = vec![func(0, "k", "Global", 50)];
    let target = vec![func(0, "k.constprop.0", "Local", 20)];
    let (rows, _, _) = diff_symbols(&base, &target);
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .any(|row| row.pairing == Some(SymbolPairing::Clone))
    );
}
