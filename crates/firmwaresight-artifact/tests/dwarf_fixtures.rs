//! The DWARF inline reader (ADR-0046 D11-1) on the committed `-g` builds in `fixtures/elf/dwarf`, and on the
//! same sources built without `-g` in `fixtures/elf/lto`.

use std::path::{Path, PathBuf};

use firmwaresight_artifact::dwarf;
use firmwaresight_core::domain::inlining::InlineEvidence;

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
