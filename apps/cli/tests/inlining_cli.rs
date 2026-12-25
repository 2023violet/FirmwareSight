//! ADR-0046 D11-1 through the shipped binary: each changed function's size change split into its own code and
//! the code inlined into it, read from the `-g` builds in `fixtures/elf/dwarf`. Those two builds compile one
//! source tree, without LTO and with partial LTO, so the split below is what LTO's inlining did.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use firmwaresight_report::schema_check;
use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("apps/cli lives at <root>/apps/cli")
        .to_path_buf()
}

const DWARF_NOLTO: &str = "fixtures/elf/dwarf/nolto/firmware.elf";
const DWARF_PARTIAL: &str = "fixtures/elf/dwarf/partial/firmware.elf";
/// The same sources built without `-g`.
const PLAIN_NOLTO: &str = "fixtures/elf/lto/nolto/firmware.elf";
const PLAIN_FULL: &str = "fixtures/elf/lto/full/firmware.elf";
const PLAIN_PARTIAL: &str = "fixtures/elf/lto/partial/firmware.elf";

fn run(args: &[&str]) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_fwsight"))
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("the fwsight binary is built for its own tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("one JSON document on stdout")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn validate(document: &Value) {
    let path = repo_root().join("schemas").join("diff.schema.json");
    let schema: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("schema")).expect("JSON");
    let failures = schema_check::validate(&schema, document);
    assert!(failures.is_empty(), "{failures:?}");
}

fn function<'a>(document: &'a Value, name: &str) -> &'a Value {
    document["inlining"]["functions"]
        .as_array()
        .expect("functions")
        .iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("no inlining row for {name}"))
}

#[test]
fn lto_s_cross_file_inlining_is_split_out_of_the_function_that_grew() {
    let document = json(&run(&["diff", DWARF_NOLTO, DWARF_PARTIAL, "--json"]));
    validate(&document);
    let inlining = &document["inlining"];
    assert_eq!(inlining["source"], "dwarf");
    assert_eq!(inlining["base"]["state"], "available");
    assert_eq!(inlining["target"]["state"], "available");

    // Partial LTO inlines `control_idle` (control.c) into `telemetry_flush` (telemetry.c): the function
    // grows, and more than all of the growth is the inlined code; its own code shrank.
    let flush = function(&document, "telemetry_flush");
    let (base, target) = (&flush["base"], &flush["target"]);
    let inlined_change =
        target["inlined"].as_i64().expect("known") - base["inlined"].as_i64().expect("known");
    let own_change = target["own"].as_i64().expect("known") - base["own"].as_i64().expect("known");
    let size_change =
        target["size"].as_i64().expect("known") - base["size"].as_i64().expect("known");
    assert!(inlined_change > 0, "{flush}");
    assert_eq!(
        own_change + inlined_change,
        size_change,
        "own + inlined = size"
    );
    assert_eq!(
        flush["sizeDelta"], size_change,
        "the symbol row's own delta"
    );
    let idle = flush["origins"]
        .as_array()
        .expect("origins")
        .iter()
        .find(|origin| origin["origin"] == "control_idle")
        .expect("control_idle is named");
    // DWARF covers the base function and records no `control_idle` there: a known 0, not unknown.
    assert_eq!(idle["base"], 0);
    assert!(idle["target"].as_u64().expect("known") > 0);
}

#[test]
fn a_side_without_dwarf_is_named_with_its_reason_and_its_numbers_are_null() {
    let document = json(&run(&["diff", PLAIN_NOLTO, DWARF_PARTIAL, "--json"]));
    validate(&document);
    let inlining = &document["inlining"];
    assert_eq!(inlining["base"]["state"], "unavailable");
    assert!(
        inlining["base"]["reason"]
            .as_str()
            .expect("reason")
            .contains("-g")
    );
    let rows = inlining["functions"].as_array().expect("functions");
    assert!(!rows.is_empty());
    // The size change itself comes from the symbol table and is known on both sides.
    assert!(rows.iter().all(|row| row["sizeDelta"].is_i64()), "{rows:?}");
    for row in rows {
        assert!(row["base"].is_null(), "unknown, never 0: {row}");
        assert!(
            row["origins"]
                .as_array()
                .expect("origins")
                .iter()
                .all(|o| o["base"].is_null())
        );
    }
}

#[test]
fn without_dwarf_on_either_side_the_reports_are_unchanged() {
    let output = run(&["diff", PLAIN_NOLTO, PLAIN_FULL, "--json"]);
    let document = json(&output);
    assert!(document.get("inlining").is_none(), "no DWARF, no key");
    validate(&document);

    let human = run(&["diff", PLAIN_NOLTO, PLAIN_FULL]);
    assert!(!text(&human.stdout).contains("Inlining"));
    assert!(
        text(&human.stderr)
            .contains("diagnostics: inlining old not available (the image carries no DWARF")
    );
}

#[test]
fn analyze_lists_the_functions_holding_inlined_code() {
    let output = run(&["analyze", DWARF_PARTIAL]);
    let stdout = text(&output.stdout);
    assert!(stdout.contains("Inlining (DWARF)"), "{stdout}");
    assert!(stdout.contains("telemetry_flush"), "{stdout}");
    assert!(stdout.contains("control_idle"), "{stdout}");
    assert!(text(&output.stderr).contains("diagnostics: inlining "));

    // The analysis document is unchanged in D11-1.
    let document = json(&run(&["analyze", DWARF_PARTIAL, "--json"]));
    assert!(document.get("inlining").is_none());

    let plain = run(&["analyze", PLAIN_FULL]);
    assert!(!text(&plain.stdout).contains("Inlining"));
    assert!(text(&plain.stderr).contains("diagnostics: inlining not available"));
}

#[test]
fn the_markdown_carries_the_same_split() {
    let dir = std::env::temp_dir().join(format!("fwsight-inlining-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("diff.md");
    run(&[
        "diff",
        DWARF_NOLTO,
        DWARF_PARTIAL,
        "--markdown",
        &path.to_string_lossy(),
    ]);
    let markdown = std::fs::read_to_string(&path).expect("written");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(markdown.contains("## Inlining (DWARF)"));
    assert!(markdown.contains("| `telemetry_flush` |"));
    assert!(markdown.contains("`control_idle` 0 B →"));
}

/// ADR-0043 A2: the `-g` partial-LTO build holds 48 symbols in `.debug_info` (46 unnamed labels and the two
/// `<file>.c.<hash>` anchors). They leave the symbol comparison, so the `-g` pair reads exactly as the same pair
/// built without `-g`, and the document counts them per side.
#[test]
fn symbols_in_debug_sections_leave_the_comparison_so_g_reads_as_without_it() {
    let with_g = json(&run(&["diff", DWARF_NOLTO, DWARF_PARTIAL, "--json"]));
    let without_g = json(&run(&["diff", PLAIN_NOLTO, PLAIN_PARTIAL, "--json"]));
    validate(&with_g);
    validate(&without_g);

    let symbol_counts = |document: &Value| {
        [
            "symbolsAdded",
            "symbolsRemoved",
            "symbolsChanged",
            "symbolsAmbiguous",
        ]
        .map(|key| document["counts"][key].as_u64().expect("count"))
    };
    assert_eq!(symbol_counts(&with_g), [1, 2, 8, 2]);
    assert_eq!(symbol_counts(&with_g), symbol_counts(&without_g));
    assert_eq!(
        with_g["unchanged"]["symbols"],
        without_g["unchanged"]["symbols"]
    );

    let excluded = &with_g["symbolComparison"]["excluded"];
    assert_eq!(excluded["base"]["debug"], 0, "-g without LTO leaves none");
    assert_eq!(excluded["target"]["debug"], 48);
    for side in ["base", "target"] {
        assert_eq!(
            without_g["symbolComparison"]["excluded"][side]["debug"], 0,
            "written as 0, never omitted"
        );
    }
    assert!(
        with_g["symbolChanges"]
            .as_array()
            .expect("rows")
            .iter()
            .all(|row| row["kind"] != "Unknown"),
        "no debug-section row is left"
    );

    let report = text(&run(&["diff", DWARF_NOLTO, DWARF_PARTIAL]).stdout);
    assert!(
        report.contains("SECTION, 48 in debug sections (both sides)"),
        "{report}"
    );
    let plain = text(&run(&["diff", PLAIN_NOLTO, PLAIN_PARTIAL]).stdout);
    assert!(!plain.contains("debug sections"), "{plain}");
}

#[test]
fn a_discarded_function_is_not_counted_as_inlined_where_memory_starts_at_0() {
    const ONE: &str = "fixtures/elf/sources/one/firmware.elf";
    const ZERO: &str = "fixtures/elf/sources/zero/firmware.elf";
    let analyzed = text(&run(&["analyze", ZERO]).stdout);
    assert!(
        analyzed.contains("52 of 294 function bytes"),
        "28 B of filter_apply and 24 B of ring_mix: {analyzed}"
    );
    assert!(!analyzed.contains("hal_mask"), "{analyzed}");

    let document = run(&["diff", ONE, ZERO, "--json"]);
    validate(&json(&document));
    let compared = text(&document.stdout);
    assert!(compared.contains("ring_mix"), "{compared}");
    assert!(!compared.contains("hal_mask"), "{compared}");
}
