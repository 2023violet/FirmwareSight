//! ADR-0046 D11-3 through the shipped binary: per-function frame sizes from the `-g -fstack-usage` builds in
//! `fixtures/elf/frames`, checked against GCC's `.su` files with `analyze --su`, every function with
//! `analyze --frames`, and a frame comparison in `diff`.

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

const V1: &str = "fixtures/elf/frames/v1/firmware.elf";
const V1_SU: &str = "fixtures/elf/frames/v1";
const V1_O0: &str = "fixtures/elf/frames/v1-O0/firmware.elf";
const V1_O0_SU: &str = "fixtures/elf/frames/v1-O0";
const V2: &str = "fixtures/elf/frames/v2/firmware.elf";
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

#[test]
fn analyze_lists_the_largest_frames_and_checks_them_against_su() {
    let output = run(&["analyze", V1, "--su", V1_SU]);
    let stdout = text(&output.stdout);
    assert!(stdout.contains("Frames (.debug_frame)"), "{stdout}");
    assert!(
        stdout.contains("10 function(s), 9 with a frame size."),
        "{stdout}"
    );
    assert!(stdout.contains("big_local"), "{stdout}");
    assert!(stdout.contains("264 B"), "{stdout}");
    assert!(
        stdout.contains(".su: 9 row(s); 7 compared, 7 agree, 0 differ."),
        "{stdout}"
    );
    // The source path in front of each .su row stays on this machine.
    assert!(!stdout.contains("src/main.c"), "{stdout}");
    assert!(
        text(&output.stderr).contains(
            "diagnostics: frames 9 of 10 function(s) with a frame size; .su 2 file(s), 9 row(s), 0 malformed line(s)"
        ),
        "{}",
        text(&output.stderr)
    );
}

#[test]
fn a_frame_pointer_build_agrees_with_su_too() {
    let stdout = text(&run(&["analyze", V1_O0, "--su", V1_O0_SU, "--frames"]).stdout);
    assert!(
        stdout.contains("7 compared, 7 agree, 0 differ."),
        "{stdout}"
    );
    assert!(stdout.contains("Frame of every function"), "{stdout}");
    assert!(stdout.contains("frame pointer"), "{stdout}");
}

#[test]
fn su_from_another_build_is_reported_as_differing_not_resolved() {
    // v1's .su against v2's image: big_local's buffer doubled.
    let stdout = text(&run(&["analyze", V2, "--su", V1_SU]).stdout);
    assert!(
        stdout.contains("Differ (reported, not resolved):"),
        "{stdout}"
    );
    assert!(
        stdout.contains(".debug_frame     520 B   .su     264 B static"),
        "{stdout}"
    );
    assert!(
        stdout.contains("1 name no function of this image"),
        "retired is gone: {stdout}"
    );
}

#[test]
fn every_function_is_listed_with_unknown_frames_last() {
    let stdout = text(&run(&["analyze", V1, "--frames", "--su", V1_SU]).stdout);
    let listing = stdout
        .split("Frame of every function")
        .nth(1)
        .expect("the full list is printed");
    assert!(listing.contains("Default_Handler"), "{listing}");
    assert!(listing.contains("2 alias(es)"), "{listing}");
    assert!(listing.contains(".su 8 B dynamic"), "{listing}");
    assert!(
        listing.trim_end().ends_with("no CFI"),
        "asm_step has no FDE and comes last: {listing}"
    );
}

#[test]
fn a_su_path_that_cannot_be_read_stops_the_run() {
    let output = fwsight(&["analyze", V1, "--su", "fixtures/elf/frames/no-such-dir"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(
        text(&output.stdout).is_empty(),
        "nothing is printed before the error"
    );
    assert!(text(&output.stderr).contains("code su_unreadable"));

    // A directory without any .su file is named, not read as "no rows".
    let output = fwsight(&["analyze", V1, "--su", "fixtures/elf/frames/source"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(text(&output.stderr).contains("no .su file under"));

    // Frames are text only: the analysis JSON document does not change.
    assert_eq!(
        fwsight(&["analyze", V1, "--json", "--su", V1_SU])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        fwsight(&["analyze", V1, "--json", "--frames"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn a_comparison_lists_grown_added_and_removed_frames() {
    let document = json(&run(&["diff", V1, V2, "--json"]));
    validate(&document);
    let frames = &document["frames"];
    assert_eq!(frames["source"], "debugFrame");
    assert_eq!(frames["base"]["state"], "available");
    let functions = frames["functions"].as_array().expect("functions");
    let find = |name: &str| {
        functions
            .iter()
            .find(|f| f["name"] == name)
            .unwrap_or_else(|| panic!("{name}: {functions:?}"))
    };
    assert_eq!(find("big_local")["base"], 264);
    assert_eq!(find("big_local")["target"], 520);
    assert_eq!(find("big_local")["delta"], 256);
    assert_eq!(find("log_event")["change"], "added");
    assert_eq!(find("retired")["change"], "removed");
    assert!(find("retired").get("baseName").is_none());
    assert_eq!(functions.len(), 3, "{functions:?}");
    assert_eq!(frames["unchangedFunctions"], 5);
    assert_eq!(
        frames["notCompared"], 2,
        "the shared helper name and asm_step"
    );
}

#[test]
fn the_text_and_markdown_reports_carry_the_same_comparison() {
    let output = run(&["diff", V1, V2]);
    let stdout = text(&output.stdout);
    assert!(stdout.contains("Frames (.debug_frame)"), "{stdout}");
    assert!(stdout.contains("264 B → 520 B"), "{stdout}");
    assert!(stdout.contains("+256 B"), "{stdout}");
    assert!(
        text(&output.stderr).contains(
            "diagnostics: frames old 9 of 10 function(s) with a frame size · new 9 of 10 function(s) with a frame size"
        )
    );

    let dir = std::env::temp_dir().join(format!(
        "fwsight-frames-md-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let markdown = dir.join("diff.md");
    run(&[
        "diff",
        V1,
        V2,
        "--markdown",
        markdown.to_str().expect("utf-8"),
    ]);
    let written = std::fs::read_to_string(&markdown).expect("markdown written");
    assert!(written.contains("## Frames (.debug_frame)"), "{written}");
    assert!(
        written.contains("| `big_local` | 264 B → 520 B | +256 B |"),
        "{written}"
    );
}

#[test]
fn without_call_frame_information_nothing_is_compared_and_the_document_is_unchanged() {
    let plain = json(&run(&["diff", PLAIN_NOLTO, PLAIN_PARTIAL, "--json"]));
    validate(&plain);
    assert!(
        plain.get("frames").is_none(),
        "no CFI on either side, no key"
    );
    let output = run(&["diff", PLAIN_NOLTO, PLAIN_PARTIAL]);
    assert!(!text(&output.stdout).contains("Frames (.debug_frame)"));

    // One side without it: the side says why, and no function is called added.
    let one_side = json(&run(&["diff", PLAIN_NOLTO, V1, "--json"]));
    validate(&one_side);
    assert_eq!(one_side["frames"]["base"]["state"], "unavailable");
    assert!(
        one_side["frames"]["base"]["reason"]
            .as_str()
            .is_some_and(|r| r.contains(".debug_frame"))
    );
    assert_eq!(one_side["frames"]["functions"], serde_json::json!([]));

    // analyze says nothing about frames unless asked, and then says why.
    let quiet = text(&run(&["analyze", PLAIN_NOLTO]).stdout);
    assert!(!quiet.contains("Frames (.debug_frame)"));
    let asked = text(&run(&["analyze", PLAIN_NOLTO, "--frames"]).stdout);
    assert!(
        asked.contains("Not available: the image carries no call frame information"),
        "{asked}"
    );
}

#[test]
fn the_same_comparison_twice_is_the_same_document() {
    let first = run(&["diff", V1, V2, "--json"]).stdout;
    let second = run(&["diff", V1, V2, "--json"]).stdout;
    assert_eq!(first, second);
}

#[test]
fn the_entry_of_a_discarded_function_at_address_0_is_counted_apart() {
    let output = run(&["analyze", "fixtures/elf/sources/zero/firmware.elf"]);
    let stdout = text(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        stdout.contains("6 function(s), 6 with a frame size. 1 entry(ies) at address 0 not used:"),
        "{stdout}"
    );
    assert!(!stdout.contains("start at no function symbol"), "{stdout}");
    assert!(!stdout.contains("outside the image's code"), "{stdout}");
}
