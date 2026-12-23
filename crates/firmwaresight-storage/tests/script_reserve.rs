//! ADR-0048 D4: a stored build says the same about RAM its linker script reserved as the files it was stored
//! from, without a migration, and says "unknown" where an older store kept too little.

use std::path::{Path, PathBuf};

use firmwaresight_artifact::pipeline::{self, Analysis, AnalysisRequest};
use firmwaresight_core::domain::script_reserve::ScriptReserve;
use firmwaresight_storage::Database;

fn analyze(relative: &str, map: Option<&str>) -> Analysis {
    let fixture = |name: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/elf")
            .join(name)
    };
    let mut request = AnalysisRequest::new(fixture(relative));
    if let Some(map) = map {
        request = request.with_map(fixture(map));
    }
    pipeline::analyze(&request).expect("the fixture analyzes")
}

struct TempDb(PathBuf);

impl TempDb {
    fn new(label: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        Self(std::env::temp_dir().join(format!(
            "fwsight-reserve-{label}-{}-{nanos:x}.sqlite",
            std::process::id()
        )))
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

fn stored(db: &Database, analysis: &Analysis) -> ScriptReserve {
    let input = db
        .load_diff_input(analysis.snapshot.id().as_str())
        .expect("loads");
    db.script_reserve(&input).expect("reads")
}

#[test]
fn a_stored_build_agrees_with_its_files() {
    let file = TempDb::new("agree");
    let mut db = Database::open(&file.0).expect("opens");
    for (elf, map) in [
        ("reserve/v1/firmware.elf", Some("reserve/v1/firmware.map")),
        ("reserve/v2/firmware.elf", Some("reserve/v2/firmware.map")),
        (
            "reserve/none/firmware.elf",
            Some("reserve/none/firmware.map"),
        ),
        ("reserve/v1/firmware.elf", None),
        (
            "m2-objects/target/firmware.elf",
            Some("m2-objects/target/firmware.map"),
        ),
        (
            "d4-armlink/base/firmware.axf",
            Some("d4-armlink/base/firmware.map"),
        ),
    ] {
        let analysis = analyze(elf, map);
        db.import_snapshot("p", "P", &analysis.snapshot)
            .expect("imports");
        assert_eq!(
            stored(&db, &analysis),
            analysis.script_reserve(),
            "{elf} with {map:?}"
        );
    }
}

#[test]
fn only_the_scripts_own_section_is_reserved() {
    let v1 = analyze("reserve/v1/firmware.elf", Some("reserve/v1/firmware.map"));
    let ScriptReserve::Reserved { sections } = v1.script_reserve() else {
        panic!("{:?}", v1.script_reserve());
    };
    // `.noinit` (a C array) and `.asmstack` (space from an assembly file) have no object row either.
    assert_eq!(sections.len(), 1, "{sections:?}");
    assert_eq!(sections[0].name, "._user_heap_stack");
    assert_eq!(sections[0].bytes, 0x600 + 3);

    let none = analyze(
        "reserve/none/firmware.elf",
        Some("reserve/none/firmware.map"),
    );
    assert_eq!(none.script_reserve(), ScriptReserve::NoneFound);
}

#[test]
fn a_stored_build_that_kept_too_little_is_unknown() {
    let analysis = analyze("reserve/v1/firmware.elf", Some("reserve/v1/firmware.map"));
    for (label, change) in [
        // Stored before migration 0009, and before 0007.
        ("regions", "DELETE FROM region_usage_sets"),
        ("rows", "DELETE FROM object_contributions"),
        // Linked with `-Wl,-x`: the `static` variables and `$d` are gone together.
        ("local-symbols", "DELETE FROM symbols WHERE name LIKE '$%'"),
        // RAM outside every named region is charged to nothing, as it is when the files are read.
        (
            "default-region",
            "DELETE FROM region_usage WHERE name = 'RAM'",
        ),
    ] {
        let file = TempDb::new(label);
        let mut db = Database::open(&file.0).expect("opens");
        db.import_snapshot("p", "P", &analysis.snapshot)
            .expect("imports");
        assert!(stored(&db, &analysis).bytes().is_some());
        db.connection()
            .execute(change, [])
            .expect("the store changes");
        assert!(
            matches!(stored(&db, &analysis), ScriptReserve::Unknown { .. }),
            "{label}"
        );
    }
}
