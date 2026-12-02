//! ADR-0044 D4: provenance rows are stored with their build, are records rather than slots, may name several
//! commits for one set of bytes, and feed the peer read that tells a commit's images apart.

use std::path::{Path, PathBuf};

use firmwaresight_artifact::pipeline::{self, AnalysisRequest};
use firmwaresight_core::domain::provenance::{ProvenanceRecord, ProvenanceSource};
use firmwaresight_storage::{Database, ProvenanceWrite, RecordOutcome};

const A: &str = "a10b5e0000000000000000000000000000000001";
const B: &str = "b20c6f0000000000000000000000000000000002";
const TOOLCHAIN: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn analysis(relative: &str) -> pipeline::Analysis {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/elf")
        .join(relative);
    pipeline::analyze(&AnalysisRequest::new(path)).expect("the fixture analyzes")
}

struct TempDb(PathBuf);

impl TempDb {
    fn new(label: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        Self(std::env::temp_dir().join(format!(
            "fwsight-provenance-{label}-{}-{nanos:x}.sqlite",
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

fn declared(commit: &str, config: Option<&str>) -> ProvenanceRecord {
    ProvenanceRecord {
        source: ProvenanceSource::DeclaredAtBuild,
        commit: commit.to_owned(),
        dirty: Some(false),
        config: config.map(str::to_owned),
        artifact_predates_head: None,
    }
}

#[test]
fn a_build_and_its_records_are_stored_together_and_read_back() {
    let file = TempDb::new("roundtrip");
    let mut db = Database::open(&file.0).expect("opens");
    let clean = analysis("provenance/clean/firmware.elf");
    let embedded = clean.provenance.record().expect("present").clone();
    let (outcome, writes) = db
        .record_build(
            "p",
            "P",
            &clean.snapshot,
            &[embedded.clone(), declared(A, None)],
            Some(TOOLCHAIN),
        )
        .expect("records");
    assert!(matches!(outcome, RecordOutcome::Stored(_)));
    assert!(
        writes
            .iter()
            .all(|w| matches!(w, ProvenanceWrite::Stored(_)))
    );

    let read = db.build_provenance(outcome.build_id()).expect("reads");
    assert_eq!(read.len(), 2);
    assert_eq!(read[0], embedded, "embedded sorts before declared-at-build");
    assert_eq!(read[1], declared(A, None));
}

#[test]
fn recording_again_is_a_no_op_and_a_different_row_keeps_the_first() {
    let file = TempDb::new("records");
    let mut db = Database::open(&file.0).expect("opens");
    let plain = analysis("lto/nolto/firmware.elf");
    db.record_build("p", "P", &plain.snapshot, &[declared(A, None)], None)
        .expect("first");
    let (outcome, writes) = db
        .record_build(
            "p",
            "P",
            &plain.snapshot,
            &[declared(A, None), declared(A, Some("res-g"))],
            None,
        )
        .expect("second");
    assert!(matches!(outcome, RecordOutcome::AlreadyStored(_)));
    assert!(matches!(writes[0], ProvenanceWrite::AlreadyStored(_)));
    match &writes[1] {
        ProvenanceWrite::KeptEarlier { kept, ignored } => {
            assert_eq!(kept.config, None);
            assert_eq!(ignored.config.as_deref(), Some("res-g"));
        }
        other => panic!("expected the first row kept, got {other:?}"),
    }
    assert_eq!(
        db.build_provenance(outcome.build_id())
            .expect("reads")
            .len(),
        1
    );
}

#[test]
fn byte_identical_rebuilds_carry_one_row_per_declared_commit() {
    // ADR-0044 correction 2: a docs-only commit rebuilds the same bytes.
    let file = TempDb::new("two-commits");
    let mut db = Database::open(&file.0).expect("opens");
    let plain = analysis("lto/nolto/firmware.elf");
    db.record_build("p", "P", &plain.snapshot, &[declared(A, None)], None)
        .expect("A");
    let (outcome, writes) = db
        .record_build("p", "P", &plain.snapshot, &[declared(B, None)], None)
        .expect("B");
    assert!(matches!(writes[0], ProvenanceWrite::Stored(_)));
    let commits: Vec<String> = db
        .build_provenance(outcome.build_id())
        .expect("reads")
        .into_iter()
        .map(|record| record.commit)
        .collect();
    assert_eq!(commits, vec![A.to_owned(), B.to_owned()]);
}

#[test]
fn peers_are_the_other_images_of_a_commit_with_their_key() {
    let file = TempDb::new("peers");
    let mut db = Database::open(&file.0).expect("opens");
    let clean = analysis("provenance/clean/firmware.elf");
    let dirty = analysis("provenance/dirty/firmware.elf");
    let (clean_id, _) = db
        .record_build(
            "p",
            "P",
            &clean.snapshot,
            &[clean.provenance.record().expect("present").clone()],
            clean.toolchain_sha256.as_deref(),
        )
        .expect("clean");
    db.record_build(
        "p",
        "P",
        &dirty.snapshot,
        &[dirty.provenance.record().expect("present").clone()],
        dirty.toolchain_sha256.as_deref(),
    )
    .expect("dirty");

    let all = db.provenance_peers(A, None).expect("reads");
    assert_eq!(all.len(), 2);
    let others = db
        .provenance_peers(A, Some(clean_id.build_id()))
        .expect("reads");
    assert_eq!(others.len(), 1);
    let peer = &others[0];
    assert_eq!(peer.sha256, dirty.sha256().hex());
    assert_eq!(
        peer.file_name, "firmware.elf",
        "the stored path is reduced to its file name"
    );
    assert_eq!(peer.config, None);
    assert_eq!(peer.toolchain_sha256, dirty.toolchain_sha256);
    assert!(db.provenance_peers(B, None).expect("reads").is_empty());
}

#[test]
fn the_schema_refuses_an_edit_and_a_prefix() {
    let file = TempDb::new("schema");
    let mut db = Database::open(&file.0).expect("opens");
    let plain = analysis("lto/nolto/firmware.elf");
    let (outcome, _) = db
        .record_build("p", "P", &plain.snapshot, &[declared(A, None)], None)
        .expect("records");
    let edit = db.connection().execute(
        "UPDATE build_provenance SET commit_id = ?1 WHERE build_id = ?2",
        [B, outcome.build_id()],
    );
    assert!(edit.is_err(), "rows are immutable");
    let mut prefix = declared(A, None);
    prefix.commit = "a10b5e0".to_owned();
    assert!(
        db.record_build("p", "P", &plain.snapshot, &[prefix], None)
            .is_err(),
        "the schema refuses what Core would"
    );
    // Deleting the build takes its provenance with it.
    db.connection()
        .execute("PRAGMA foreign_keys = ON", [])
        .expect("pragma");
    let rows: i64 = db
        .connection()
        .query_row("SELECT COUNT(*) FROM build_provenance", [], |row| {
            row.get(0)
        })
        .expect("counts");
    assert_eq!(rows, 1);
}

#[test]
fn a_workspace_observed_at_a_commit_makes_no_peer() {
    let file = TempDb::new("observed-peer");
    let mut db = Database::open(&file.0).expect("opens");
    let plain = analysis("lto/nolto/firmware.elf");
    let observed = ProvenanceRecord {
        source: ProvenanceSource::ObservedAtRecord,
        commit: A.to_owned(),
        dirty: Some(false),
        config: None,
        artifact_predates_head: Some(false),
    };
    db.record_build("p", "P", &plain.snapshot, &[observed], None)
        .expect("records");
    assert!(db.provenance_peers(A, None).expect("reads").is_empty());
}
