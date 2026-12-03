//! ADR-0046 D11-2 through the shipped binary: struct and union layout read from the `-g` builds in
//! `fixtures/elf/layout`, one type's members with `analyze --layout`, and a layout comparison in `diff`.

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

const V1: &str = "fixtures/elf/layout/v1/firmware.elf";
const V2: &str = "fixtures/elf/layout/v2/firmware.elf";
const V1_DWARF4: &str = "fixtures/elf/layout/v1-dwarf4/firmware.elf";
/// Builds without `-g`.
const PLAIN_NOLTO: &str = "fixtures/elf/lto/nolto/firmware.elf";
const PLAIN_PARTIAL: &str = "fixtures/elf/lto/partial/firmware.elf";

fn fwsight(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fwsight"))
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("the fwsight binary is built for its own tests")
}

fn run(args: &[&str]) -> Output {
    let output = fwsight(args);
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

fn row<'a>(document: &'a Value, name: &str) -> &'a Value {
    document["layout"]["types"]
        .as_array()
        .expect("types")
        .iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("no layout row for {name}"))
}

#[test]
fn a_comparison_lists_reordered_grown_added_and_removed_types() {
    let document = json(&run(&["diff", V1, V2, "--json"]));
    validate(&document);
    let layout = &document["layout"];
    assert_eq!(layout["source"], "dwarf");
    assert_eq!(layout["base"]["state"], "available");
    assert_eq!(layout["target"]["state"], "available");
    // word, uart_regs_t and shared_cfg are the same in both versions; struct state means two things in
    // each.
    assert_eq!(layout["unchangedTypes"], 3);
    assert_eq!(layout["ambiguous"], serde_json::json!(["struct state"]));

    // Largest member first: 4 B smaller, 4 B less padding, every member moved.
    let frame = row(&document, "struct sensor_frame");
    assert_eq!(frame["sizeDelta"], -4);
    assert_eq!(frame["paddingDeltaBits"], -32);
    assert!(
        frame["members"]
            .as_array()
            .expect("members")
            .iter()
            .all(|m| m["change"] == "moved")
    );
    let calib = row(&document, "struct calib");
    assert_eq!(calib["sizeDelta"], 16);
    let k = &calib["members"][0];
    assert_eq!(
        (k["name"].as_str(), k["change"].as_str()),
        (Some("k"), Some("resized"))
    );
    // A bitfield added inside a register: the size is the same, one bit less padding.
    let ctrl = row(&document, "ctrl_reg_t");
    assert_eq!(ctrl["sizeDelta"], 0);
    assert_eq!(ctrl["paddingDeltaBits"], -1);
    let fault = ctrl["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|m| m["name"] == "fault")
        .expect("fault");
    assert_eq!(fault["change"], "added");
    assert_eq!(fault["target"]["offsetBits"], 4);
    assert_eq!(fault["target"]["bitfield"], true);
    assert_eq!(row(&document, "struct log_entry")["change"], "added");
    assert_eq!(row(&document, "struct legacy")["change"], "removed");
    assert!(row(&document, "struct legacy")["target"].is_null());
}

#[test]
fn the_text_and_markdown_reports_carry_the_same_comparison() {
    let output = run(&["diff", V1, V2]);
    let stdout = text(&output.stdout);
    assert!(stdout.contains("Layout (DWARF)"), "{stdout}");
    assert!(stdout.contains("struct sensor_frame"));
    assert!(stdout.contains("added, 8 B"));
    assert!(text(&output.stderr).contains("diagnostics: layout old 7 struct and union type(s)"));

    let dir = std::env::temp_dir().join(format!("fwsight-layout-md-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let markdown = dir.join("diff.md");
    let _ = std::fs::remove_file(&markdown);
    run(&[
        "diff",
        V1,
        V2,
        "--markdown",
        markdown.to_str().expect("utf-8"),
    ]);
    let written = std::fs::read_to_string(&markdown).expect("markdown written");
    assert!(written.contains("## Layout (DWARF)"), "{written}");
    assert!(written.contains("| `struct calib` | +16 B |"), "{written}");
}

#[test]
fn analyze_lists_padding_and_one_type_s_members() {
    let output = run(&["analyze", V1, "--layout", "ctrl_reg_t"]);
    let stdout = text(&output.stdout);
    assert!(stdout.contains("Layout (DWARF)"), "{stdout}");
    assert!(stdout.contains("13 B of padding in 5 type(s)."), "{stdout}");
    assert!(
        stdout.contains("ctrl_reg_t · 4 B · 3 member(s) · padding 1 B"),
        "{stdout}"
    );
    assert!(
        stdout.contains("0:4   2 B 4 bits  reserved  (bitfield)"),
        "{stdout}"
    );
    assert!(
        text(&output.stderr)
            .contains("diagnostics: layout 7 struct and union type(s), 1 ambiguous name(s)")
    );

    // Both definitions of an ambiguous name are shown, not one picked.
    let state = text(&run(&["analyze", V1, "--layout", "state"]).stdout);
    assert!(
        state.contains("2 different definitions share this name"),
        "{state}"
    );

    let missing = text(&run(&["analyze", V1, "--layout", "no_such_type"]).stdout);
    assert!(missing.contains("No struct, union or typedef of one is named no_such_type."));
}

#[test]
fn dwarf_4_and_dwarf_5_give_the_same_report() {
    let five = text(&run(&["analyze", V1, "--layout", "ctrl_reg_t"]).stdout);
    let four = text(&run(&["analyze", V1_DWARF4, "--layout", "ctrl_reg_t"]).stdout);
    let tail = |report: &str| report[report.find("Layout (DWARF)").expect("section")..].to_owned();
    assert_eq!(tail(&five), tail(&four));
}

#[test]
fn without_dwarf_nothing_is_compared_and_the_document_is_unchanged() {
    // Neither side with -g: no `layout` key, no section.
    let plain = run(&["diff", PLAIN_NOLTO, PLAIN_PARTIAL, "--json"]);
    let document = json(&plain);
    assert!(document.get("layout").is_none());
    let plain_text = text(&run(&["diff", PLAIN_NOLTO, PLAIN_PARTIAL]).stdout);
    assert!(!plain_text.contains("Layout (DWARF)"));

    // One side with -g: the other says why, and no type is listed as added.
    let document = json(&run(&["diff", PLAIN_NOLTO, V1, "--json"]));
    validate(&document);
    assert_eq!(document["layout"]["base"]["state"], "unavailable");
    assert!(
        document["layout"]["base"]["reason"]
            .as_str()
            .expect("reason")
            .contains("build it with -g to see struct and union layout")
    );
    assert_eq!(document["layout"]["types"], serde_json::json!([]));
    assert_eq!(document["layout"]["unchangedTypes"], 0);

    let analyze = run(&["analyze", PLAIN_NOLTO, "--layout", "anything"]);
    assert!(text(&analyze.stdout).contains("Not available: the image carries no DWARF"));
    assert!(text(&analyze.stderr).contains("diagnostics: layout not available"));
}

#[test]
fn layout_is_text_only() {
    let output = fwsight(&["analyze", V1, "--layout", "calib", "--json"]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
}
