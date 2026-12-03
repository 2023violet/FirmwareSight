//! `--images` (ADR-0045) through the shipped binary: every row status, the exit-code order, the portable
//! document validated end to end, recording with names, and no host path in any output.
//!
//! Each test builds its own project and build trees under the system temp directory from the committed
//! fixtures, and every test that records names its own store, so nothing here touches a real user's store.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use firmwaresight_report::schemas;
use serde_json::Value;

static NEXT: AtomicUsize = AtomicUsize::new(0);

const A: &str = "a10b5e0000000000000000000000000000000001";
const B: &str = "b20c6f0000000000000000000000000000000002";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("apps/cli lives at <root>/apps/cli")
        .to_path_buf()
}

fn fixture(relative: &str) -> PathBuf {
    repo_root().join("fixtures/elf").join(relative)
}

/// A project directory, a target tree and a base tree.
struct Tree {
    dir: PathBuf,
}

impl Tree {
    fn new(config_images: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "fwsight-images-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("proj")).expect("project dir");
        std::fs::write(
            dir.join("proj/firmwaresight.toml"),
            format!(
                "schema_version = 1\n[project]\nname = \"multi\"\n[artifacts]\nrequired = [\"elf\"]\n{config_images}"
            ),
        )
        .expect("config");
        Self { dir }
    }

    fn project(&self) -> String {
        self.path("proj")
    }

    fn path(&self, relative: &str) -> String {
        self.dir.join(relative).to_string_lossy().into_owned()
    }

    /// Copy a committed fixture to `<tree>/<side>/<relative>`.
    fn place(&self, side: &str, relative: &str, from: &str) {
        let to = self.dir.join(side).join(relative);
        std::fs::create_dir_all(to.parent().expect("parent")).expect("dirs");
        std::fs::copy(fixture(from), &to).expect("copy");
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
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

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("stdout is one JSON document")
}

fn statuses(doc: &Value) -> Vec<(String, String)> {
    doc["images"]
        .as_array()
        .expect("images")
        .iter()
        .map(|row| {
            (
                row["name"].as_str().expect("name").to_owned(),
                row["status"].as_str().expect("status").to_owned(),
            )
        })
        .collect()
}

/// Four entries: one changed, one new, one untouched, one never built.
const FOUR: &str = "[[images]]\nname = \"res-default\"\nelf = \"build/res/firmware.elf\"\n\
                    [[images]]\nname = \"fresh-image\"\nelf = \"build/new/firmware.elf\"\n\
                    [[images]]\nname = \"boot\"\nelf = \"build/boot/firmware.elf\"\n\
                    [[images]]\nname = \"ghost\"\nelf = \"build/ghost/firmware.elf\"\n";

fn four() -> Tree {
    let tree = Tree::new(FOUR);
    tree.place(
        "target",
        "build/res/firmware.elf",
        "provenance/clean/firmware.elf",
    );
    tree.place(
        "target",
        "build/new/firmware.elf",
        "lto/partial/firmware.elf",
    );
    tree.place(
        "target",
        "build/boot/firmware.elf",
        "lto/nolto/firmware.elf",
    );
    tree.place(
        "base",
        "build/res/firmware.elf",
        "provenance/dirty/firmware.elf",
    );
    tree.place("base", "build/boot/firmware.elf", "lto/nolto/firmware.elf");
    tree
}

#[test]
fn diff_reports_every_status_in_config_order_and_an_unbuilt_image_exits_three() {
    let tree = four();
    let output = run(&[
        "diff",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--base-root",
        &tree.path("base"),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let doc = json(&output);
    assert_eq!(
        statuses(&doc),
        [
            ("res-default".to_owned(), "ok".to_owned()),
            ("fresh-image".to_owned(), "noBaseline".to_owned()),
            ("boot".to_owned(), "unchanged".to_owned()),
            ("ghost".to_owned(), "missing".to_owned()),
        ]
    );
    // The envelope and every embedded document satisfy their contracts (ADR-0045 D6).
    let failures = schemas::validate_images(&doc);
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(doc["images"][0]["document"]["schemaVersion"], 2);
    assert_eq!(doc["images"][1]["analysis"]["schemaVersion"], 1);
}

#[test]
fn without_the_unbuilt_image_the_same_run_exits_zero() {
    let tree = four();
    let output = run(&[
        "diff",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--base-root",
        &tree.path("base"),
        "--image",
        "res-default",
        "--image",
        "fresh-image",
        "--image",
        "boot",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("3 image(s)"));
    assert!(!text.contains("ghost"));
    assert!(text.contains("== image res-default =="));
}

#[test]
fn analyze_judges_each_image_and_writes_the_portable_document() {
    let tree = four();
    let output = run(&[
        "analyze",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(3));
    let doc = json(&output);
    assert_eq!(doc["verb"], "analyze");
    assert_eq!(statuses(&doc)[3].1, "missing");
    let failures = schemas::validate_images(&doc);
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(
        doc["images"][0]["document"]["schema"],
        "urn:firmwaresight:schema:analysis:1"
    );
}

#[test]
fn a_stale_base_exits_seven_only_when_asked_and_an_unbuilt_image_outranks_it() {
    // The base of `res-default` was built from B; the caller expects A.
    let images = "[[images]]\nname = \"res-default\"\nelf = \"build/res/firmware.elf\"\n";
    let tree = Tree::new(images);
    tree.place(
        "target",
        "build/res/firmware.elf",
        "provenance/clean/firmware.elf",
    );
    tree.place(
        "base",
        "build/res/firmware.elf",
        "provenance/other/firmware.elf",
    );
    let args = |extra: &[&'static str]| {
        let mut all = vec![
            "diff".to_owned(),
            "--images".to_owned(),
            "--project".to_owned(),
            tree.project(),
            "--root".to_owned(),
            tree.path("target"),
            "--base-root".to_owned(),
            tree.path("base"),
            "--base-commit".to_owned(),
            A.to_owned(),
        ];
        all.extend(extra.iter().map(|s| (*s).to_owned()));
        all
    };
    let refs = |all: &[String]| run(&all.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(refs(&args(&[])).status.code(), Some(0));
    let asked = refs(&args(&["--require-fresh-baseline"]));
    assert_eq!(asked.status.code(), Some(7), "{}", stderr(&asked));
    assert!(stdout(&asked).contains("base STALE"));

    std::fs::write(
        tree.dir.join("proj/firmwaresight.toml"),
        format!(
            "schema_version = 1\n[project]\nname = \"multi\"\n[artifacts]\nrequired = [\"elf\"]\n{images}\
             [[images]]\nname = \"ghost\"\nelf = \"build/ghost.elf\"\n"
        ),
    )
    .expect("config");
    assert_eq!(
        refs(&args(&["--require-fresh-baseline"])).status.code(),
        Some(3),
        "an image never judged outranks a stale base (ADR-0045 D7)"
    );
}

#[test]
fn an_image_in_another_configuration_s_slot_is_a_mismatch_and_a_stale_base() {
    // The clean fixture says `config=res-default`; here it sits where `res-g` belongs, on both sides.
    let images = "[[images]]\nname = \"res-g\"\nelf = \"build/g/firmware.elf\"\n";
    let tree = Tree::new(images);
    tree.place(
        "target",
        "build/g/firmware.elf",
        "provenance/clean/firmware.elf",
    );
    tree.place(
        "base",
        "build/g/firmware.elf",
        "provenance/dirty/firmware.elf",
    );
    // The dirty fixture names no configuration, so only the target mismatches.
    let output = run(&[
        "diff",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--base-root",
        &tree.path("base"),
        "--json",
    ]);
    let doc = json(&output);
    assert_eq!(doc["images"][0]["status"], "configMismatch");
    assert!(
        doc["images"][0]["reason"]
            .as_str()
            .expect("reason")
            .starts_with("target: ")
    );
    assert!(schemas::validate_images(&doc).is_empty());

    // Swapped, the mismatched image is the base: STALE, so exit 7 under --require-fresh-baseline.
    let swapped = Tree::new(images);
    swapped.place(
        "target",
        "build/g/firmware.elf",
        "provenance/dirty/firmware.elf",
    );
    swapped.place(
        "base",
        "build/g/firmware.elf",
        "provenance/clean/firmware.elf",
    );
    let output = run(&[
        "diff",
        "--images",
        "--project",
        &swapped.project(),
        "--root",
        &swapped.path("target"),
        "--base-root",
        &swapped.path("base"),
        "--base-commit",
        A,
        "--require-fresh-baseline",
    ]);
    assert_eq!(output.status.code(), Some(7), "{}", stderr(&output));
}

#[test]
fn recording_with_a_commit_stores_each_image_under_its_name() {
    // Two different images of one commit with the same file name: unnamed they would be indistinguishable
    // (ADR-0044 D3); declared through `[[images]]` each has its name (ADR-0045 D5).
    let images = "[[images]]\nname = \"nolto\"\nelf = \"build/a/firmware.elf\"\n\
                  [[images]]\nname = \"partial\"\nelf = \"build/b/firmware.elf\"\n";
    let tree = Tree::new(images);
    tree.place("target", "build/a/firmware.elf", "lto/nolto/firmware.elf");
    tree.place("target", "build/b/firmware.elf", "lto/partial/firmware.elf");
    tree.place("base", "build/a/firmware.elf", "lto/nolto/firmware.elf");
    tree.place("base", "build/b/firmware.elf", "lto/partial/firmware.elf");
    let store = tree.path("store.sqlite");
    let recorded = run(&[
        "analyze",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--record",
        "--store",
        &store,
        "--commit",
        A,
    ]);
    assert_eq!(recorded.status.code(), Some(0), "{}", stderr(&recorded));
    assert!(!stderr(&recorded).contains("CONFIG INDISTINGUISHABLE"));
    // Each image says it was recorded, so after a store failure the earlier ones are known (ADR-0045 D7).
    for name in ["nolto", "partial"] {
        let line = format!("diagnostics: image {name}: recorded");
        assert!(stderr(&recorded).contains(&line), "{line} missing");
    }

    let db = firmwaresight_storage::Database::open(Path::new(&store)).expect("opens");
    let mut names: Vec<String> = db
        .connection()
        .prepare("SELECT config_name FROM build_provenance WHERE source = 'declared-at-build' ORDER BY config_name")
        .expect("prepares")
        .query_map([], |row| row.get(0))
        .expect("queries")
        .collect::<Result<_, _>>()
        .expect("reads");
    names.dedup();
    assert_eq!(names, ["nolto", "partial"]);
    drop(db);

    // The base images are the same bytes as the target, so every row is `unchanged`; each side is FRESH
    // against A under its own name.
    let doc = json(&run(&[
        "diff",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--base-root",
        &tree.path("base"),
        "--store",
        &store,
        "--base-commit",
        A,
        "--target-commit",
        B,
        "--json",
    ]));
    assert_eq!(statuses(&doc)[0].1, "unchanged");
    // An `unchanged` row has no diff document, so it carries the verdicts itself.
    assert_eq!(doc["images"][0]["freshness"]["base"]["verdict"], "fresh");
    assert_eq!(doc["images"][0]["freshness"]["target"]["verdict"], "stale");
    assert!(
        schemas::validate_images(&doc).is_empty(),
        "{:?}",
        schemas::validate_images(&doc)
    );
    let out = run(&[
        "diff",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--base-root",
        &tree.path("base"),
        "--store",
        &store,
        "--base-commit",
        A,
    ]);
    assert!(stdout(&out).contains("base FRESH"), "{}", stdout(&out));
}

#[test]
fn recording_without_a_commit_says_the_name_was_not_stored() {
    let tree = four();
    let store = tree.path("store.sqlite");
    let output = run(&[
        "analyze",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--image",
        "boot",
        "--record",
        "--store",
        &store,
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stderr(&output).contains("image boot: no --commit was given"));
}

#[test]
fn the_summary_and_markdown_are_one_file_each() {
    let tree = four();
    let summary = tree.path("summary.md");
    let markdown = tree.path("report.md");
    let output = run(&[
        "diff",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--base-root",
        &tree.path("base"),
        "--image",
        "res-default",
        "--image",
        "boot",
        "--summary-md",
        &summary,
        "--markdown",
        &markdown,
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let summary = std::fs::read_to_string(&summary).expect("summary written");
    assert!(summary.starts_with("<!-- firmwaresight-summary -->"));
    assert!(summary.contains("| `res-default` | ok |"));
    assert!(summary.contains("| `boot` | unchanged |"));
    assert!(summary.contains("#### `res-default`"));
    let markdown = std::fs::read_to_string(&markdown).expect("markdown written");
    assert!(markdown.contains("## Image `res-default`"));
}

#[test]
fn usage_errors_are_refused_before_any_work() {
    let tree = four();
    let empty = Tree::new("");
    for (args, why) in [
        (
            vec!["diff", "--images", "--project", &tree.project()],
            "--images needs --base-root",
        ),
        (
            vec!["diff", "a.elf", "b.elf", "--images", "--base-root", "x"],
            "--images with paths",
        ),
        (
            vec![
                "analyze",
                "--images",
                "--project",
                &tree.project(),
                "--svg",
                "x.svg",
            ],
            "--images with a visual export",
        ),
        (
            vec![
                "analyze",
                "--images",
                "--project",
                &tree.project(),
                "--image",
                "nope",
            ],
            "an undeclared --image",
        ),
        (
            vec!["analyze", "--images", "--project", &empty.project()],
            "a config with no [[images]]",
        ),
        (
            vec!["analyze", "--root", "x", "a.elf"],
            "--root without --images",
        ),
        (
            vec![
                "diff",
                "--images",
                "--project",
                &tree.project(),
                "--base-from-store",
            ],
            "--base-from-store without --base-commit",
        ),
        (
            vec![
                "diff",
                "--images",
                "--project",
                &tree.project(),
                "--base-from-store",
                "--base-commit",
                A,
                "--base-root",
                "x",
            ],
            "--base-from-store with --base-root",
        ),
        (
            vec![
                "diff",
                "a.elf",
                "b.elf",
                "--base-from-store",
                "--base-commit",
                A,
            ],
            "--base-from-store without --images",
        ),
    ] {
        assert_eq!(run(&args).status.code(), Some(2), "{why}");
    }
}

/// Two images of one commit with one file name: `nolto` and `partial`.
const TWO: &str = "[[images]]\nname = \"nolto\"\nelf = \"build/a/firmware.elf\"\n\
                   [[images]]\nname = \"partial\"\nelf = \"build/b/firmware.elf\"\n";

/// `analyze --images --record --commit` over `side` of `tree` into `store`.
fn record_set(tree: &Tree, side: &str, store: &str, commit: &str) {
    let recorded = run(&[
        "analyze",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path(side),
        "--record",
        "--store",
        store,
        "--commit",
        commit,
    ]);
    assert_eq!(recorded.status.code(), Some(0), "{}", stderr(&recorded));
}

fn diff_from_store(tree: &Tree, store: &str, extra: &[&str]) -> Output {
    let mut args = vec![
        "diff".to_owned(),
        "--images".to_owned(),
        "--project".to_owned(),
        tree.project(),
        "--root".to_owned(),
        tree.path("target"),
        "--base-from-store".to_owned(),
        "--base-commit".to_owned(),
        A.to_owned(),
        "--store".to_owned(),
        store.to_owned(),
    ];
    args.extend(extra.iter().map(|arg| (*arg).to_owned()));
    run(&args.iter().map(String::as_str).collect::<Vec<_>>())
}

#[test]
fn a_stored_base_is_the_build_of_the_commit_named_like_the_image() {
    let tree = Tree::new(TWO);
    tree.place("base", "build/a/firmware.elf", "lto/nolto/firmware.elf");
    tree.place("base", "build/b/firmware.elf", "lto/partial/firmware.elf");
    tree.place("target", "build/a/firmware.elf", "lto/partial/firmware.elf");
    tree.place("target", "build/b/firmware.elf", "lto/partial/firmware.elf");
    let store = tree.path("store.sqlite");
    record_set(&tree, "base", &store, A);
    // The base tree is gone: the comparison reads the store only (ADR-0045 D8).
    std::fs::remove_dir_all(tree.dir.join("base")).expect("base tree removed");

    let output = diff_from_store(&tree, &store, &["--json", "--require-fresh-baseline"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let doc = json(&output);
    assert_eq!(
        statuses(&doc),
        [
            ("nolto".to_owned(), "ok".to_owned()),
            ("partial".to_owned(), "unchanged".to_owned()),
        ]
    );
    let failures = schemas::validate_images(&doc);
    assert!(failures.is_empty(), "{failures:?}");
    // The `nolto` row compares the stored nolto build, not the other image of the same commit.
    let base_sha = doc["images"][0]["document"]["base"]["artifact"]["sha256"].clone();
    let nolto = run(&[
        "analyze",
        "--json",
        &fixture("lto/nolto/firmware.elf").to_string_lossy(),
    ]);
    let nolto_doc = json(&nolto);
    assert_eq!(
        base_sha.as_str(),
        nolto_doc["artifact"]["sha256"].as_str(),
        "{}",
        doc["images"][0]["document"]["base"]
    );
    assert_eq!(doc["images"][1]["freshness"]["base"]["verdict"], "fresh");
    assert!(stderr(&output).contains("diagnostics: image nolto: base from the store"));
}

#[test]
fn stored_builds_that_cannot_be_told_apart_are_never_picked() {
    let tree = Tree::new(TWO);
    tree.place("target", "build/a/firmware.elf", "lto/partial/firmware.elf");
    tree.place("target", "build/b/firmware.elf", "lto/partial/firmware.elf");

    // Nothing stored for the commit: no base, and no verdict to report.
    let store = tree.path("empty.sqlite");
    let doc = json(&diff_from_store(&tree, &store, &["--json"]));
    assert_eq!(statuses(&doc)[0].1, "noBaseline");
    assert!(
        doc["images"][0]["reason"]
            .as_str()
            .expect("reason")
            .contains("holds no build of commit")
    );
    assert!(doc["images"][0]["freshness"]["base"].is_null());

    // Two different builds of the commit, both named `nolto`: INCONSISTENT, not compared.
    let store = tree.path("two.sqlite");
    tree.place("one", "build/a/firmware.elf", "lto/nolto/firmware.elf");
    tree.place("one", "build/b/firmware.elf", "lto/partial/firmware.elf");
    // Other bytes than any image of run one: the same bytes would be the same stored build, whose first
    // declared name is kept (ADR-0044 D4).
    tree.place("two", "build/a/firmware.elf", "lto/full/firmware.elf");
    tree.place("two", "build/b/firmware.elf", "lto/partial/firmware.elf");
    record_set(&tree, "one", &store, A);
    record_set(&tree, "two", &store, A);
    let output = diff_from_store(&tree, &store, &["--json", "--require-fresh-baseline"]);
    // INCONSISTENT is not STALE, so it passes; the row says why nothing was compared.
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let doc = json(&output);
    assert_eq!(statuses(&doc)[0].1, "noBaseline");
    assert_eq!(
        doc["images"][0]["freshness"]["base"]["verdict"],
        "inconsistent"
    );
    assert!(
        doc["images"][0]["reason"]
            .as_str()
            .expect("reason")
            .contains("does not pick one")
    );
    // The other image's stored builds agree, so it is compared.
    assert_eq!(statuses(&doc)[1].1, "unchanged");
    assert!(schemas::validate_images(&doc).is_empty());

    // A build of the commit recorded without a configuration name is not taken as any image's base.
    let store = tree.path("unnamed.sqlite");
    let recorded = run(&[
        "analyze",
        &fixture("lto/nolto/firmware.elf").to_string_lossy(),
        "--record",
        "--store",
        &store,
        "--commit",
        A,
    ]);
    assert_eq!(recorded.status.code(), Some(0), "{}", stderr(&recorded));
    let doc = json(&diff_from_store(&tree, &store, &["--json"]));
    assert_eq!(statuses(&doc)[0].1, "noBaseline");
    assert_eq!(
        doc["images"][0]["freshness"]["base"]["verdict"],
        "configIndistinguishable"
    );
    assert!(schemas::validate_images(&doc).is_empty());
}

#[test]
fn no_output_names_a_root_or_a_host_path() {
    let tree = four();
    for args in [
        vec![
            "diff",
            "--images",
            "--project",
            &tree.project(),
            "--root",
            &tree.path("target"),
            "--base-root",
            &tree.path("base"),
        ],
        vec![
            "diff",
            "--images",
            "--project",
            &tree.project(),
            "--root",
            &tree.path("target"),
            "--base-root",
            &tree.path("base"),
            "--json",
        ],
    ] {
        let output = run(&args);
        let all = format!("{}{}", stdout(&output), stderr(&output));
        let root = tree.dir.to_string_lossy();
        assert!(!all.contains(root.as_ref()), "a host path leaked");
        assert!(
            !all.contains(&root.replace('\\', "/")),
            "a host path leaked"
        );
    }
}

#[test]
fn project_doctor_lists_the_declared_images() {
    let tree = four();
    // Doctor checks under the project directory, where none of the four is built.
    let output = run(&["project", "doctor", &tree.project()]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(text.contains("Images declared: 4"));
    assert!(text.contains("  - res-default · firmware.elf not found"));
}

// ---- gate --images (ADR-0045 D4, slice D10c-2) ----

fn gate_args<'a>(tree: &'a Tree, project: &'a str, target: &'a str, base: &'a str) -> Vec<&'a str> {
    let _ = tree;
    vec![
        "gate",
        "--images",
        "--project",
        project,
        "--root",
        target,
        "--baseline-root",
        base,
    ]
}

#[test]
fn gate_judges_every_image_that_was_read_and_an_unbuilt_one_exits_three() {
    let tree = four();
    let (project, target, base) = (tree.project(), tree.path("target"), tree.path("base"));
    let junit = tree.path("gate.xml");
    let summary = tree.path("gate.md");
    let mut args = gate_args(&tree, &project, &target, &base);
    args.extend(["--json", "--junit", &junit, "--summary-md", &summary]);
    let output = run(&args);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let doc = json(&output);
    assert_eq!(doc["verb"], "gate");
    assert_eq!(
        statuses(&doc),
        [
            ("res-default".to_owned(), "ok".to_owned()),
            ("fresh-image".to_owned(), "noBaseline".to_owned()),
            ("boot".to_owned(), "unchanged".to_owned()),
            ("ghost".to_owned(), "missing".to_owned()),
        ]
    );
    let failures = schemas::validate_images(&doc);
    assert!(failures.is_empty(), "{failures:?}");
    // Every image that was read has its own Gate; the new one judged with growth unknown, the untouched
    // one against Core's zero.
    for index in 0..3 {
        assert!(doc["images"][index]["document"]["run_id"].is_string());
    }
    let growth = |index: usize| -> Value {
        doc["images"][index]["document"]["extensions"]["baseline_snapshot_id"].clone()
    };
    assert!(growth(1).is_null(), "a new image has no baseline");
    assert!(
        growth(2).is_string(),
        "an untouched image has its own bytes as baseline"
    );

    let xml = std::fs::read_to_string(&junit).expect("junit");
    assert_eq!(xml.matches("<testsuite ").count(), 4);
    assert!(xml.contains("name=\"FirmwareSight release Gate · ghost\""));
    assert_eq!(xml.matches("<error ").count(), 1);
    assert!(xml.contains(" errors=\"1\""));
    let md = std::fs::read_to_string(&summary).expect("summary");
    assert!(md.starts_with("<!-- firmwaresight-summary -->"));
    assert_eq!(md.matches("**Project-wide**").count(), 1);
    for text in [stdout(&output), xml, md] {
        assert!(!text.contains(&tree.path("")), "a host path leaked");
    }
}

#[test]
fn an_image_row_is_the_single_image_gate_document() {
    let tree = four();
    let (project, target, base) = (tree.project(), tree.path("target"), tree.path("base"));
    let mut args = gate_args(&tree, &project, &target, &base);
    args.extend(["--image", "res-default", "--json"]);
    let set = run(&args);
    let single = run(&[
        "gate",
        "--project",
        &project,
        "--artifact",
        &tree.path("target/build/res/firmware.elf"),
        "--baseline",
        &tree.path("base/build/res/firmware.elf"),
        "--json",
    ]);
    assert_eq!(set.status.code(), single.status.code());
    // Same engine, same policy, same shared Git observation: the same run id and the same document.
    assert_eq!(json(&set)["images"][0]["document"], json(&single));
}

#[test]
fn an_image_budget_judges_that_image_only_and_block_outranks_review() {
    // No Release Notes required, so only the budget can block; Git outside a repository reviews.
    let images = "[release]\nrequire_release_notes = false\n\
                  [[images]]\nname = \"tight\"\nelf = \"build/a/firmware.elf\"\nflash_budget = 16\n\
                  [[images]]\nname = \"loose\"\nelf = \"build/b/firmware.elf\"\n";
    let tree = Tree::new(images);
    tree.place("target", "build/a/firmware.elf", "lto/nolto/firmware.elf");
    tree.place("target", "build/b/firmware.elf", "lto/nolto/firmware.elf");
    let output = run(&[
        "gate",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(5), "{}", stderr(&output));
    let doc = json(&output);
    let verdict = |index: usize| {
        doc["images"][index]["document"]["extensions"]["overall_effective_severity"].clone()
    };
    assert_eq!(verdict(0), "BLOCK");
    assert_ne!(verdict(1), "BLOCK");
    let policy =
        |index: usize| doc["images"][index]["document"]["extensions"]["policy_sha256"].clone();
    assert_ne!(
        policy(0),
        policy(1),
        "each image carries the fingerprint of its own policy"
    );
}

#[test]
fn gate_usage_errors_exit_two_before_any_work() {
    let tree = four();
    let project = tree.project();
    for args in [
        vec![
            "gate",
            "--images",
            "--project",
            &project,
            "--artifact",
            "x.elf",
        ],
        vec![
            "gate",
            "--images",
            "--project",
            &project,
            "--attach",
            "x.bin",
        ],
        vec![
            "gate",
            "--images",
            "--project",
            &project,
            "--baseline",
            "x.elf",
        ],
        vec![
            "gate",
            "--project",
            &project,
            "--artifact",
            "x.elf",
            "--root",
            ".",
        ],
        vec!["gate", "--images", "--project", &project, "--image", "nope"],
    ] {
        let output = run(&args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}: {}",
            stderr(&output)
        );
        assert!(stdout(&output).is_empty() || stdout(&output).contains("ERR-CONFIG-7004"));
    }
}

#[test]
fn a_stored_base_has_no_dwarf_facts_and_a_file_base_does() {
    // ADR-0046 D11-1: the store keeps the snapshot, not the image's DWARF, so a stored base is not split.
    let tree = Tree::new(TWO);
    tree.place("base", "build/a/firmware.elf", "dwarf/nolto/firmware.elf");
    tree.place("base", "build/b/firmware.elf", "dwarf/partial/firmware.elf");
    tree.place(
        "target",
        "build/a/firmware.elf",
        "dwarf/partial/firmware.elf",
    );
    tree.place(
        "target",
        "build/b/firmware.elf",
        "dwarf/partial/firmware.elf",
    );
    let store = tree.path("store.sqlite");
    record_set(&tree, "base", &store, A);

    let stored = diff_from_store(&tree, &store, &["--json"]);
    assert_eq!(stored.status.code(), Some(0), "{}", stderr(&stored));
    let doc = json(&stored);
    let failures = schemas::validate_images(&doc);
    assert!(failures.is_empty(), "{failures:?}");
    let inlining = &doc["images"][0]["document"]["inlining"];
    assert_eq!(inlining["base"]["state"], "unavailable");
    assert_eq!(
        inlining["base"]["reason"],
        "a stored build keeps no DWARF facts"
    );
    assert_eq!(inlining["target"]["state"], "available");
    // D11-2: nor its layout.
    let layout = &doc["images"][0]["document"]["layout"];
    assert_eq!(layout["base"]["state"], "unavailable");
    assert_eq!(
        layout["base"]["reason"],
        "a stored build keeps no DWARF facts"
    );
    assert_eq!(layout["types"], serde_json::json!([]));
    // D11-3: nor its frames.
    let frames = &doc["images"][0]["document"]["frames"];
    assert_eq!(frames["base"]["state"], "unavailable");
    assert_eq!(
        frames["base"]["reason"],
        "a stored build keeps no DWARF facts"
    );
    assert_eq!(frames["functions"], serde_json::json!([]));

    let from_files = run(&[
        "diff",
        "--images",
        "--project",
        &tree.project(),
        "--root",
        &tree.path("target"),
        "--base-root",
        &tree.path("base"),
        "--json",
    ]);
    assert_eq!(from_files.status.code(), Some(0), "{}", stderr(&from_files));
    let doc = json(&from_files);
    assert_eq!(
        doc["images"][0]["document"]["inlining"]["base"]["state"],
        "available"
    );
    assert_eq!(
        doc["images"][0]["document"]["layout"]["base"]["state"],
        "available"
    );
    assert_eq!(
        doc["images"][0]["document"]["frames"]["base"]["state"],
        "available"
    );
}
