//! `fwsight` baseline freshness (ADR-0044): every verdict through the shipped binary, exit 7 only for a
//! STALE base under `--require-fresh-baseline`, and the store touched only when asked.
//!
//! Every test that records names its own store with `--store`, so nothing here touches a real user's store.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static NEXT: AtomicUsize = AtomicUsize::new(0);

const A: &str = "a10b5e0000000000000000000000000000000001";
const B: &str = "b20c6f0000000000000000000000000000000002";
const CLEAN: &str = "fixtures/elf/provenance/clean/firmware.elf";
const DIRTY: &str = "fixtures/elf/provenance/dirty/firmware.elf";
const OTHER: &str = "fixtures/elf/provenance/other/firmware.elf";
const MALFORMED: &str = "fixtures/elf/provenance/malformed/firmware.elf";
const PLAIN: &str = "fixtures/elf/lto/nolto/firmware.elf";
const PARTIAL: &str = "fixtures/elf/lto/partial/firmware.elf";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("apps/cli lives at <root>/apps/cli")
        .to_path_buf()
}

fn run(args: &[&str]) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_fwsight"))
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("the fwsight binary is built for its own tests");
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    assert!(!stderr.contains("panicked"), "the CLI panicked:\n{stderr}");
    output
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "fwsight-provenance-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }

    fn store(&self) -> String {
        self.0.join("store.sqlite").to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("stdout is one JSON document")
}

#[test]
fn a_stale_embedded_base_exits_seven_only_when_asked() {
    let asked = run(&[
        "diff",
        OTHER,
        CLEAN,
        "--base-commit",
        A,
        "--require-fresh-baseline",
    ]);
    assert_eq!(asked.status.code(), Some(7), "{}", stderr(&asked));
    assert!(stdout(&asked).contains("[STALE]"));
    assert!(stderr(&asked).contains("STALE against"));

    let not_asked = run(&["diff", OTHER, CLEAN, "--base-commit", A]);
    assert_eq!(not_asked.status.code(), Some(0));
    assert!(stdout(&not_asked).contains("[STALE]"));
}

#[test]
fn the_json_document_carries_both_verdicts_and_the_exports_are_written_first() {
    let dir = TempDir::new();
    let summary = dir.0.join("summary.md");
    let output = run(&[
        "diff",
        OTHER,
        CLEAN,
        "--json",
        "--base-commit",
        A,
        "--target-commit",
        A,
        "--require-fresh-baseline",
        "--summary-md",
        summary.to_str().expect("utf-8 path"),
    ]);
    assert_eq!(output.status.code(), Some(7));
    let doc = json(&output);
    assert_eq!(doc["freshness"]["base"]["verdict"], "stale");
    assert_eq!(doc["freshness"]["base"]["basis"], "embedded");
    assert_eq!(doc["freshness"]["target"]["verdict"], "fresh");
    let text = std::fs::read_to_string(&summary).expect("the summary was written before exit 7");
    assert!(text.contains("**Base freshness: STALE**"));
    assert!(text.contains("**Target freshness: FRESH**"));
}

#[test]
fn without_an_expected_commit_the_document_has_no_freshness_key() {
    let doc = json(&run(&["diff", OTHER, CLEAN, "--json"]));
    assert!(doc.get("freshness").is_none());
}

#[test]
fn a_dirty_base_is_review_and_passes() {
    let output = run(&[
        "diff",
        DIRTY,
        CLEAN,
        "--base-commit",
        A,
        "--require-fresh-baseline",
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).contains("[REVIEW]"));
    assert!(stdout(&output).contains("uncommitted"));
}

#[test]
fn no_provenance_is_unknown_never_fresh_and_a_malformed_section_says_why() {
    let plain = run(&["diff", PLAIN, CLEAN, "--json", "--base-commit", A]);
    assert_eq!(plain.status.code(), Some(0));
    assert_eq!(json(&plain)["freshness"]["base"]["verdict"], "unknown");

    let malformed = json(&run(&[
        "diff",
        MALFORMED,
        CLEAN,
        "--json",
        "--base-commit",
        A,
    ]));
    let reasons = malformed["freshness"]["base"]["reasons"]
        .as_array()
        .expect("reasons");
    assert!(reasons[0].as_str().expect("text").contains("malformed"));
}

#[test]
fn a_prefix_or_a_bad_name_is_a_usage_error() {
    assert_eq!(
        run(&["diff", OTHER, CLEAN, "--base-commit", "a10b5e0"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run(&["diff", OTHER, CLEAN, "--require-fresh-baseline"])
            .status
            .code(),
        Some(2),
        "--require-fresh-baseline needs --base-commit"
    );
    assert_eq!(
        run(&["analyze", PLAIN, "--commit", A]).status.code(),
        Some(2),
        "--commit needs --record"
    );
    assert_eq!(
        run(&[
            "analyze", PLAIN, "--record", "--commit", A, "--config", "a b"
        ])
        .status
        .code(),
        Some(2)
    );
}

#[test]
fn a_declared_commit_in_the_store_decides_for_an_image_without_a_section() {
    let dir = TempDir::new();
    let store = dir.store();
    let recorded = run(&[
        "analyze", PLAIN, "--record", "--store", &store, "--commit", A,
    ]);
    assert_eq!(recorded.status.code(), Some(0), "{}", stderr(&recorded));
    assert!(stderr(&recorded).contains("provenance declared-at-build commit"));

    // Without --store the store is not read, so nothing is known.
    let unread = json(&run(&["diff", PLAIN, CLEAN, "--json", "--base-commit", B]));
    assert_eq!(unread["freshness"]["base"]["verdict"], "unknown");

    let stale = run(&[
        "diff",
        PLAIN,
        CLEAN,
        "--json",
        "--store",
        &store,
        "--base-commit",
        B,
        "--require-fresh-baseline",
    ]);
    assert_eq!(stale.status.code(), Some(7));
    assert_eq!(
        json(&stale)["freshness"]["base"]["basis"],
        "declared-at-build"
    );

    let fresh = json(&run(&[
        "diff",
        PLAIN,
        CLEAN,
        "--json",
        "--store",
        &store,
        "--base-commit",
        A,
    ]));
    assert_eq!(fresh["freshness"]["base"]["verdict"], "fresh");
}

#[test]
fn unnamed_images_of_one_commit_are_indistinguishable_and_names_resolve_it() {
    // Two different images declared at the same commit, same file name and toolchain, no configuration.
    let dir = TempDir::new();
    let store = dir.store();
    for elf in [PLAIN, PARTIAL] {
        let output = run(&["analyze", elf, "--record", "--store", &store, "--commit", A]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }
    let second = run(&[
        "analyze", PARTIAL, "--record", "--store", &store, "--commit", A,
    ]);
    assert!(
        stderr(&second).contains("CONFIG INDISTINGUISHABLE"),
        "recording warns: {}",
        stderr(&second)
    );
    let doc = json(&run(&[
        "diff",
        PLAIN,
        CLEAN,
        "--json",
        "--store",
        &store,
        "--base-commit",
        A,
        "--require-fresh-baseline",
    ]));
    assert_eq!(
        doc["freshness"]["base"]["verdict"],
        "configIndistinguishable"
    );

    // Named, the same two images are told apart.
    let named = TempDir::new();
    let store = named.store();
    for (elf, config) in [(PLAIN, "nolto"), (PARTIAL, "partial")] {
        let output = run(&[
            "analyze", elf, "--record", "--store", &store, "--commit", A, "--config", config,
        ]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }
    let doc = json(&run(&[
        "diff",
        PLAIN,
        CLEAN,
        "--json",
        "--store",
        &store,
        "--base-commit",
        A,
    ]));
    assert_eq!(doc["freshness"]["base"]["verdict"], "fresh");
}

#[test]
fn an_embedded_commit_contradicted_by_a_declaration_warns_and_is_stale() {
    let dir = TempDir::new();
    let store = dir.store();
    let output = run(&[
        "analyze", CLEAN, "--record", "--store", &store, "--commit", B,
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        stderr(&output).contains("source conflict"),
        "{}",
        stderr(&output)
    );
    // The image says A and matches --base-commit A, but a declaration of B for the same bytes contradicts it.
    let doc = json(&run(&[
        "diff",
        CLEAN,
        DIRTY,
        "--json",
        "--store",
        &store,
        "--base-commit",
        A,
    ]));
    assert_eq!(doc["freshness"]["base"]["verdict"], "stale");
}

#[test]
fn diff_record_stores_both_sides_with_their_embedded_provenance() {
    let dir = TempDir::new();
    let store = dir.store();
    let output = run(&["diff", DIRTY, CLEAN, "--record", "--store", &store]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stderr(&output)
            .matches("provenance embedded commit")
            .count(),
        2
    );
    let db = firmwaresight_storage::Database::open(Path::new(&store)).expect("opens");
    let rows: i64 = db
        .connection()
        .query_row("SELECT COUNT(*) FROM build_provenance", [], |row| {
            row.get(0)
        })
        .expect("counts");
    assert_eq!(rows, 2);
}

#[test]
fn analyze_text_names_the_image_s_own_provenance() {
    let output = run(&["analyze", CLEAN]);
    assert!(
        stderr(&output).contains(&format!(
            "diagnostics: provenance embedded commit {A}, clean, config res-default"
        )),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_second_commit_for_the_same_bytes_gets_its_own_warnings() {
    // Byte-identical rebuilds at A, then at B with --dirty: the dirty warning belongs to B (review of D10b).
    let dir = TempDir::new();
    let store = dir.store();
    let first = run(&[
        "analyze", PLAIN, "--record", "--store", &store, "--commit", A,
    ]);
    assert_eq!(first.status.code(), Some(0));
    let second = run(&[
        "analyze", PLAIN, "--record", "--store", &store, "--commit", B, "--dirty",
    ]);
    assert_eq!(second.status.code(), Some(0));
    assert!(
        stderr(&second).contains(&format!("provenance REVIEW for commit {B}")),
        "{}",
        stderr(&second)
    );
}
