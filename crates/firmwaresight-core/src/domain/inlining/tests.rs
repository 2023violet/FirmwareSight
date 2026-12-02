//! Inline attribution semantics (ADR-0046 P2, P3), each test named for the claim it protects.

use super::*;
use crate::domain::diff::{BindingChange, ByteChange, ChangeKind, Comparability, ParentAbsent};
use crate::domain::identity::Fact;
use crate::domain::symbol::{SymbolBinding, SymbolSectionRef};

fn function(name: &str, address: u64, size: u64) -> Symbol {
    Symbol {
        name: Fact::known(name.to_owned()),
        address: Fact::known(address),
        size: Fact::known(size),
        kind: SymbolKind::Function,
        binding: SymbolBinding::Global,
        section: SymbolSectionRef::Index(1),
    }
}

fn site(origin: &str, ranges: &[(u64, u64)]) -> InlineSite {
    InlineSite {
        origin: origin.to_owned(),
        ranges: ranges.to_vec(),
    }
}

/// `step` at 0x100..0x180 holds two inlined sites; `helper` at 0x200 is covered and holds none; `libm` at
/// 0x300 is not covered by any DWARF function.
fn records() -> InlineEvidence {
    InlineEvidence::Available(InlineRecords {
        subprograms: vec![(0x100, 0x180), (0x200, 0x220)],
        sites: vec![
            site("clamp", &[(0x110, 0x130)]),
            site("filter", &[(0x140, 0x150), (0x160, 0x168)]),
        ],
        sites_without_code: 3,
        unresolved_origins: 0,
    })
}

fn symbols() -> Vec<Symbol> {
    vec![
        // Thumb functions carry bit 0 in their symbol value.
        function("step", 0x101, 0x80),
        function("helper", 0x201, 0x20),
        function("libm", 0x301, 0x40),
    ]
}

#[test]
fn a_function_s_bytes_split_into_its_own_and_each_inlined_function() {
    let InlineAttribution::Available {
        functions,
        unattributed_functions,
        unattributed_bytes,
        function_bytes,
        sites_without_code,
        ..
    } = attribute(&records(), &symbols())
    else {
        panic!("DWARF is present");
    };
    let step = &functions[0];
    assert_eq!(step.name, "step");
    assert_eq!(
        (step.size, step.own, step.inlined),
        (0x80, 0x80 - 0x38, 0x38)
    );
    assert_eq!(step.origins[0].origin, "clamp");
    assert_eq!((step.origins[0].bytes, step.origins[0].sites), (0x20, 1));
    assert_eq!(step.origins[1].bytes, 0x18);
    // A covered function with no site is all its own code: DWARF says so.
    assert_eq!((functions[1].own, functions[1].inlined), (0x20, 0));
    // A function no DWARF covers is unattributed, never "all its own".
    assert_eq!(functions.len(), 2);
    assert_eq!((unattributed_functions, unattributed_bytes), (1, 0x40));
    assert_eq!(function_bytes, 0x80 + 0x20 + 0x40);
    assert_eq!(sites_without_code, 3);
}

#[test]
fn no_dwarf_is_unavailable_with_its_reason_not_zero_inlined_bytes() {
    let attribution = attribute(&InlineEvidence::unavailable("no .debug_info"), &symbols());
    assert_eq!(attribution.inlined_bytes(), None);
    assert!(matches!(
        attribution,
        InlineAttribution::Unavailable { ref reason } if reason == "no .debug_info"
    ));
}

#[test]
fn a_site_is_counted_only_where_its_code_lies_inside_the_symbol() {
    // One site straddles `hot` and its split-off `hot.cold` fragment.
    let evidence = InlineEvidence::Available(InlineRecords {
        subprograms: vec![(0x100, 0x140), (0x400, 0x420)],
        sites: vec![site("checksum", &[(0x130, 0x140), (0x400, 0x408)])],
        sites_without_code: 0,
        unresolved_origins: 0,
    });
    let attribution = attribute(
        &evidence,
        &[
            function("hot", 0x100, 0x40),
            function("hot.cold", 0x400, 0x20),
        ],
    );
    let InlineAttribution::Available { functions, .. } = attribution else {
        panic!("available");
    };
    assert_eq!(functions[0].inlined, 0x10);
    assert_eq!(functions[1].inlined, 0x08);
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

#[test]
fn a_changed_function_s_growth_splits_into_own_and_inlined_per_origin() {
    // Base: `step` holds no inline site. Target: `clamp` was inlined into it.
    let base = attribute(
        &InlineEvidence::Available(InlineRecords {
            subprograms: vec![(0x100, 0x140)],
            sites: Vec::new(),
            sites_without_code: 0,
            unresolved_origins: 0,
        }),
        &[function("step", 0x100, 0x40)],
    );
    let target = attribute(&records(), &symbols());
    let diff = compare_changes(&base, &target, &[row("step", Some("step"), Some("step"))]);
    assert_eq!(diff.base, SideState::Available);
    let step = &diff.functions[0];
    assert_eq!(
        step.base,
        Some(SideSplit {
            size: 0x40,
            own: 0x40,
            inlined: 0
        })
    );
    assert_eq!(step.target.as_ref().map(|s| s.inlined), Some(0x38));
    // DWARF covers the base function and records no `clamp` there: a known 0.
    assert_eq!(step.origins[0].origin, "clamp");
    assert_eq!(
        (step.origins[0].base, step.origins[0].target),
        (Some(0), Some(0x20))
    );
}

#[test]
fn a_side_without_dwarf_is_unknown_in_every_row_never_zero() {
    let base = attribute(&InlineEvidence::unavailable("built without -g"), &[]);
    let target = attribute(&records(), &symbols());
    let diff = compare_changes(&base, &target, &[row("step", Some("step"), Some("step"))]);
    assert_eq!(
        diff.base,
        SideState::Unavailable {
            reason: "built without -g".to_owned()
        }
    );
    assert!(diff.any_available());
    assert_eq!(diff.functions[0].base, None);
    assert!(diff.functions[0].origins.iter().all(|o| o.base.is_none()));
}

#[test]
fn rows_without_inlined_code_on_either_side_and_ambiguous_rows_are_not_listed() {
    let attribution = attribute(&records(), &symbols());
    let mut ambiguous = row("step", Some("step"), Some("step"));
    ambiguous.ambiguous = true;
    let diff = compare_changes(
        &attribution,
        &attribution,
        &[row("helper", Some("helper"), Some("helper")), ambiguous],
    );
    assert!(diff.functions.is_empty());
    assert_eq!(diff.omitted_functions, 0);
}

#[test]
fn neither_side_with_dwarf_has_nothing_to_show() {
    let none = attribute(&InlineEvidence::unavailable("no .debug_info"), &symbols());
    let diff = compare_changes(&none, &none, &[row("step", Some("step"), Some("step"))]);
    assert!(!diff.any_available());
    assert!(diff.functions.is_empty());
}

#[test]
fn a_site_described_twice_is_counted_once() {
    // LTO can describe one function in two units: the same subprogram and site twice.
    let evidence = InlineEvidence::Available(InlineRecords {
        subprograms: vec![(0x100, 0x180), (0x100, 0x180)],
        sites: vec![
            site("clamp", &[(0x110, 0x130)]),
            site("clamp", &[(0x110, 0x130)]),
            site("filter", &[(0x120, 0x140)]),
        ],
        sites_without_code: 0,
        unresolved_origins: 0,
    });
    let InlineAttribution::Available { functions, .. } =
        attribute(&evidence, &[function("step", 0x101, 0x80)])
    else {
        panic!("available");
    };
    let step = &functions[0];
    // 0x110..0x140 once: 0x30, not 0x20 + 0x20 + 0x20.
    assert_eq!((step.inlined, step.own), (0x30, 0x50));
    assert_eq!(step.origins[0].origin, "clamp");
    assert_eq!((step.origins[0].bytes, step.origins[0].sites), (0x20, 2));
}

#[test]
fn a_name_shared_with_a_symbol_dwarf_does_not_cover_is_not_split() {
    // A static `step` with DWARF and an assembly `step` without it: which one a row means is not known.
    let mut with_twin = symbols();
    with_twin.push(function("step", 0x401, 0x10));
    let attribution = attribute(&records(), &with_twin);
    let diff = compare_changes(
        &attribution,
        &attribution,
        &[row("step", Some("step"), Some("step"))],
    );
    assert!(diff.functions.is_empty(), "{diff:?}");
}

#[test]
fn many_symbols_and_sites_are_matched_by_address_not_by_scanning() {
    // 2,000 functions of 0x40 bytes, each holding one site: every split must be exact.
    let subprograms: Vec<(u64, u64)> = (0..2000u64).map(|i| (i * 0x40, i * 0x40 + 0x40)).collect();
    let sites: Vec<InlineSite> = (0..2000u64)
        .map(|i| site(&format!("o{i}"), &[(i * 0x40 + 0x10, i * 0x40 + 0x18)]))
        .collect();
    let evidence = InlineEvidence::Available(InlineRecords {
        subprograms,
        sites,
        sites_without_code: 0,
        unresolved_origins: 0,
    });
    let symbols: Vec<Symbol> = (0..2000u64)
        .map(|i| function(&format!("f{i}"), i * 0x40, 0x40))
        .collect();
    let InlineAttribution::Available {
        functions,
        unattributed_functions,
        ..
    } = attribute(&evidence, &symbols)
    else {
        panic!("available");
    };
    assert_eq!(unattributed_functions, 0);
    assert!(
        functions
            .iter()
            .all(|f| f.inlined == 8 && f.origins.len() == 1)
    );
}
