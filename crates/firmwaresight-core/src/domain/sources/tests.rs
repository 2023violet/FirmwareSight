use super::*;

const FLASH: Charge = Charge {
    nonvolatile: Some(1),
    runtime_ram: Some(0),
};

fn unit(name: &str, comp_dir: &str) -> SourceUnit {
    SourceUnit {
        name: name.to_owned(),
        comp_dir: Some(comp_dir.to_owned()),
    }
}

fn piece(begin: u64, end: u64, level: u32, unit: usize) -> SourcePiece {
    SourcePiece {
        begin,
        end,
        level,
        unit: Some(unit),
    }
}

/// A MAP row; `cost` has 1 where the row is charged, 0 where it is not, `None` where that is Unknown.
fn row(object: &str, address: u64, size: u64, cost: Charge) -> (ObjectContribution, Charge) {
    let charged = |side: Option<u64>| side.map(|one| one * size);
    (
        ObjectContribution {
            object: object.to_owned(),
            archive: None,
            member: object.to_owned(),
            input_section: ".text".to_owned(),
            output_section: Some(".text".to_owned()),
            address,
            size,
            map_line: 1,
        },
        Charge {
            nonvolatile: charged(cost.nonvolatile),
            runtime_ram: charged(cost.runtime_ram),
        },
    )
}

fn partition(address: u64, size: u64) -> (ObjectContribution, Charge) {
    row("ccA.ltrans0.ltrans.o", address, size, FLASH)
}

fn table(
    units: Vec<SourceUnit>,
    pieces: Vec<SourcePiece>,
    rows: &[(ObjectContribution, Charge)],
) -> SourceTable {
    split_rows(&SourceRecords { units, pieces }, rows)
}

fn flash(table: &SourceTable) -> Vec<(&str, u64)> {
    table
        .files
        .iter()
        .map(|file| {
            (
                file.name.as_str(),
                file.bytes.nonvolatile.expect("a known figure"),
            )
        })
        .collect()
}

fn names(units: Vec<SourceUnit>) -> Vec<String> {
    let paths: Vec<SourcePath> = units.iter().map(SourcePath::of).collect();
    normalized(&paths.iter().collect::<Vec<_>>())
}

#[test]
fn a_byte_belongs_to_the_file_it_was_written_in() {
    // a.c's function holds code of b.c, which holds code of a header function compiled into c.c.
    let table = table(
        vec![
            unit("/w/p/a.c", "/"),
            unit("/w/p/b.c", "/"),
            unit("/w/p/c.c", "/"),
        ],
        vec![
            piece(0x100, 0x140, 0, 0),
            piece(0x110, 0x130, 1, 1),
            piece(0x118, 0x120, 2, 2),
        ],
        &[partition(0x100, 0x48)],
    );
    assert_eq!(flash(&table), [("a.c", 0x20), ("b.c", 0x18), ("c.c", 8)]);
    assert_eq!(
        table.unattributed.nonvolatile,
        Some(8),
        "after the function"
    );
    assert_eq!(table.total.nonvolatile, Some(0x48));
}

#[test]
fn only_partition_rows_are_split() {
    let table = table(
        vec![unit("/w/p/a.c", "/")],
        vec![piece(0x100, 0x180, 0, 0)],
        &[
            row("startup.o", 0x100, 0x20, FLASH),
            partition(0x120, 0x20),
            row("libc.a(memcpy.o)", 0x140, 0x40, FLASH),
        ],
    );
    assert_eq!(flash(&table), [("a.c", 0x20)]);
    assert_eq!(table.total.nonvolatile, Some(0x20));
}

#[test]
fn each_budget_adds_up_and_unknown_stays_unknown() {
    let data = Charge {
        nonvolatile: Some(1),
        runtime_ram: Some(1),
    };
    let bss = Charge {
        nonvolatile: Some(0),
        runtime_ram: Some(1),
    };
    let unknown = Charge {
        nonvolatile: None,
        runtime_ram: Some(1),
    };
    let units = vec![unit("/w/p/a.c", "/"), unit("/w/p/b.c", "/")];
    let pieces = vec![
        piece(0x100, 0x110, 0, 0),
        piece(0x2000, 0x2008, 0, 0),
        piece(0x2010, 0x2030, 0, 1),
    ];
    let mut rows = vec![
        partition(0x100, 0x10),
        row("ccA.ltrans0.ltrans.o", 0x2000, 0x10, data),
        row("ccA.ltrans1.ltrans.o", 0x2010, 0x20, bss),
    ];
    let split = table(units.clone(), pieces.clone(), &rows);
    let sum = |pick: fn(&SourceBytes) -> Option<u64>, table: &SourceTable| {
        table
            .files
            .iter()
            .map(|file| pick(&file.bytes))
            .chain([pick(&table.unattributed)])
            .sum::<Option<u64>>()
    };
    assert_eq!(sum(|b| b.nonvolatile, &split), split.total.nonvolatile);
    assert_eq!(sum(|b| b.runtime_ram, &split), split.total.runtime_ram);
    assert_eq!(split.total.nonvolatile, Some(0x20));
    assert_eq!(split.total.runtime_ram, Some(0x30));

    // An Unknown charge is Unknown for the files in that row and for the totals, and for nothing else.
    rows[2] = row("ccA.ltrans1.ltrans.o", 0x2010, 0x20, unknown);
    let split = table(units, pieces, &rows);
    assert_eq!(split.files[0].name, "a.c");
    assert_eq!(split.files[0].bytes.nonvolatile, Some(0x18));
    assert_eq!(split.files[1].name, "b.c");
    assert_eq!(split.files[1].bytes.nonvolatile, None);
    assert_eq!(split.files[1].bytes.runtime_ram, Some(0x20));
    assert_eq!(split.total.nonvolatile, None);
}

#[test]
fn code_dwarf_names_no_file_for_is_not_given_to_its_caller() {
    let mut inner = piece(0x104, 0x108, 1, 0);
    inner.unit = None;
    let table = table(
        vec![unit("/w/p/a.c", "/")],
        vec![piece(0x100, 0x110, 0, 0), inner],
        &[partition(0x100, 0x10)],
    );
    assert_eq!(flash(&table), [("a.c", 12)]);
    assert_eq!(table.unattributed.nonvolatile, Some(4));
}

#[test]
fn one_function_described_by_two_units_counts_once_whatever_the_order() {
    let units = vec![unit("/w/p/z.c", "/"), unit("/w/p/a.c", "/")];
    let mut pieces = vec![piece(0x100, 0x110, 0, 0), piece(0x100, 0x110, 0, 1)];
    let rows = [partition(0x100, 0x10)];
    assert_eq!(
        flash(&table(units.clone(), pieces.clone(), &rows)),
        [("a.c", 16)]
    );
    pieces.reverse();
    assert_eq!(flash(&table(units, pieces, &rows)), [("a.c", 16)]);
}

#[test]
fn overlaid_rows_are_not_split() {
    // Two overlays run at one address: DWARF cannot say which of them a byte is in.
    let table = table(
        vec![unit("/w/p/a.c", "/")],
        vec![piece(0x100, 0x140, 0, 0)],
        &[
            partition(0x100, 0x10),
            row("overlay.o", 0x108, 0x10, FLASH),
            partition(0x120, 0x20),
        ],
    );
    assert_eq!(flash(&table), [("a.c", 0x20)]);
    assert_eq!(table.unattributed.nonvolatile, Some(0x10));
    assert_eq!(table.total.nonvolatile, Some(0x30));
}

#[test]
fn debug_rows_at_address_zero_are_not_image_bytes() {
    let free = Charge {
        nonvolatile: Some(0),
        runtime_ram: Some(0),
    };
    let table = table(
        vec![unit("/w/p/a.c", "/")],
        vec![piece(0, 0x10, 0, 0)],
        &[
            row("ccA.ltrans0.ltrans.o", 0, 0x1000, free),
            partition(0, 0x20),
        ],
    );
    assert_eq!(flash(&table), [("a.c", 0x10)], "not taken for an overlay");
    assert_eq!(table.total.nonvolatile, Some(0x20));
}

#[test]
fn a_missing_input_is_a_reason() {
    let evidence = SourceEvidence::unavailable("no DWARF");
    let split_of = |rows: Option<&[ObjectContribution]>| split(&evidence, rows, None);
    assert_eq!(
        split_of(None),
        SourceSplit::NoPartitions {
            reason: NO_MAP.to_owned()
        }
    );
    assert_eq!(
        split_of(Some(&[row("main.o", 0x100, 4, FLASH).0])),
        SourceSplit::NoPartitions {
            reason: NO_PARTITIONS.to_owned()
        }
    );
    assert_eq!(
        split_of(Some(&[partition(0x100, 4).0])),
        SourceSplit::Unavailable {
            reason: "no DWARF".to_owned()
        }
    );
}

#[test]
fn the_directory_all_files_share_is_removed() {
    let expected = ["runtime/src/foc.c", "board/main.c"];
    for units in [
        // Two build directories of one tree, one naming its units relative to the build directory.
        vec![
            unit("D:/a/proj/runtime/src/foc.c", "D:/a/proj/build"),
            unit("d:\\a\\proj\\board\\main.c", "D:/a/proj/build"),
        ],
        vec![
            unit("../runtime/src/foc.c", "/home/ci/other/build"),
            unit("../board/./main.c", "/home/ci/other/build"),
        ],
        // A prefix map that leaves relative names.
        vec![unit("runtime/src/foc.c", "."), unit("board/main.c", ".")],
    ] {
        assert_eq!(names(units), expected);
    }
}

#[test]
fn no_name_keeps_a_directory_of_the_machine() {
    // Nothing in common, a drive in common, and one directory below the root in common: a person's name
    // could come next.
    for units in [
        vec![unit("C:/Users/ann/p/a.c", ""), unit("D:/sdk/b.c", "")],
        vec![unit("C:/Users/ann/p/a.c", ""), unit("C:/sdk/x/b.c", "")],
        vec![unit("C:/Users/ann/p/a.c", ""), unit("C:/Users/bob/b.c", "")],
        vec![unit("/home/ann/p/a.c", ""), unit("/home/bob/b.c", "")],
        vec![unit("//srv/share/a.c", ""), unit("//srv/share/x/b.c", "")],
        vec![unit("../ann/a.c", "."), unit("src/b.c", ".")],
    ] {
        let names = names(units.clone());
        assert_eq!(names[0], "a.c", "{units:?}");
        assert!(names[1].ends_with("b.c"));
        for name in &names {
            assert!(!name.contains("ann") && !name.contains("bob"), "{name}");
            assert!(!name.starts_with('/') && !name.contains(':'), "{name}");
        }
    }
    assert_eq!(
        names(vec![unit("C:/Users/ann/p/a.c", ""), unit("gen/b.c", ".")]),
        ["a.c", "gen/b.c"],
        "a relative name keeps its directories beside an absolute one"
    );
    assert_eq!(names(vec![unit("/w/p/only.c", "")]), ["only.c"]);
    assert_eq!(names(vec![unit("..", "")]), ["(unnamed)"]);
}

#[test]
fn one_file_compiled_twice_is_one_row() {
    let table = table(
        vec![
            unit("/w/p/a.c", "/"),
            unit("../a.c", "/w/p/build"),
            unit("/w/p/b.c", "/"),
        ],
        vec![
            piece(0x100, 0x104, 0, 0),
            piece(0x104, 0x108, 0, 1),
            piece(0x108, 0x10a, 0, 2),
        ],
        &[partition(0x100, 0x10)],
    );
    assert_eq!(flash(&table), [("a.c", 8), ("b.c", 2)]);
}

#[test]
fn files_outside_the_partitions_do_not_choose_the_names() {
    let table = table(
        vec![
            unit("/w/p/src/a.c", "/"),
            unit("/w/p/src/b.c", "/"),
            unit("/opt/toolchain/crt.c", "/"),
        ],
        vec![
            piece(0x100, 0x104, 0, 0),
            piece(0x104, 0x108, 0, 1),
            piece(0x200, 0x210, 0, 2),
        ],
        &[partition(0x100, 8), row("crt.o", 0x200, 0x10, FLASH)],
    );
    assert_eq!(flash(&table), [("a.c", 4), ("b.c", 4)]);
}

fn available(files: &[(&str, u64)], unattributed: u64) -> SourceSplit {
    let bytes = |nonvolatile: u64| SourceBytes {
        nonvolatile: Some(nonvolatile),
        runtime_ram: Some(0),
    };
    SourceSplit::Available(SourceTable {
        files: files
            .iter()
            .map(|(name, size)| SourceFile {
                name: (*name).to_owned(),
                bytes: bytes(*size),
            })
            .collect(),
        unattributed: bytes(unattributed),
        total: bytes(files.iter().map(|(_, size)| size).sum::<u64>() + unattributed),
    })
}

#[test]
fn a_comparison_lists_every_change_and_adds_up() {
    let diff = compare(
        available(
            &[("a.c", 100), ("b.c", 50), ("gone.c", 7), ("same.c", 9)],
            5,
        ),
        available(
            &[("a.c", 104), ("b.c", 20), ("new.c", 11), ("same.c", 9)],
            6,
        ),
    );
    let rows: Vec<_> = diff
        .files
        .iter()
        .map(|file| {
            (
                file.name.as_str(),
                file.base.is_some(),
                file.target.is_some(),
                file.nonvolatile_delta().expect("known"),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("b.c", true, true, -30),
            ("new.c", false, true, 11),
            ("gone.c", true, false, -7),
            ("a.c", true, true, 4),
        ]
    );
    assert_eq!(diff.unchanged_files, 1);
    // 150 - 171: the files changed by -22 and the remainder by +1.
    let (SourceSplit::Available(base), SourceSplit::Available(target)) = (&diff.base, &diff.target)
    else {
        panic!("both sides are split");
    };
    let row = change(base.total.nonvolatile, target.total.nonvolatile);
    let rest = change(
        base.unattributed.nonvolatile,
        target.unattributed.nonvolatile,
    );
    let files: i64 = rows.iter().map(|row| row.3).sum();
    assert_eq!(row, rest.map(|rest| rest + files));
}

#[test]
fn a_side_without_a_split_compares_nothing() {
    let missing = SourceSplit::Unavailable {
        reason: "no DWARF".to_owned(),
    };
    let diff = compare(missing.clone(), available(&[("a.c", 4)], 0));
    assert!(diff.any_partitions());
    assert!(diff.files.is_empty());
    assert_eq!(diff.unchanged_files, 0);

    let none = SourceSplit::NoPartitions {
        reason: NO_PARTITIONS.to_owned(),
    };
    assert!(!compare(none.clone(), none.clone()).any_partitions());
    assert!(compare(none, missing).any_partitions());
}

#[test]
fn a_stored_build_keeps_its_partitions_but_not_their_split() {
    let summary = |lto_partitions| AttributionSummary {
        objects: Vec::new(),
        libraries: Vec::new(),
        unattributed_nonvolatile: None,
        unattributed_runtime_ram: None,
        lto_partitions,
    };
    let stored =
        |summary: Option<&AttributionSummary>| SourceSplit::without_dwarf(summary, "stored");
    assert!(!stored(None).has_partitions());
    assert!(!stored(Some(&summary(0))).has_partitions());
    assert_eq!(
        stored(Some(&summary(3))),
        SourceSplit::Unavailable {
            reason: "stored".to_owned()
        }
    );
}

#[test]
fn damaged_records_neither_panic_nor_overflow() {
    let mut lost = piece(0x100, 0x110, u32::MAX, 0);
    lost.unit = Some(99);
    let table = table(
        vec![unit("", ""), unit("///", "\\\\")],
        vec![
            lost,
            piece(u64::MAX - 1, u64::MAX, 0, 1),
            piece(0x20, 0x10, 0, 0),
            piece(0, u64::MAX, 0, 0),
        ],
        &[partition(0x100, 0x20), partition(u64::MAX - 4, 0x10)],
    );
    assert_eq!(table.total.nonvolatile, Some(0x30));
}

#[test]
fn dwarf_that_describes_other_code_only_is_a_reason() {
    // Linked with -g but compiled without it: the units there are describe nothing in the partitions.
    let rows = [partition(0x100, 0x20).0];
    let records = SourceRecords {
        units: vec![unit("/w/p/hal.c", "/")],
        pieces: vec![piece(0x800, 0x840, 0, 0)],
    };
    assert_eq!(
        split(&SourceEvidence::Available(records), Some(&rows), None),
        SourceSplit::Unavailable {
            reason: NOTHING_NAMED.to_owned()
        }
    );
}

#[test]
fn no_name_shows_the_directory_of_a_user_wherever_homes_are_mounted() {
    for (one, other) in [
        ("/mnt/c/Users/ann/p/main.c", "/mnt/c/Users/bob/x/b.c"),
        ("/mnt/c/Users/ann/p/main.c", "/mnt/c/sdk/x/b.c"),
        ("/var/home/ann/p/main.c", "/var/home/bob/x/b.c"),
        ("//?/UNC/srv/home/ann/main.c", "//?/UNC/srv/home/bob/b.c"),
        ("//srv/vol/home/ann/main.c", "//srv/vol/home/bob/b.c"),
        ("D:/old/Users/ann/main.c", "D:/old/Users/bob/b.c"),
        ("../../../home/ann/p/main.c", "../../../opt/x/b.c"),
    ] {
        assert_eq!(
            names(vec![unit(one, "."), unit(other, ".")]),
            ["main.c", "b.c"],
            "{one}"
        );
    }
    // One user: the name is part of what all files share.
    assert_eq!(
        names(vec![
            unit("/var/home/ann/p/app/main.c", "/"),
            unit("/var/home/ann/p/lib/b.c", "/")
        ]),
        ["app/main.c", "lib/b.c"]
    );
    // A project's own directory called home.
    assert_eq!(
        names(vec![
            unit("/home/ann/p/home/light/a.c", "/"),
            unit("/home/ann/p/lib/b.c", "/")
        ]),
        ["home/light/a.c", "lib/b.c"]
    );
}

#[test]
fn the_verbatim_forms_and_the_case_of_a_windows_path_name_the_same_directory() {
    assert_eq!(
        names(vec![
            unit("C:/Work/P/app/main.c", "/"),
            unit("c:/work/p/lib/a.c", "/"),
            unit("\\\\?\\C:\\Work\\P\\lib\\b.c", "/"),
        ]),
        ["app/main.c", "lib/a.c", "lib/b.c"]
    );
}

#[test]
fn early_debug_objects_alone_are_no_partitions() {
    // `-flto-partition=none` with -g: one `lto.o` and the early-debug objects, which share the folded key.
    let rows = [
        row("cctZjkaR.lto.o", 0x100, 0x20, FLASH).0,
        row("cctZjkaR.debug.temp.o", 0, 0x47, FLASH).0,
    ];
    assert_eq!(
        split(
            &SourceEvidence::Available(SourceRecords::default()),
            Some(&rows),
            None
        ),
        SourceSplit::NoPartitions {
            reason: NO_PARTITIONS.to_owned()
        }
    );
}
