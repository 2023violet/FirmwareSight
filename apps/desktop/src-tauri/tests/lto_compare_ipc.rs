//! D10a-2 (ADR-0043) through the desktop IPC: two real GCC builds from `fixtures/elf/lto`, stored the way the
//! product stores them and compared from storage, must reach the page with pairing, LTO evidence and the
//! partition group intact, and the Analyze memory summary must carry each region's span and gaps.

use std::path::{Path, PathBuf};

use firmwaresight_desktop::ipc::{
    CompareRequestDto, HistoryTrendRequestDto, ObjectChangeQueryDto, ObjectRequestDto,
    SymbolChangeQueryDto,
};
use firmwaresight_desktop::{Session, service::FixtureCatalog};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .expect("the desktop shell lives at <root>/apps/desktop/src-tauri")
        .to_path_buf()
}

/// A scratch store for this test only; never the user's.
struct TempDb(PathBuf);

impl TempDb {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "fwsight-d10a2-{label}-{}-{:x}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        Self(path)
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut candidate = self.0.as_os_str().to_os_string();
            candidate.push(suffix);
            let _ = std::fs::remove_file(Path::new(&candidate));
        }
    }
}

fn store(
    session: &Session,
    variant: &str,
) -> (String, firmwaresight_desktop::ipc::AnalysisSummaryDto) {
    let root = repo_root().join("fixtures/elf").join(variant);
    let selection = session
        .stage_artifact(root.join("firmware.elf"), "op-stage")
        .expect("the fixture stages");
    session
        .stage_map(&selection.selection_id, root.join("firmware.map"), "op-map")
        .expect("the MAP stages");
    let summary = session
        .analyze_selection(&selection.selection_id, "op-analyze")
        .expect("the fixture analyzes and stores");
    (summary.identity.snapshot_id.clone(), summary)
}

#[test]
fn a_stored_lto_pair_reaches_the_page_with_pairing_evidence_and_the_partition_group() {
    let db = TempDb::new("pair");
    let session =
        Session::open(FixtureCatalog::from_environment(), &db.0).expect("a session opens");
    let (base, _) = store(&session, "lto/nolto");
    let (target, analysis) = store(&session, "lto/partial");

    // Analyze: the RAM region's span counts the 4-byte alignment gap the section sum leaves out.
    let ram = analysis
        .memory
        .region_usage
        .iter()
        .find(|region| region.name == "RAM")
        .expect("the RAM region");
    assert_eq!(ram.used_bytes.as_deref(), Some("196"));
    assert_eq!(ram.span_bytes.as_deref(), Some("200"));
    assert_eq!(ram.gap_bytes.as_deref(), Some("4"));
    assert_eq!(ram.gaps[0].address, "0x20000004");

    let summary = session
        .compare_snapshots(
            &CompareRequestDto {
                base_snapshot_id: base,
                target_snapshot_id: target,
            },
            "op-compare",
        )
        .expect("the stored pair compares");

    assert!(
        summary.lto.base.is_none(),
        "the no-LTO build carries no evidence"
    );
    let lto = summary
        .lto
        .target
        .expect("the partial-LTO build carries evidence");
    assert_eq!(lto.partitions, 9);
    assert_eq!(lto.objects_outside, Some(1), "the -fno-lto anchor");
    assert!(summary.symbol_comparison.excluded_base.mapping > 0);
    assert!(summary.symbol_comparison.renamed > 0);
    assert!(summary.warnings.iter().any(|warning| warning.code == "LTO"));

    let symbols = session
        .query_symbol_changes(
            &SymbolChangeQueryDto {
                diff_id: summary.diff_id.clone(),
                filter: Some("trip_resolve".to_owned()),
                ..SymbolChangeQueryDto::default()
            },
            "op-symbols",
        )
        .expect("the symbol page answers");
    let fragment = symbols
        .rows
        .iter()
        .find(|row| row.name == "trip_resolve.part.0")
        .expect("the stacked fragment rename is one row");
    assert_eq!(fragment.pairing.as_deref(), Some("renamed"));
    assert_eq!(fragment.binding_change, "globalized");
    assert_eq!(
        fragment.target_name.as_deref(),
        Some("trip_resolve.part.0.lto_priv.0")
    );

    let objects = session
        .query_object_changes(
            &ObjectChangeQueryDto {
                diff_id: summary.diff_id.clone(),
                ..ObjectChangeQueryDto::default()
            },
            "op-objects",
        )
        .expect("the object page answers");
    let group = objects
        .rows
        .iter()
        .find(|row| row.key == "LTO partitions")
        .expect("the partitions fold into one row");
    assert_eq!(group.change_kind, "Changed");
    assert_eq!(
        group.folded.len(),
        2,
        "control.o and telemetry.o went into the partitions"
    );
    assert!(
        objects.rows.iter().all(|row| !row.key.contains(".ltrans")),
        "no partition file name reaches the page"
    );
}

/// ADR-0043 A2 from storage: the `-g` builds in `fixtures/elf/dwarf`, stored and compared from the store, leave
/// the 48 symbols the partial-LTO build holds in `.debug_info` out of the comparison. The store keeps the rows;
/// the rule reads each stored section's role.
#[test]
fn a_stored_g_pair_leaves_its_debug_section_symbols_out() {
    let db = TempDb::new("debug");
    let session =
        Session::open(FixtureCatalog::from_environment(), &db.0).expect("a session opens");
    let mut ids = Vec::new();
    for variant in ["nolto", "partial"] {
        let elf = repo_root()
            .join("fixtures/elf/dwarf")
            .join(variant)
            .join("firmware.elf");
        let selection = session
            .stage_artifact(elf, "op-stage")
            .expect("the fixture stages");
        let summary = session
            .analyze_selection(&selection.selection_id, "op-analyze")
            .expect("the fixture analyzes and stores");
        ids.push(summary.identity.snapshot_id.clone());
    }
    let summary = session
        .compare_snapshots(
            &CompareRequestDto {
                base_snapshot_id: ids[0].clone(),
                target_snapshot_id: ids[1].clone(),
            },
            "op-compare",
        )
        .expect("the stored pair compares");

    let symbols = &summary.counts.symbols;
    assert_eq!(
        (
            symbols.added,
            symbols.removed,
            symbols.changed,
            symbols.ambiguous
        ),
        (1, 2, 8, 2)
    );
    assert_eq!(summary.symbol_comparison.excluded_base.debug, 0);
    assert_eq!(summary.symbol_comparison.excluded_target.debug, 48);
}

/// ADR-0043 D4 from storage: a `-g` LTO build's early-debug objects (`ccXXXXXX.debug.temp.o`) are neither rows of
/// the Objects table nor changes, and are not counted as outside LTO.
#[test]
fn a_stored_g_lto_pair_shows_no_early_debug_object() {
    let db = TempDb::new("early-debug");
    let session =
        Session::open(FixtureCatalog::from_environment(), &db.0).expect("a session opens");
    let (base, _) = store(&session, "lto-debug/v1");
    let (target, _) = store(&session, "lto-debug/v2");

    let objects = session
        .query_objects(
            &ObjectRequestDto {
                snapshot_id: base.clone(),
                ..ObjectRequestDto::default()
            },
            "op-objects",
        )
        .expect("the object page answers");
    let keys: Vec<&str> = objects.rows.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(keys.contains(&"LTO partitions") && keys.contains(&"anchor.o"));

    let summary = session
        .compare_snapshots(
            &CompareRequestDto {
                base_snapshot_id: base,
                target_snapshot_id: target,
            },
            "op-compare",
        )
        .expect("the stored pair compares");
    for side in [&summary.lto.base, &summary.lto.target] {
        let evidence = side.as_ref().expect("both builds carry evidence");
        assert_eq!(
            (evidence.partitions, evidence.objects_outside),
            (9, Some(1))
        );
    }
    let changes = session
        .query_object_changes(
            &ObjectChangeQueryDto {
                diff_id: summary.diff_id,
                ..ObjectChangeQueryDto::default()
            },
            "op-changes",
        )
        .expect("the change page answers");
    let keys: Vec<&str> = changes.rows.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys, ["LTO partitions"]);

    // History: the same one row, not one mover per random partition name.
    let trend = session
        .history_trend(&HistoryTrendRequestDto { limit: None }, "op-trend")
        .expect("the trend reads");
    let movers: Vec<_> = trend
        .movers_flash
        .iter()
        .map(|mover| (mover.object.as_str(), mover.delta))
        .collect();
    assert_eq!(movers, [("LTO partitions", Some(8))]);
}
