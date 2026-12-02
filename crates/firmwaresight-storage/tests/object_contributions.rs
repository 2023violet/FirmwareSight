//! ADR-0033 D5: object rows round-trip through the store without a host path, are immutable, and a
//! build without them reads as "none recorded" rather than as zero.

use std::path::{Path, PathBuf};

use firmwaresight_artifact::pipeline::{self, AnalysisRequest};
use firmwaresight_core::domain::build_snapshot::BuildSnapshot;
use firmwaresight_storage::Database;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/elf")
        .join(name)
}

fn snapshot(elf: &str, map: Option<&str>) -> BuildSnapshot {
    let mut request = AnalysisRequest::new(fixture(elf));
    if let Some(map) = map {
        request = request.with_map(fixture(map));
    }
    pipeline::analyze(&request)
        .expect("the fixture analyzes")
        .snapshot
        .clone()
}

struct TempDb(PathBuf);

impl TempDb {
    fn new(label: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        Self(std::env::temp_dir().join(format!(
            "fwsight-objects-{label}-{}-{nanos:x}.sqlite",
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

#[test]
fn object_rows_round_trip_in_map_order_with_no_host_path() {
    let file = TempDb::new("round-trip");
    let mut db = Database::open(&file.0).expect("opens");
    let snapshot = snapshot(
        "m2-objects/target/firmware.elf",
        Some("m2-objects/target/firmware.map"),
    );
    assert!(!snapshot.objects().is_empty());
    let build = db.import_snapshot("p", "P", &snapshot).expect("imports");

    let read = db.object_contributions(&build).expect("reads");
    assert_eq!(
        read,
        firmwaresight_core::domain::attribution::charged(snapshot.objects(), snapshot.memory()),
        "every field, the import-time charge and the MAP order come back unchanged"
    );
    assert!(
        read.iter()
            .any(|(_, cost)| cost.nonvolatile.is_some_and(|b| b > 0)),
        "a MAP-backed fixture charges real Flash bytes to its objects"
    );

    let paths: i64 = db
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM object_contributions
              WHERE object_key LIKE '%:%' OR object_key LIKE '/%' OR object_key LIKE '%' || char(92) || '%'
                 OR member LIKE '%/%' OR archive LIKE '%/%'",
            [],
            |row| row.get(0),
        )
        .expect("counts");
    assert_eq!(paths, 0, "no stored name is a host path");
}

#[test]
fn stored_rows_are_immutable() {
    let file = TempDb::new("immutable");
    let mut db = Database::open(&file.0).expect("opens");
    let build = db
        .import_snapshot(
            "p",
            "P",
            &snapshot(
                "m2-objects/base/firmware.elf",
                Some("m2-objects/base/firmware.map"),
            ),
        )
        .expect("imports");
    let refused = db.connection().execute(
        "UPDATE object_contributions SET size = size + 1 WHERE build_id = ?1",
        [&build],
    );
    assert!(
        refused.is_err(),
        "an UPDATE of a stored object row is refused"
    );
}

#[test]
fn a_build_without_a_map_has_no_rows_rather_than_zero_rows_of_something() {
    let file = TempDb::new("no-map");
    let mut db = Database::open(&file.0).expect("opens");
    let snapshot = snapshot("m2-objects/target/firmware.elf", None);
    assert!(snapshot.objects().is_empty());
    let build = db.import_snapshot("p", "P", &snapshot).expect("imports");
    assert!(db.object_contributions(&build).expect("reads").is_empty());
}

#[test]
fn a_build_stored_before_0007_reads_unavailable_after_the_migration() {
    // Plan A4: a store at schema 6 holding a MAP-backed build migrates to 7, and that build has no
    // object rows to show, so it reads "none recorded" rather than zero bytes per object.
    let file = TempDb::new("from-0006");
    let snapshot = snapshot(
        "m2-objects/target/firmware.elf",
        Some("m2-objects/target/firmware.map"),
    );
    let snapshot_id = snapshot.id().as_str().to_owned();
    {
        let mut db = Database::open(&file.0).expect("opens");
        db.import_snapshot("p", "P", &snapshot).expect("imports");
        // Step the store back to what migration 0006 left: no object table, no pin log, no region usage,
        // no build provenance, no 0007-0010 record.
        db.connection()
            .execute_batch(
                "DROP TABLE build_provenance;
                 DROP TABLE region_usage;
                 DROP TABLE region_usage_sets;
                 DROP TABLE baseline_pin_events;
                 DROP TABLE object_contributions;
                 DELETE FROM schema_migrations WHERE version >= 7;",
            )
            .expect("stepped down to 6");
    }

    let db = Database::open(&file.0).expect("migrates 6 -> 10");
    let version: i64 = db
        .connection()
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .expect("reads");
    // 0007, R5's 0008 (the baseline pin log), D8's 0009 (region usage) and D10b's 0010 (build provenance)
    // are applied in order.
    assert_eq!(version, 10);
    assert_eq!(
        db.object_attribution(&snapshot_id).expect("reads"),
        None,
        "an old build is unavailable, never zero"
    );
    assert!(
        db.snapshot_has_map(&snapshot_id).expect("reads"),
        "its MAP is still on record, which is what names the other remedy (D6)"
    );
}
