//! ADR-0043 D4 from the store: the early-debug objects of a `-g` LTO build are recognized when rows are read, so a
//! build stored before the rule existed is summarized like its files, with no migration and no rewritten row (DR1).

use std::path::{Path, PathBuf};

use firmwaresight_artifact::pipeline::{self, AnalysisRequest};
use firmwaresight_storage::Database;

struct TempDb(PathBuf);

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

#[test]
fn stored_rows_keep_the_names_and_the_summary_does_not() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/elf/lto-debug/v1");
    let request =
        AnalysisRequest::new(fixture.join("firmware.elf")).with_map(fixture.join("firmware.map"));
    let analysis = pipeline::analyze(&request).expect("the fixture analyzes");

    let file = TempDb(
        std::env::temp_dir().join(format!("fwsight-early-debug-{}.sqlite", std::process::id())),
    );
    let mut db = Database::open(&file.0).expect("opens");
    db.import_snapshot("p", "P", &analysis.snapshot)
        .expect("imports");
    let id = analysis.snapshot.id().as_str();

    // The MAP's rows are stored as observed, as every version since migration 0007 stored them.
    let build = db
        .build_id_for_snapshot(id)
        .expect("reads")
        .expect("stored");
    let rows = db.object_contributions(&build).expect("reads");
    assert!(
        rows.iter()
            .any(|(row, _)| row.member.ends_with(".debug.temp.o"))
    );

    let summary = db
        .object_attribution(id)
        .expect("reads")
        .expect("the build has object rows")
        .summary;
    let mut keys: Vec<&str> = summary.objects.iter().map(|o| o.key.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["LTO partitions", "anchor.o"]);
    assert_eq!(summary.lto_partitions, 9);
    assert_eq!(Some(summary), analysis.snapshot.attribution_summary());
}
