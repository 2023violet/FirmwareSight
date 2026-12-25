//! ADR-0049 through the shipped binary: the LTO partitions split by source file, from the GCC builds in
//! `fixtures/elf/sources`, in `analyze` and `diff`, over one pair and a stored base.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use firmwaresight_report::schema_check;
use serde_json::{Value, json};

const TITLE: &str = "Source files in LTO partitions (DWARF)";
const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// An ELF and its MAP.
type Build = [&'static str; 2];
const ONE: Build = [
    "fixtures/elf/sources/one/firmware.elf",
    "fixtures/elf/sources/one/firmware.map",
];
/// The same program built in another directory.
const TWO: Build = [
    "fixtures/elf/sources/two/firmware.elf",
    "fixtures/elf/sources/two/firmware.map",
];
/// More code in `filter_apply`, which is inlined into `control_step`.
const EDITED: Build = [
    "fixtures/elf/sources/edited/firmware.elf",
    "fixtures/elf/sources/edited/firmware.map",
];
/// The program with ROM at address 0, where the DWARF of a function the linker discarded lies over live code.
const ZERO: Build = [
    "fixtures/elf/sources/zero/firmware.elf",
    "fixtures/elf/sources/zero/firmware.map",
];
/// LTO partitions without `-g`.
const NO_DWARF: Build = [
    "fixtures/elf/lto/partial/firmware.elf",
    "fixtures/elf/lto/partial/firmware.map",
];
/// A MAP without partitions.
const NO_LTO: Build = [
    "fixtures/elf/lto/nolto/firmware.elf",
    "fixtures/elf/lto/nolto/firmware.map",
];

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
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("UTF-8")
}

fn analyze(build: Build, extra: &[&str]) -> Output {
    let mut args = vec!["analyze", build[0]];
    if !build[1].is_empty() {
        args.extend(["--map", build[1]]);
    }
    args.extend(extra);
    run(&args)
}

fn diff(base: Build, target: Build, extra: &[&str]) -> Output {
    let mut args = vec!["diff", base[0], target[0]];
    for (flag, map) in [("--old-map", base[1]), ("--new-map", target[1])] {
        if !map.is_empty() {
            args.extend([flag, map]);
        }
    }
    args.extend(extra);
    run(&args)
}

/// The `sources` object of a valid `diff:2` document; `Null` when the key is absent.
fn sources(base: Build, target: Build) -> Value {
    let document: Value =
        serde_json::from_slice(&diff(base, target, &["--json"]).stdout).expect("one document");
    let schema = std::fs::read_to_string(repo_root().join("schemas/diff.schema.json"))
        .expect("the schema is committed");
    let failures = schema_check::validate(&serde_json::from_str(&schema).expect("JSON"), &document);
    assert!(failures.is_empty(), "{failures:?}");
    document.get("sources").cloned().unwrap_or(Value::Null)
}

/// The rows of a source block: Flash bytes, RAM bytes and the name.
fn rows(block: &str) -> Vec<(i64, i64, String)> {
    let start = block.find(TITLE).expect("the block is there");
    block[start..]
        .lines()
        .skip(2)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| {
            let (flash, rest) = line.trim_start().split_once(" bytes")?;
            let (ram, name) = rest.trim_start().split_once(" bytes")?;
            Some((
                flash.parse().ok()?,
                ram.parse().ok()?,
                name.trim_start().to_owned(),
            ))
        })
        .collect()
}

fn row(flash: i64, ram: i64, name: &str) -> (i64, i64, String) {
    (flash, ram, name.to_owned())
}

#[test]
fn each_byte_counts_for_the_file_it_was_written_in() {
    let output = text(&analyze(ONE, &["--objects"]).stdout);
    let split = rows(&output);
    // filter.c: `filter_apply` exists only as code inlined into `control_step` of loop.c (28 bytes), and its
    // table (20). loop.c: the rest of `control_step`, the merged function (40), a constant (4), a static
    // local (4 bytes RAM). frames.c: `ring_mix` from ring.h is inside its 84-byte function; its twin of the
    // merged function shows nothing. The string literal has no file.
    assert_eq!(
        split,
        [
            row(92, 48, "telemetry/frames.c"),
            row(84, 4, "control/loop.c"),
            row(48, 0, "control/filter.c"),
            row(9, 0, "not attributed"),
        ]
    );
    // They add up to the partition row of the object table, which stays as it was.
    let partitions = output
        .lines()
        .find(|line| line.ends_with("  LTO partitions"))
        .expect("the object table folds the partitions");
    let flash: i64 = split.iter().map(|row| row.0).sum();
    let ram: i64 = split.iter().map(|row| row.1).sum();
    assert!(
        partitions
            .trim_start()
            .starts_with(&format!("{flash} bytes")),
        "{partitions}"
    );
    assert!(
        partitions.contains(&format!(" {ram} bytes")),
        "{partitions}"
    );
    assert!(
        !output.contains("app/main.c"),
        "an object outside the partitions is not split"
    );
}

#[test]
fn another_build_directory_gives_the_same_names() {
    assert_eq!(
        rows(&text(&analyze(ONE, &[]).stdout)),
        rows(&text(&analyze(TWO, &[]).stdout))
    );
    let compared = sources(ONE, TWO);
    assert_eq!(compared["files"], json!([]));
    assert_eq!(compared["unchangedFiles"], 3);
    let report = text(&diff(ONE, TWO, &[]).stdout);
    assert!(report.contains("No source file's bytes changed."));
    for word in ["/work", "/home", "ci/two"] {
        assert!(!report.contains(word), "{word}");
    }
}

#[test]
fn a_change_counts_for_the_file_that_was_edited() {
    let compared = sources(ONE, EDITED);
    assert_eq!(compared["classification"], "derived");
    let files = compared["files"].as_array().expect("files");
    // The edit is in filter.c; the function that grew is `control_step` of loop.c.
    assert_eq!(files[0]["name"], "control/filter.c");
    assert_eq!(files[0]["base"]["nonvolatile"], 48);
    assert_eq!(
        files[0]["delta"],
        json!({"nonvolatile": 26, "runtimeRam": 0})
    );
    assert_eq!(files[1]["name"], "control/loop.c");
    assert_eq!(files[1]["delta"]["nonvolatile"], 2);
    assert_eq!(files.len(), 2);
    assert_eq!(compared["unchangedFiles"], 1);
    let total =
        |side: &str, part: &str| compared[side][part]["nonvolatile"].as_i64().expect("known");
    assert_eq!(
        26 + 2 + total("target", "unattributed") - total("base", "unattributed"),
        total("target", "total") - total("base", "total")
    );

    let report = text(&diff(ONE, EDITED, &[]).stdout);
    assert_eq!(
        rows(&report),
        [
            row(26, 0, "control/filter.c"),
            row(2, 0, "control/loop.c"),
            row(0, 0, "not attributed"),
            row(28, 0, "all LTO partitions"),
        ]
    );
}

#[test]
fn a_missing_input_is_named_and_nothing_is_compared() {
    let without = text(&analyze(NO_DWARF, &[]).stdout);
    assert!(without.contains(TITLE));
    assert!(without.contains("not available: the image carries no DWARF"));

    // Without a MAP nothing says where the partitions are; the symbol names still say LTO was used.
    let no_map = analyze([ONE[0], ""], &[]);
    assert!(!text(&no_map.stdout).contains(TITLE));
    assert!(text(&no_map.stderr).contains("diagnostics: sources not available (no linker MAP"));

    for (base, state, reason) in [
        (NO_DWARF, "unavailable", "build it with -g"),
        (NO_LTO, "no_partitions", "lists no LTO partition"),
        ([ONE[0], ""], "no_partitions", "no linker MAP was given"),
    ] {
        let compared = sources(base, EDITED);
        assert_eq!(compared["base"]["state"], state);
        assert!(
            compared["base"]["reason"]
                .as_str()
                .is_some_and(|text| text.contains(reason)),
            "{compared}"
        );
        assert!(compared["base"]["total"].is_null(), "unknown, never 0");
        assert_eq!(compared["target"]["state"], "available");
        assert_eq!(compared["files"], json!([]));
        let report = text(&diff(base, EDITED, &[]).stdout);
        assert!(report.contains(TITLE) && !report.contains("control/filter.c"));
    }
}

#[test]
fn a_build_without_partitions_says_nothing() {
    let analyzed = analyze(NO_LTO, &["--objects"]);
    assert!(!text(&analyzed.stdout).contains("Source files"));
    assert!(!text(&analyzed.stderr).contains("sources"));
    assert!(sources(NO_LTO, NO_LTO_OTHER).is_null());
    let compared = diff(NO_LTO, NO_LTO_OTHER, &[]);
    assert!(!text(&compared.stdout).contains("Source files"));
    assert!(!text(&compared.stderr).contains("sources"));
}

/// Another build without partitions.
const NO_LTO_OTHER: Build = [
    "fixtures/elf/reserve/v1/firmware.elf",
    "fixtures/elf/reserve/v1/firmware.map",
];

/// A directory of this test's own, removed when it is done.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("sources-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("cargo's temporary directory is writable");
        Self(path)
    }

    fn path(&self, file: &str) -> String {
        self.0.join(file).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_markdown_and_html_reports_carry_the_same_rows() {
    let scratch = Scratch::new("exports");
    let (markdown, html) = (scratch.path("diff.md"), scratch.path("diff.html"));
    diff(ONE, EDITED, &["--markdown", &markdown, "--html", &html]);
    let markdown = std::fs::read_to_string(markdown).expect("written");
    assert!(markdown.contains("## Source files in LTO partitions (DWARF)"));
    assert!(
        markdown.contains(
            "| `control/filter.c` | 48 bytes → 74 bytes | +26 bytes | 0 bytes → 0 bytes | 0 bytes |"
        ),
        "{markdown}"
    );
    assert!(markdown.contains("| all LTO partitions | | +28 bytes | | 0 bytes |"));
    let html = std::fs::read_to_string(html).expect("written");
    assert!(html.contains("<h2>Source files in LTO partitions</h2>"));
    assert!(html.contains(
        "<td class=\"mono\">control/filter.c</td><td class=\"num\">48 bytes → 74 bytes</td>\
         <td class=\"num\">+26 bytes</td>"
    ));
}

#[test]
fn a_stored_base_says_why_it_has_no_split() {
    let scratch = Scratch::new("store");
    let store = scratch.path("store.sqlite");
    let project = scratch.0.join("proj");
    std::fs::create_dir_all(&project).expect("project directory");
    std::fs::write(
        project.join("firmwaresight.toml"),
        "schema_version = 1\n[project]\nname = \"sources\"\n[artifacts]\nrequired = [\"elf\"]\n\
         [[images]]\nname = \"app\"\nelf = \"firmware.elf\"\nmap = \"firmware.map\"\n",
    )
    .expect("config");
    let project = project.to_string_lossy();
    let set = ["--images", "--project", &*project, "--root"];
    let mut record = vec!["analyze"];
    record.extend(set);
    record.extend([
        "fixtures/elf/sources/one",
        "--record",
        "--store",
        &store,
        "--commit",
        COMMIT,
    ]);
    let analyzed = text(&run(&record).stdout);
    assert!(analyzed.contains("control/filter.c"), "{analyzed}");

    let compare = |base: &[&str]| {
        let mut args = vec!["diff"];
        args.extend(set);
        args.push("fixtures/elf/sources/edited");
        args.extend(base);
        args.push("--json");
        let document: Value = serde_json::from_slice(&run(&args).stdout).expect("one document");
        document["images"][0]["document"]["sources"].clone()
    };
    let stored = compare(&[
        "--base-from-store",
        "--base-commit",
        COMMIT,
        "--store",
        &store,
    ]);
    assert_eq!(stored["base"]["state"], "unavailable");
    assert_eq!(
        stored["base"]["reason"],
        "a stored build keeps no DWARF facts"
    );
    assert_eq!(stored["files"], json!([]));
    let files = compare(&["--base-root", "fixtures/elf/sources/one"]);
    assert_eq!(files["files"][0]["name"], "control/filter.c");
}

#[test]
fn a_discarded_function_claims_no_bytes_of_the_partitions() {
    let output = text(&analyze(ZERO, &[]).stdout);
    let block = &output[output.find(TITLE).expect("the block")..];
    let rows = rows(block);
    assert!(
        rows.iter().all(|(_, _, name)| !name.contains("hal.c")),
        "{rows:?}"
    );
    assert_eq!(rows[0], row(92, 48, "telemetry/frames.c"));
    assert_eq!(rows[1], row(80, 4, "control/loop.c"));
}
