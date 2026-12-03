//! The DWARF layout reader (ADR-0046 D11-2) on the committed `-g` builds in `fixtures/elf/layout`, and on
//! builds without `-g` in `fixtures/elf/lto`.

use std::path::{Path, PathBuf};

use firmwaresight_artifact::dwarf;
use firmwaresight_core::domain::layout::LayoutEvidence;
#[cfg(feature = "dwarf")]
use firmwaresight_core::domain::layout::{Layouts, MemberRecord, layouts};

fn fixture(relative: &str) -> Vec<u8> {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/elf")
        .join(relative);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[cfg(feature = "dwarf")]
fn read(relative: &str) -> Layouts {
    layouts(&dwarf::layout_evidence(&fixture(relative)))
}

#[cfg(feature = "dwarf")]
fn placed(layouts: &Layouts, name: &str) -> Vec<(String, Option<u64>, Option<u64>)> {
    let found = layouts.find(name);
    assert_eq!(found.len(), 1, "{name}: {found:?}");
    found[0]
        .members
        .iter()
        .map(|m: &MemberRecord| {
            (
                m.name.clone().unwrap_or_default(),
                m.offset_bits,
                m.size_bits,
            )
        })
        .collect()
}

#[cfg(feature = "dwarf")]
#[test]
fn members_padding_and_bitfields_are_read_as_the_compiler_laid_them_out() {
    let v1 = read("layout/v1/firmware.elf");
    let s = |name: &str, offset, size| (name.to_owned(), Some(offset), Some(size));
    assert_eq!(
        placed(&v1, "sensor_frame"),
        [s("id", 0, 8), s("timestamp", 32, 32), s("value", 64, 16)]
    );
    assert_eq!(
        placed(&v1, "ctrl_reg_t"),
        [s("enable", 0, 1), s("mode", 1, 3), s("reserved", 4, 20)]
    );
    // An anonymous struct named through `typedef volatile struct { … }`: the qualifier is followed.
    assert_eq!(
        placed(&v1, "uart_regs_t"),
        [s("sr", 0, 32), s("dr", 32, 32)]
    );
    // Arrays size through the element type: float[16] and uint8_t[5].
    assert_eq!(placed(&v1, "calib"), [s("k", 0, 512), s("trim", 512, 8)]);
    let pad = |name: &str| v1.find(name)[0].padding_bits;
    assert_eq!(pad("sensor_frame"), Some(40));
    assert_eq!(pad("ctrl_reg_t"), Some(8));
    assert_eq!(pad("union word"), Some(24));
    assert_eq!(pad("struct shared_cfg"), Some(8));
    let Layouts::Available {
        types, ambiguous, ..
    } = &v1
    else {
        panic!("built with -g");
    };
    // Both units describe shared_cfg the same way; each defines its own struct state.
    let shared = types
        .iter()
        .find(|t| t.name == "struct shared_cfg")
        .expect("shared_cfg");
    assert_eq!(shared.units, 2);
    assert_eq!(ambiguous.len(), 1);
    assert_eq!(ambiguous[0].name, "struct state");
    for layout in types {
        assert!(
            layout.padding_bits.is_some(),
            "{} is fully known",
            layout.name
        );
    }
}

#[cfg(feature = "dwarf")]
#[test]
fn dwarf_4_bitfields_are_placed_where_dwarf_5_places_them() {
    // DWARF 4 counts a bitfield from its storage unit's most significant bit; DWARF 5 gives the bit offset
    // from the start of the struct. On a little-endian target both must give the same layout.
    assert_eq!(
        read("layout/v1-dwarf4/firmware.elf"),
        read("layout/v1/firmware.elf")
    );
}

#[cfg(feature = "dwarf")]
#[test]
fn the_same_bytes_read_twice_give_the_same_records() {
    let bytes = fixture("layout/v2/firmware.elf");
    assert_eq!(
        dwarf::layout_evidence(&bytes),
        dwarf::layout_evidence(&bytes)
    );
}

#[cfg(feature = "dwarf")]
#[test]
fn an_image_without_dwarf_has_no_layout_and_says_why() {
    assert_eq!(
        dwarf::layout_evidence(&fixture("lto/full/firmware.elf")),
        LayoutEvidence::unavailable(dwarf::NO_DEBUG_INFO_LAYOUT)
    );
    let LayoutEvidence::Unavailable { reason } = dwarf::layout_evidence(b"not an ELF image") else {
        panic!("not an ELF");
    };
    assert!(reason.contains("could not be read"), "{reason}");
}

#[cfg(feature = "dwarf")]
#[test]
fn one_load_gives_both_facts_and_the_inline_facts_are_unchanged() {
    let bytes = fixture("dwarf/partial/firmware.elf");
    let both = dwarf::evidence(&bytes);
    assert_eq!(both.inlining, dwarf::inline_evidence(&bytes));
    assert!(matches!(both.layout, LayoutEvidence::Available(_)));
}

#[cfg(not(feature = "dwarf"))]
#[test]
fn without_the_feature_layout_is_unavailable_and_says_so() {
    assert_eq!(
        dwarf::layout_evidence(&fixture("layout/v1/firmware.elf")),
        LayoutEvidence::unavailable(dwarf::NOT_BUILT_IN)
    );
}
