//! Object and library attribution (ADR-0033): which object file or library member the image's bytes
//! came from, as the linker MAP states it.
//!
//! A row is never charged by guesswork. It is charged exactly like the output section it sits under in
//! [`MemoryFootprint`] (ADR-0021), so the per-object figures and the two budgets cannot disagree about
//! what counts: a row in `.data` costs Flash and RAM, a row in `.bss` costs RAM only, a row in a section
//! the footprint does not charge (debug, comment) costs neither, and a row whose section charge is
//! Unknown is Unknown, never zero (ADR-0033 D3).

use std::collections::BTreeMap;

use super::memory::MemoryFootprint;

/// The one key every GNU ld LTO partition object is folded under (ADR-0043 D4). Partition files are named
/// by the compiler driver at random (`ccXXXXXX.ltrans0.ltrans.o`) and change on every link, so no partition
/// name may reach a key, a comparison or a chart. An early-debug object ([`is_lto_early_debug`]) that holds
/// bytes goes under it too.
pub const LTO_PARTITIONS_KEY: &str = "LTO partitions";

fn file_name(object: &str) -> &str {
    object.rsplit(['/', '\\']).next().unwrap_or(object)
}

/// Whether an object file name is a GNU ld LTO partition: `<prefix>.ltransN.ltrans.o` (GCC 5 and later) or
/// `<prefix>.ltransN.o`, with `N` decimal. A directory part is ignored.
#[must_use]
pub fn is_lto_partition(object: &str) -> bool {
    let name = file_name(object);
    let Some(stem) = name
        .strip_suffix(".ltrans.o")
        .or_else(|| name.strip_suffix(".o"))
    else {
        return false;
    };
    let Some((prefix, digits)) = stem.rsplit_once("ltrans") else {
        return false;
    };
    !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (prefix.is_empty() || prefix.ends_with('.'))
}

/// Whether an object file name is one of the early-debug objects GCC adds to a `-flto -g` link, one per LTO
/// input. They hold `.comment` and `.debug_*` content, and nothing the device loads. The name is a temporary
/// file's, `ccXXXXXX.debug.temp.o` with six letters or digits; with `-save-temps` it is the LTO input's name
/// instead: `control.o.debug.temp.o`, or `libapp.a@0xa2.debug.temp.o` for an archive member at that offset.
/// A directory part is ignored.
#[must_use]
pub fn is_lto_early_debug(object: &str) -> bool {
    let Some(stem) = file_name(object).strip_suffix(".debug.temp.o") else {
        return false;
    };
    let temporary = stem
        .strip_prefix("cc")
        .is_some_and(|id| id.len() == 6 && id.bytes().all(|b| b.is_ascii_alphanumeric()));
    let input_object = [".o", ".obj"]
        .iter()
        .any(|suffix| stem.strip_suffix(suffix).is_some_and(|s| !s.is_empty()));
    let archive_member = stem.rsplit_once("@0x").is_some_and(|(archive, offset)| {
        !archive.is_empty() && !offset.is_empty() && offset.bytes().all(|b| b.is_ascii_hexdigit())
    });
    temporary || input_object || archive_member
}

/// The key a MAP row is grouped under: its object key, or [`LTO_PARTITIONS_KEY`] for a row of a partition or
/// of an early-debug object. A library member is never either.
#[must_use]
pub fn grouping_key(row: &ObjectContribution) -> &str {
    key_of(&row.object, row.archive.as_deref(), &row.member)
}

fn key_of<'a>(object: &'a str, archive: Option<&str>, member: &str) -> &'a str {
    if archive.is_none() && (is_lto_partition(member) || is_lto_early_debug(member)) {
        LTO_PARTITIONS_KEY
    } else {
        object
    }
}

/// The object row that `cost` is added to, for one MAP row or for all rows of one object: its grouping key.
/// `None` for an early-debug object that costs nothing, which is neither an application object nor code in a
/// partition (ADR-0043 D4). One with bytes, or with an Unknown charge, which may be bytes, has a key.
#[must_use]
pub fn object_row_key<'a>(
    object: &'a str,
    archive: Option<&str>,
    member: &str,
    cost: Charge,
) -> Option<&'a str> {
    let free = cost.nonvolatile == Some(0) && cost.runtime_ram == Some(0);
    if free && archive.is_none() && is_lto_early_debug(member) {
        return None;
    }
    Some(key_of(object, archive, member))
}

/// One input-section row attributed to an object (ADR-0033 D1, D2). `object` is the normalized key,
/// never a host path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectContribution {
    pub object: String,
    pub archive: Option<String>,
    pub member: String,
    pub input_section: String,
    pub output_section: Option<String>,
    pub address: u64,
    pub size: u64,
    /// The MAP line the row was read from (evidence locator).
    pub map_line: u64,
}

/// What one row costs each budget. `None` is Unknown, and is kept apart from `Some(0)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charge {
    pub nonvolatile: Option<u64>,
    pub runtime_ram: Option<u64>,
}

/// One object's (or one library's) total, in the order the summary ranks them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectUsage {
    /// The object key, or the archive file name for a library row.
    pub key: String,
    /// The library an object came from; `None` for an application object and for library rows.
    pub archive: Option<String>,
    pub nonvolatile: Option<u64>,
    pub runtime_ram: Option<u64>,
    /// How many MAP rows the total is built from.
    pub rows: usize,
}

/// The per-object and per-library view of one build, with what the rows do not cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributionSummary {
    pub objects: Vec<ObjectUsage>,
    /// Archives only; application objects are not grouped under a made-up library.
    pub libraries: Vec<ObjectUsage>,
    /// Footprint bytes no object row accounts for (padding, linker stubs, sections with no rows).
    /// `None` when either side of the subtraction is not exact.
    pub unattributed_nonvolatile: Option<u64>,
    pub unattributed_runtime_ram: Option<u64>,
    /// How many distinct LTO partition objects were folded into the [`LTO_PARTITIONS_KEY`] row (ADR-0043
    /// D4); 0 when the build has none. Early-debug objects are not partitions and are not counted.
    pub lto_partitions: usize,
}

fn side(section_charge: Option<Option<u64>>, size: u64) -> Option<u64> {
    match section_charge {
        // The section is not charged at all (non-allocatable, debug): the row costs nothing.
        None => Some(0),
        Some(None) => None,
        Some(Some(0)) => Some(0),
        Some(Some(_)) => Some(size),
    }
}

/// What `row` costs, read from the charge of its output section in `footprint`.
#[must_use]
pub fn charge(row: &ObjectContribution, footprint: &MemoryFootprint) -> Charge {
    let Some(output) = row.output_section.as_deref() else {
        return Charge {
            nonvolatile: None,
            runtime_ram: None,
        };
    };
    // One name is one section for GNU ld. armlink can give two sections one name (the RW data and ZI parts
    // of a region, ADR-0036): the row's address then chooses, and a row no candidate holds is Unknown.
    let named: Vec<_> = footprint
        .contributions
        .iter()
        .filter(|c| c.section_name.value().map(String::as_str) == Some(output))
        .collect();
    let section = if named.len() > 1 {
        let holding = named.iter().copied().find(|c| {
            c.runtime_span
                .is_some_and(|(start, size)| row.address >= start && row.address - start < size)
        });
        let Some(holding) = holding else {
            return Charge {
                nonvolatile: None,
                runtime_ram: None,
            };
        };
        Some(holding)
    } else {
        named.first().copied()
    };
    let nonvolatile = section.map(|c| c.nonvolatile_bytes.value().copied());
    let runtime_ram = section.map(|c| c.runtime_ram_bytes.value().copied());
    // A section charged to both budgets with two different sizes stores something other than its rows in
    // Flash: armlink's compressed RW data (ADR-0036 A1). Each row's stored share is unknowable, so its Flash
    // charge is Unknown; its RAM charge is still its size.
    let stored_differently = matches!(
        (nonvolatile, runtime_ram),
        (Some(Some(stored)), Some(Some(runtime))) if stored > 0 && runtime > 0 && stored != runtime
    );
    Charge {
        nonvolatile: if stored_differently {
            None
        } else {
            side(nonvolatile, row.size)
        },
        runtime_ram: side(runtime_ram, row.size),
    }
}

fn add(total: Option<u64>, value: Option<u64>) -> Option<u64> {
    total.zip(value).map(|(a, b)| a.saturating_add(b))
}

fn rank(usages: &mut [ObjectUsage]) {
    // Largest Flash first, Unknown after every known figure, then by key so the order is total.
    usages.sort_by(|a, b| {
        let key = |u: &ObjectUsage| {
            (
                u.nonvolatile.is_none(),
                std::cmp::Reverse(u.nonvolatile.unwrap_or(0)),
            )
        };
        key(a).cmp(&key(b)).then_with(|| a.key.cmp(&b.key))
    });
}

/// Each row with what it costs, in MAP order. Without a footprint every charge is Unknown: the rows
/// are still evidence of where bytes came from, but not of what they cost.
#[must_use]
pub fn charged(
    rows: &[ObjectContribution],
    footprint: Option<&MemoryFootprint>,
) -> Vec<(ObjectContribution, Charge)> {
    rows.iter()
        .map(|row| {
            let cost = footprint.map_or(
                Charge {
                    nonvolatile: None,
                    runtime_ram: None,
                },
                |footprint| charge(row, footprint),
            );
            (row.clone(), cost)
        })
        .collect()
}

fn exact_total(total: &super::memory::ByteTotal) -> Option<u64> {
    if total.is_exact() {
        total.bytes()
    } else {
        None
    }
}

/// Aggregate rows per object and per library, and state the remainder the rows leave uncovered.
#[must_use]
pub fn summarize(rows: &[ObjectContribution], footprint: &MemoryFootprint) -> AttributionSummary {
    aggregate(
        &charged(rows, Some(footprint)),
        exact_total(&footprint.nonvolatile),
        exact_total(&footprint.runtime_ram),
    )
}

/// Add one row's charge to its key's total. `index` maps each key to its place in `usages`: a list
/// scanned per row made a link with many objects quadratic.
fn accumulate<'a>(
    usages: &mut Vec<ObjectUsage>,
    index: &mut BTreeMap<&'a str, usize>,
    key: &'a str,
    archive: Option<&String>,
    cost: Charge,
) {
    let at = *index.entry(key).or_insert_with(|| {
        usages.push(ObjectUsage {
            key: key.to_owned(),
            archive: archive.cloned(),
            nonvolatile: Some(0),
            runtime_ram: Some(0),
            rows: 0,
        });
        usages.len() - 1
    });
    let entry = &mut usages[at];
    entry.nonvolatile = add(entry.nonvolatile, cost.nonvolatile);
    entry.runtime_ram = add(entry.runtime_ram, cost.runtime_ram);
    entry.rows += 1;
}

/// [`summarize`] for rows whose charges were already decided, as storage keeps them. The totals are
/// the footprint budgets, passed only when they are exact; otherwise no remainder is claimed.
#[must_use]
pub fn aggregate(
    rows: &[(ObjectContribution, Charge)],
    exact_nonvolatile: Option<u64>,
    exact_runtime_ram: Option<u64>,
) -> AttributionSummary {
    let mut objects: Vec<ObjectUsage> = Vec::new();
    let mut libraries: Vec<ObjectUsage> = Vec::new();
    let (mut object_index, mut library_index) = (BTreeMap::new(), BTreeMap::new());
    let mut attributed = Charge {
        nonvolatile: Some(0),
        runtime_ram: Some(0),
    };

    let mut partitions: Vec<&str> = Vec::new();
    for (row, cost) in rows {
        let Some(key) = object_row_key(&row.object, row.archive.as_deref(), &row.member, *cost)
        else {
            continue;
        };
        attributed.nonvolatile = add(attributed.nonvolatile, cost.nonvolatile);
        attributed.runtime_ram = add(attributed.runtime_ram, cost.runtime_ram);
        if key == LTO_PARTITIONS_KEY
            && is_lto_partition(&row.member)
            && !partitions.contains(&row.object.as_str())
        {
            partitions.push(&row.object);
        }
        accumulate(
            &mut objects,
            &mut object_index,
            key,
            row.archive.as_ref(),
            *cost,
        );
        if let Some(archive) = &row.archive {
            accumulate(&mut libraries, &mut library_index, archive, None, *cost);
        }
    }
    rank(&mut objects);
    rank(&mut libraries);

    let remainder = |total: Option<u64>, covered: Option<u64>| match (total, covered) {
        (Some(total), Some(covered)) if covered <= total => Some(total - covered),
        _ => None,
    };
    AttributionSummary {
        objects,
        libraries,
        unattributed_nonvolatile: remainder(exact_nonvolatile, attributed.nonvolatile),
        unattributed_runtime_ram: remainder(exact_runtime_ram, attributed.runtime_ram),
        lto_partitions: partitions.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::identity::Fact;
    use crate::domain::memory::{
        ByteTotal, LayoutSource, MemoryContribution, MemoryEvidenceBasis, MemoryFootprint,
    };

    fn section(name: &str, nonvolatile: Fact<u64>, ram: Fact<u64>) -> MemoryContribution {
        MemoryContribution {
            section_index: 1,
            section_locator: format!("section:1({name})"),
            section_name: Fact::known(name.to_owned()),
            nonvolatile_bytes: nonvolatile,
            runtime_ram_bytes: ram,
            basis: MemoryEvidenceBasis::MapRegionAndElfLoad,
            rule: "test",
            runtime_span: None,
        }
    }

    #[test]
    fn rows_of_a_compressed_section_have_unknown_flash_and_known_ram() {
        // armlink compressed 2572 bytes of RW data into 428 stored bytes: no row's stored share is known.
        let footprint = footprint(
            vec![section("RW_RAM", Fact::known(428), Fact::known(2572))],
            428,
            2572,
        );
        let row = ObjectContribution {
            object: "arm_fir_data.o".to_owned(),
            archive: None,
            member: "arm_fir_data.o".to_owned(),
            input_section: ".data".to_owned(),
            output_section: Some("RW_RAM".to_owned()),
            address: 0x2000_0000,
            size: 2560,
            map_line: 1,
        };
        let cost = charge(&row, &footprint);
        assert_eq!((cost.nonvolatile, cost.runtime_ram), (None, Some(2560)));
        // An ordinary data section stores what it runs: both charges stay the row's size.
        let plain = footprint_plain();
        let cost = charge(
            &ObjectContribution {
                output_section: Some(".data".to_owned()),
                ..row
            },
            &plain,
        );
        assert_eq!(
            (cost.nonvolatile, cost.runtime_ram),
            (Some(2560), Some(2560))
        );
    }

    fn footprint_plain() -> MemoryFootprint {
        footprint(
            vec![section(".data", Fact::known(4096), Fact::known(4096))],
            4096,
            4096,
        )
    }

    #[test]
    fn two_output_sections_of_one_name_are_told_apart_by_the_row_address() {
        // armlink: RW_IRAM1 is both the 4-byte RW data (Flash and RAM) and the 40-byte ZI part (RAM only).
        let mut data = section("RW_IRAM1", Fact::known(4), Fact::known(4));
        data.runtime_span = Some((0x2000_0000, 4));
        let mut zi = section("RW_IRAM1", Fact::known(0), Fact::known(40));
        zi.runtime_span = Some((0x2000_0004, 40));
        let footprint = footprint(vec![data, zi], 4, 44);
        let mut row = ObjectContribution {
            object: "libdrv.lib(spi.o)".to_owned(),
            archive: Some("libdrv.lib".to_owned()),
            member: "spi.o".to_owned(),
            input_section: ".bss.spi_buffer".to_owned(),
            output_section: Some("RW_IRAM1".to_owned()),
            address: 0x2000_0004,
            size: 32,
            map_line: 1,
        };
        let zi_charge = charge(&row, &footprint);
        assert_eq!(
            (zi_charge.nonvolatile, zi_charge.runtime_ram),
            (Some(0), Some(32)),
            "ZI costs RAM only"
        );
        row.address = 0x2000_0000;
        row.size = 4;
        let data_charge = charge(&row, &footprint);
        assert_eq!(
            (data_charge.nonvolatile, data_charge.runtime_ram),
            (Some(4), Some(4)),
            "RW data costs both"
        );
        row.address = 0x3000_0000;
        let nowhere = charge(&row, &footprint);
        assert_eq!(
            (nowhere.nonvolatile, nowhere.runtime_ram),
            (None, None),
            "no candidate holds it: Unknown, not a guess"
        );
    }

    fn footprint(sections: Vec<MemoryContribution>, nonvolatile: u64, ram: u64) -> MemoryFootprint {
        MemoryFootprint {
            nonvolatile: ByteTotal::Exact { bytes: nonvolatile },
            runtime_ram: ByteTotal::Exact { bytes: ram },
            contributions: sections,
            excluded_metadata_bytes: 0,
            weakest_basis: Some(MemoryEvidenceBasis::MapRegionAndElfLoad),
            layout_source: LayoutSource::MapMemoryConfiguration,
            region_usage: Vec::new(),
        }
    }

    fn row(object: &str, archive: Option<&str>, output: &str, size: u64) -> ObjectContribution {
        ObjectContribution {
            object: object.to_owned(),
            archive: archive.map(str::to_owned),
            member: object.to_owned(),
            input_section: format!("{output}.x"),
            output_section: Some(output.to_owned()),
            address: 0,
            size,
            map_line: 1,
        }
    }

    fn sample() -> MemoryFootprint {
        footprint(
            vec![
                section(".text", Fact::known(0x100), Fact::known(0)),
                section(".data", Fact::known(0x10), Fact::known(0x10)),
                section(".bss", Fact::known(0), Fact::known(0x40)),
            ],
            0x110,
            0x50,
        )
    }

    #[test]
    fn rows_are_charged_like_their_output_section() {
        let fp = sample();
        assert_eq!(
            charge(&row("a.o", None, ".text", 8), &fp),
            Charge {
                nonvolatile: Some(8),
                runtime_ram: Some(0)
            }
        );
        assert_eq!(
            charge(&row("a.o", None, ".data", 4), &fp),
            Charge {
                nonvolatile: Some(4),
                runtime_ram: Some(4)
            }
        );
        assert_eq!(
            charge(&row("a.o", None, ".bss", 4), &fp),
            Charge {
                nonvolatile: Some(0),
                runtime_ram: Some(4)
            }
        );
        assert_eq!(
            charge(&row("a.o", None, ".debug_info", 99), &fp),
            Charge {
                nonvolatile: Some(0),
                runtime_ram: Some(0)
            }
        );
    }

    #[test]
    fn an_unknown_section_charge_stays_unknown() {
        let fp = footprint(
            vec![section(
                ".text",
                Fact::unknown("no load evidence"),
                Fact::known(0),
            )],
            0,
            0,
        );
        let cost = charge(&row("a.o", None, ".text", 8), &fp);
        assert_eq!(
            cost,
            Charge {
                nonvolatile: None,
                runtime_ram: Some(0)
            }
        );
        let mut no_section = row("a.o", None, ".text", 8);
        no_section.output_section = None;
        assert_eq!(
            charge(&no_section, &fp),
            Charge {
                nonvolatile: None,
                runtime_ram: None
            }
        );
    }

    #[test]
    fn objects_and_libraries_aggregate_rank_and_leave_an_explicit_remainder() {
        let rows = vec![
            row("main.o", None, ".text", 0x20),
            row("libdrv.a(uart.o)", Some("libdrv.a"), ".text", 0x30),
            row("libdrv.a(spi.o)", Some("libdrv.a"), ".text", 0x40),
            row("main.o", None, ".data", 0x10),
            row("libdrv.a(spi.o)", Some("libdrv.a"), ".bss", 0x20),
        ];
        let summary = summarize(&rows, &sample());
        let keys: Vec<&str> = summary.objects.iter().map(|u| u.key.as_str()).collect();
        assert_eq!(keys, ["libdrv.a(spi.o)", "libdrv.a(uart.o)", "main.o"]);
        assert_eq!(summary.objects[2].nonvolatile, Some(0x30));
        assert_eq!(summary.objects[2].runtime_ram, Some(0x10));
        assert_eq!(summary.objects[2].rows, 2);
        assert_eq!(summary.libraries.len(), 1);
        assert_eq!(summary.libraries[0].key, "libdrv.a");
        assert_eq!(summary.libraries[0].nonvolatile, Some(0x70));
        assert_eq!(summary.unattributed_nonvolatile, Some(0x110 - 0xa0));
        assert_eq!(summary.unattributed_runtime_ram, Some(0x50 - 0x30));
    }

    #[test]
    fn lto_partition_names_are_recognized_and_nothing_else() {
        for name in [
            "cc5PRUX5.ltrans0.ltrans.o",
            "tmp\\cccIVI6e.ltrans12.ltrans.o",
            "C:/Temp/ccA.ltrans3.ltrans.o",
            "firmware.ltrans0.o",
            "ltrans0.ltrans.o",
        ] {
            assert!(is_lto_partition(name), "{name}");
        }
        for name in [
            "main.o",
            "ltrans.o",
            "myltrans3.o",
            "x.ltrans.ltrans.o",
            "x.ltransA.o",
            "x.ltrans0.c",
        ] {
            assert!(!is_lto_partition(name), "{name}");
        }
    }

    #[test]
    fn lto_partitions_fold_into_one_row_and_ordinary_objects_stay() {
        let mut rows = vec![
            row("tmp/ccAB.ltrans0.ltrans.o", None, ".text", 0x40),
            row("tmp/ccAB.ltrans1.ltrans.o", None, ".text", 0x20),
            row("tmp/ccAB.ltrans1.ltrans.o", None, ".data", 0x08),
            row("anchor.o", None, ".text", 0x10),
            row("libgcc.a(_arm_muldf3.o)", Some("libgcc.a"), ".text", 0x30),
        ];
        rows[4].member = "_arm_muldf3.o".to_owned();
        let summary = summarize(&rows, &sample());
        let keys: Vec<&str> = summary.objects.iter().map(|u| u.key.as_str()).collect();
        assert_eq!(
            keys,
            [LTO_PARTITIONS_KEY, "libgcc.a(_arm_muldf3.o)", "anchor.o"]
        );
        assert_eq!(summary.objects[0].nonvolatile, Some(0x68));
        assert_eq!(summary.objects[0].rows, 3);
        assert_eq!(summary.lto_partitions, 2);
        assert_eq!(summary.libraries[0].key, "libgcc.a");
        let plain = summarize(&rows[3..], &sample());
        assert_eq!(plain.lto_partitions, 0);
    }

    #[test]
    fn early_debug_names_are_recognized_and_nothing_else() {
        for name in [
            "cctZjkaR.debug.temp.o",
            "tmp\\ccfElW4t.debug.temp.o",
            "C:/Temp/cc0h9Bvz.debug.temp.o",
            // -save-temps names it after the input: an object, or an archive and the member's offset.
            "control.o.debug.temp.o",
            "app/control.c.obj.debug.temp.o",
            "libapp.a@0xa2.debug.temp.o",
        ] {
            assert!(is_lto_early_debug(name), "{name}");
            assert!(!is_lto_partition(name), "{name}");
        }
        for name in [
            "debug.temp.o",
            ".debug.temp.o",
            "cc.debug.temp.o",
            "cctZjka.debug.temp.o",
            "cctZjkaRx.debug.temp.o",
            "cctZj-aR.debug.temp.o",
            "xxtZjkaR.debug.temp.o",
            "sensor.debug.temp.o",
            ".o.debug.temp.o",
            "libapp.a@0x.debug.temp.o",
            "libapp.a@0xzz.debug.temp.o",
            "@0xa2.debug.temp.o",
            "cctZjkaR.debug.temp.obj",
            "cctZjkaR.debug.o",
            "cctZjkaR.o",
            "cctZjkaR.ltrans0.ltrans.o",
        ] {
            assert!(!is_lto_early_debug(name), "{name}");
        }
    }

    #[test]
    fn early_debug_objects_are_no_row_and_no_partition() {
        let rows = vec![
            row("tmp/ccAB.ltrans0.ltrans.o", None, ".text", 0x40),
            row("anchor.o", None, ".text", 0x10),
            row("tmp/cctZjkaR.debug.temp.o", None, ".debug_info", 0x99),
            row("tmp/cctZjkaR.debug.temp.o", None, ".comment", 0x47),
            row("tmp/ccO4rkCM.debug.temp.o", None, ".comment", 0x47),
        ];
        let summary = summarize(&rows, &sample());
        assert_eq!(summary, summarize(&rows[..2], &sample()));
        assert_eq!(summary.objects.len(), 2);
        assert_eq!(summary.lto_partitions, 1);
    }

    #[test]
    fn an_early_debug_object_with_bytes_is_folded_and_never_hidden() {
        let mut rows = vec![
            row("tmp/ccAB.ltrans0.ltrans.o", None, ".text", 0x40),
            row("tmp/cctZjkaR.debug.temp.o", None, ".text", 0x08),
            row("tmp/cctZjkaR.debug.temp.o", None, ".bss", 0x04),
            row("tmp/cctZjkaR.debug.temp.o", None, ".comment", 0x47),
        ];
        let summary = summarize(&rows, &sample());
        assert_eq!(summary.objects.len(), 1);
        let folded = &summary.objects[0];
        assert_eq!(folded.key, LTO_PARTITIONS_KEY);
        assert_eq!(
            (folded.nonvolatile, folded.runtime_ram, folded.rows),
            (Some(0x48), Some(0x04), 3)
        );
        assert_eq!(summary.lto_partitions, 1, "it is not an ltrans partition");
        assert_eq!(summary.unattributed_nonvolatile, Some(0x110 - 0x48));

        // A charge nobody can state may be bytes: the row is kept, and the total is Unknown.
        rows[3].output_section = None;
        let unknown = summarize(&rows, &sample());
        assert_eq!(unknown.objects.len(), 1);
        assert_eq!(unknown.objects[0].nonvolatile, None);
    }

    #[test]
    fn a_library_member_named_like_an_early_debug_object_stays_itself() {
        let mut member = row(
            "libx.a(cctZjkaR.debug.temp.o)",
            Some("libx.a"),
            ".comment",
            0x47,
        );
        member.member = "cctZjkaR.debug.temp.o".to_owned();
        let summary = summarize(&[member], &sample());
        assert_eq!(summary.objects[0].key, "libx.a(cctZjkaR.debug.temp.o)");
        assert_eq!(summary.libraries.len(), 1);
    }

    #[test]
    fn an_unknown_row_makes_its_object_and_the_remainder_unknown_not_smaller() {
        let fp = footprint(
            vec![
                section(".text", Fact::known(0x10), Fact::known(0)),
                section(".odd", Fact::unknown("x"), Fact::known(0)),
            ],
            0x10,
            0,
        );
        let summary = summarize(
            &[
                row("a.o", None, ".text", 8),
                row("a.o", None, ".odd", 4),
                row("b.o", None, ".text", 8),
            ],
            &fp,
        );
        assert_eq!(
            summary
                .objects
                .last()
                .map(|u| (u.key.as_str(), u.nonvolatile)),
            Some(("a.o", None))
        );
        assert_eq!(summary.unattributed_nonvolatile, None);
    }

    #[test]
    fn a_large_link_aggregates_every_object_without_quadratic_work() {
        // 20,000 objects of two rows each, spread over 100 libraries. A list scanned per row made this
        // quadratic: 3.1 s in a debug build on the old shape, 0.13 s now.
        let rows: Vec<(ObjectContribution, Charge)> = (0..40_000_u64)
            .map(|i| {
                let n = i % 20_000;
                let archive = format!("lib{}.a", n % 100);
                (
                    ObjectContribution {
                        object: format!("{archive}(m{n}.o)"),
                        archive: Some(archive),
                        member: format!("m{n}.o"),
                        input_section: ".text".to_owned(),
                        output_section: Some(".text".to_owned()),
                        address: 0x0800_0000 + 4 * i,
                        size: 4,
                        map_line: i,
                    },
                    Charge {
                        nonvolatile: Some(4),
                        runtime_ram: Some(0),
                    },
                )
            })
            .collect();
        let summary = aggregate(&rows, Some(160_000), Some(0));
        assert_eq!(summary.objects.len(), 20_000);
        assert!(
            summary
                .objects
                .iter()
                .all(|o| o.rows == 2 && o.nonvolatile == Some(8))
        );
        assert_eq!(summary.libraries.len(), 100);
        assert!(
            summary
                .libraries
                .iter()
                .all(|l| l.rows == 400 && l.nonvolatile == Some(1_600))
        );
        assert_eq!(summary.unattributed_nonvolatile, Some(0));
        // The order is total: equal Flash ties break on the key.
        assert!(summary.objects.windows(2).all(|w| w[0].key < w[1].key));
    }
}
