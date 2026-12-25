//! The DWARF inline reader (ADR-0046 D11-1) on the committed `-g` builds in `fixtures/elf/dwarf`, and on the
//! same sources built without `-g` in `fixtures/elf/lto`; and the source-file reader (ADR-0049) on
//! `fixtures/elf/sources`.

use std::path::{Path, PathBuf};

use firmwaresight_artifact::dwarf;
use firmwaresight_core::domain::inlining::InlineEvidence;
use firmwaresight_core::domain::sources::SourceEvidence;

fn fixture(relative: &str) -> Vec<u8> {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/elf")
        .join(relative);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[cfg(feature = "dwarf")]
#[test]
fn every_inline_site_of_a_partial_lto_build_names_its_origin() {
    // Partial LTO puts the origins in early-debug units and the code in ltrans partitions: every reference
    // must still resolve across units.
    let InlineEvidence::Available(records) =
        dwarf::inline_evidence(&fixture("dwarf/partial/firmware.elf"))
    else {
        panic!("the fixture is built with -g");
    };
    assert_eq!(records.unresolved_origins, 0);
    assert!(!records.subprograms.is_empty());
    assert!(
        records
            .sites
            .iter()
            .any(|site| site.origin == "control_idle"),
        "{:?}",
        records.sites
    );
    for site in &records.sites {
        assert!(!site.ranges.is_empty());
        // Every site lies inside a concrete function.
        for (start, end) in &site.ranges {
            assert!(
                records
                    .subprograms
                    .iter()
                    .any(|(lo, hi)| lo <= start && end <= hi),
                "{} at {start:#x}..{end:#x}",
                site.origin
            );
        }
    }
}

#[cfg(feature = "dwarf")]
#[test]
fn the_same_bytes_read_twice_give_the_same_records() {
    let bytes = fixture("dwarf/nolto/firmware.elf");
    assert_eq!(
        dwarf::inline_evidence(&bytes),
        dwarf::inline_evidence(&bytes)
    );
}

#[cfg(feature = "dwarf")]
#[test]
fn an_image_without_debug_info_is_unavailable_with_its_reason() {
    assert_eq!(
        dwarf::inline_evidence(&fixture("lto/full/firmware.elf")),
        InlineEvidence::unavailable(dwarf::NO_DEBUG_INFO)
    );
}

#[cfg(feature = "dwarf")]
#[test]
fn bytes_that_are_not_an_elf_are_unavailable_and_never_fail() {
    let evidence = dwarf::inline_evidence(b"not an ELF image");
    assert!(matches!(evidence, InlineEvidence::Unavailable { .. }));
}

#[cfg(not(feature = "dwarf"))]
#[test]
fn a_build_without_the_feature_says_so() {
    let evidence = dwarf::inline_evidence(&fixture("dwarf/partial/firmware.elf"));
    assert!(
        matches!(&evidence, InlineEvidence::Unavailable { reason } if reason.contains("without DWARF support")),
        "{evidence:?}"
    );
}

#[cfg(feature = "dwarf")]
#[test]
fn every_piece_of_an_lto_build_names_the_unit_it_was_written_in() {
    let bytes = fixture("sources/one/firmware.elf");
    let SourceEvidence::Available(records) = dwarf::source_evidence(&bytes) else {
        panic!("the fixture is built with -g");
    };
    assert_eq!(
        dwarf::source_evidence(&bytes),
        SourceEvidence::Available(records.clone())
    );
    // The partitions' own units name no file, and every definition is found through its links.
    let names: Vec<&str> = records
        .units
        .iter()
        .map(|unit| unit.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "/work/one/source/app/main.c",
            "../../source/control/loop.c",
            "/work/one/source/control/filter.c",
            "/work/one/source/telemetry/frames.c",
        ]
    );
    assert!(records.pieces.iter().all(|piece| piece.unit.is_some()));
    let of = |file: &str, level: u32| -> Vec<u64> {
        records
            .pieces
            .iter()
            .filter(|piece| {
                piece.level == level && piece.unit.is_some_and(|unit| names[unit].ends_with(file))
            })
            .map(|piece| piece.end - piece.begin)
            .collect()
    };
    assert!(
        !of("filter.c", 1).is_empty(),
        "filter_apply is inlined into control_step"
    );
    assert_eq!(of("filter.c", 0), [20], "and leaves only its table");
    assert!(!of("frames.c", 1).is_empty(), "ring_mix, from ring.h");
    assert!(of("frames.c", 0).contains(&48), "the static buffer");
}

#[cfg(feature = "dwarf")]
#[test]
fn source_evidence_without_dwarf_or_without_an_elf_is_a_reason() {
    assert_eq!(
        dwarf::source_evidence(&fixture("lto/full/firmware.elf")),
        SourceEvidence::unavailable(dwarf::NO_DEBUG_INFO_SOURCES)
    );
    assert!(matches!(
        dwarf::source_evidence(b"not an ELF image"),
        SourceEvidence::Unavailable { .. }
    ));
}

#[cfg(feature = "dwarf")]
#[test]
fn code_the_linker_discarded_claims_nothing_where_memory_starts_at_0() {
    // `hal_unused` was discarded and its DWARF left at address 0. Its inline sites do not start at 0: DWARF 5
    // states them relative to it, which puts them inside the live code.
    let SourceEvidence::Available(records) =
        dwarf::source_evidence(&fixture("sources/zero/firmware.elf"))
    else {
        panic!("the fixture is built with -g");
    };
    let of = |file: &str| -> Vec<(u32, u64)> {
        records
            .pieces
            .iter()
            .filter(|piece| {
                piece
                    .unit
                    .is_some_and(|unit| records.units[unit].name.ends_with(file))
            })
            .map(|piece| (piece.level, piece.end - piece.begin))
            .collect()
    };
    let hal = of("hal.c");
    assert_eq!(hal.len(), 2, "hal_ready and hal_port are left: {hal:?}");
    assert!(hal.iter().all(|(level, _)| *level == 0), "{hal:?}");
    assert!(!of("filter.c").is_empty());
}

#[cfg(feature = "dwarf")]
#[test]
fn a_discarded_function_inlines_nothing_into_live_code_where_memory_starts_at_0() {
    // `hal_unused` holds the only calls of `hal_mask`. The linker discarded it and left its DWARF at address 0,
    // so its inline sites lie inside `telemetry_name` and `telemetry_push`.
    let InlineEvidence::Available(records) =
        dwarf::inline_evidence(&fixture("sources/zero/firmware.elf"))
    else {
        panic!("the fixture is built with -g");
    };
    let mut origins: Vec<&str> = records
        .sites
        .iter()
        .map(|site| site.origin.as_str())
        .collect();
    origins.sort_unstable();
    origins.dedup();
    assert_eq!(origins, ["filter_apply", "ring_mix"]);
    assert!(
        records.subprograms.iter().all(|(begin, _)| *begin != 0),
        "{:?}",
        records.subprograms
    );
}
