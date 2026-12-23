//! ADR-0048 through the shipped binary: RAM the linker script reserved, from the GNU ld builds in
//! `fixtures/elf/reserve`, in `analyze` and `diff`, over one pair, an image set and a stored base.

use std::path::{Path, PathBuf};
use std::process::Command;

use firmwaresight_report::schema_check;
use serde_json::{Value, json};

const V1: [&str; 2] = [
    "fixtures/elf/reserve/v1/firmware.elf",
    "fixtures/elf/reserve/v1/firmware.map",
];
const V2: [&str; 2] = [
    "fixtures/elf/reserve/v2/firmware.elf",
    "fixtures/elf/reserve/v2/firmware.map",
];
/// The v1 program linked without a reservation.
const NONE: [&str; 2] = [
    "fixtures/elf/reserve/none/firmware.elf",
    "fixtures/elf/reserve/none/firmware.map",
];
const ARMLINK: [&str; 2] = [
    "fixtures/elf/d4-armlink/base/firmware.axf",
    "fixtures/elf/d4-armlink/base/firmware.map",
];
const LABEL: &str = "reserved by the linker script";
const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("apps/cli lives at <root>/apps/cli")
        .to_path_buf()
}

/// stdout of a run that must succeed.
fn run(args: &[&str]) -> String {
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
    String::from_utf8(output.stdout).expect("UTF-8")
}

fn diff(base: [&str; 2], target: [&str; 2], extra: &[&str]) -> String {
    let mut args = vec!["diff", base[0], target[0]];
    if !base[1].is_empty() {
        args.extend(["--old-map", base[1]]);
    }
    if !target[1].is_empty() {
        args.extend(["--new-map", target[1]]);
    }
    args.extend(extra);
    run(&args)
}

fn line(text: &str) -> Option<&str> {
    text.lines()
        .find(|line| line.contains(LABEL))
        .map(str::trim)
}

fn reserve(document: &str) -> Value {
    let document: Value = serde_json::from_str(document).expect("one JSON document");
    let schema = std::fs::read_to_string(repo_root().join("schemas/diff.schema.json"))
        .expect("the schema is committed");
    let failures = schema_check::validate(&serde_json::from_str(&schema).expect("JSON"), &document);
    assert!(failures.is_empty(), "{failures:?}");
    document["memory"]["scriptReserve"].clone()
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "fwsight-reserve-cli-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Self(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn analyze_shows_the_reserve_under_runtime_ram_and_keeps_the_total() {
    let text = run(&["analyze", V1[0], "--map", V1[1]]);
    assert!(
        text.contains(
            "  Runtime RAM:              1992 bytes [observed]\n    \
             reserved by the linker script: 1539 bytes [derived], ._user_heap_stack\n"
        ),
        "{text}"
    );
    // The two sections that only look alike are not named: a C array and space from an assembly file.
    assert_eq!(text.matches(LABEL).count(), 1);

    for args in [
        vec!["analyze", NONE[0], "--map", NONE[1]],
        vec!["analyze", ARMLINK[0], "--map", ARMLINK[1]],
        vec!["analyze", V1[0]],
    ] {
        assert_eq!(line(&run(&args)), None, "{args:?}");
    }
    // The analysis document is what a release bundle carries: it does not change (ADR-0048 D5).
    assert!(!run(&["analyze", V1[0], "--map", V1[1], "--json"]).contains("eserve"));
}

#[test]
fn a_comparison_shows_growth_that_is_not_the_reserve() {
    let text = diff(V1, V2, &[]);
    assert!(
        text.contains(
            "  Runtime RAM:              1992 bytes → 2248 bytes   delta +256 [exact]\n    \
             reserved by the linker script: 1539 bytes → 1539 bytes   delta 0 [derived]\n"
        ),
        "{text}"
    );
    let side = json!({
        "state": "reserved",
        "bytes": 1539,
        "sections": [{ "name": "._user_heap_stack", "bytes": 1539 }]
    });
    assert_eq!(
        reserve(&diff(V1, V2, &["--json"])),
        json!({ "classification": "derived", "base": side, "target": side, "delta": 0 })
    );
}

#[test]
fn a_side_without_a_reserve_says_why_and_gives_no_change() {
    for (base, state, words) in [
        (
            NONE,
            "none_found",
            "none found → 1539 bytes   delta — [derived]",
        ),
        (
            [V1[0], ""],
            "unknown",
            "unknown → 1539 bytes   delta — [derived] (base: no linker MAP)",
        ),
        (
            ARMLINK,
            "unknown",
            "unknown → 1539 bytes   delta — [derived] (base: the MAP is not from GNU ld)",
        ),
    ] {
        let text = diff(base, V2, &[]);
        assert_eq!(line(&text), Some(format!("{LABEL}: {words}").as_str()));
        let document = reserve(&diff(base, V2, &["--json"]));
        assert_eq!(document["base"]["state"], state);
        assert_eq!(document["base"]["bytes"], Value::Null);
        assert_eq!(document["base"]["reason"].is_string(), state == "unknown");
        assert_eq!(document["delta"], Value::Null);
    }
}

#[test]
fn without_a_reserve_on_either_side_nothing_is_added() {
    let base = [
        "fixtures/elf/m2-objects/base/firmware.elf",
        "fixtures/elf/m2-objects/base/firmware.map",
    ];
    let target = [
        "fixtures/elf/m2-objects/target/firmware.elf",
        "fixtures/elf/m2-objects/target/firmware.map",
    ];
    assert_eq!(line(&diff(base, target, &[])), None);
    let document = diff(base, target, &["--json"]);
    assert_eq!(reserve(&document), Value::Null);
    assert!(!document.contains("scriptReserve"), "absent, not null");
}

#[test]
fn the_markdown_exports_carry_it_too() {
    let scratch = Scratch::new("markdown");
    let (analysis, comparison) = (scratch.path("a.md"), scratch.path("d.md"));
    run(&["analyze", V1[0], "--map", V1[1], "--markdown", &analysis]);
    diff(V1, V2, &["--markdown", &comparison]);
    let read = |path: &str| std::fs::read_to_string(path).expect("written");
    assert!(
        read(&analysis).contains(
            "| Runtime RAM reserved by the linker script | 1539 bytes (derived), .\\_user\\_heap\\_stack |\n"
        ),
        "{}",
        read(&analysis)
    );
    assert!(
        read(&comparison).contains(
            "| Runtime RAM reserved by the linker script | 1539 bytes | 1539 bytes | 0 bytes | derived |\n"
        ),
        "{}",
        read(&comparison)
    );
}

#[test]
fn a_stored_base_gives_the_same_line_as_its_files() {
    let scratch = Scratch::new("store");
    let store = scratch.path("store.sqlite");
    std::fs::create_dir_all(scratch.0.join("proj")).expect("project dir");
    std::fs::write(
        scratch.0.join("proj/firmwaresight.toml"),
        "schema_version = 1\n[project]\nname = \"reserve\"\n[artifacts]\nrequired = [\"elf\"]\n\
         [[images]]\nname = \"app\"\nelf = \"firmware.elf\"\nmap = \"firmware.map\"\n",
    )
    .expect("config");
    let (project, base, target) = (
        scratch.path("proj"),
        repo_root().join("fixtures/elf/reserve/v1"),
        repo_root().join("fixtures/elf/reserve/v2"),
    );
    let (base, target) = (base.to_string_lossy(), target.to_string_lossy());
    let set = ["--images", "--project", &project, "--root"];

    let mut record = vec!["analyze"];
    record.extend(set);
    record.extend([&*base, "--record", "--store", &store, "--commit", COMMIT]);
    let analyzed = run(&record);
    assert!(
        line(&analyzed)
            .is_some_and(|line| line.ends_with("1539 bytes [derived], ._user_heap_stack")),
        "{analyzed}"
    );

    let compare = |base: &[&str], json: bool| {
        let mut args = vec!["diff"];
        args.extend(set);
        args.push(&target);
        args.extend(base);
        if json {
            args.push("--json");
        }
        run(&args)
    };
    let from_files = ["--base-root", &*base];
    let from_store = [
        "--base-from-store",
        "--base-commit",
        COMMIT,
        "--store",
        &store,
    ];
    let expected = "reserved by the linker script: 1539 bytes → 1539 bytes   delta 0 [derived]";
    assert_eq!(line(&compare(&from_files, false)), Some(expected));
    assert_eq!(line(&compare(&from_store, false)), Some(expected));

    let of = |document: String| {
        let document: Value = serde_json::from_str(&document).expect("JSON");
        document["images"][0]["document"]["memory"]["scriptReserve"].clone()
    };
    let files = of(compare(&from_files, true));
    assert_eq!(files["delta"], 0);
    assert_eq!(files, of(compare(&from_store, true)));
}
