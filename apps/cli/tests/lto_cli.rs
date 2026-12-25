//! ADR-0043 against real GCC output: the four `fixtures/elf/lto` builds compile one source tree with only the LTO
//! switches changed, so every difference below is what link-time optimization did, read through the shipped CLI.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("apps/cli lives at <root>/apps/cli")
        .to_path_buf()
}

fn fixture(variant: &str, file: &str) -> String {
    format!("fixtures/elf/lto/{variant}/{file}")
}

fn diff_json(base: &str, target: &str) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_fwsight"))
        .args([
            "diff",
            &fixture(base, "firmware.elf"),
            &fixture(target, "firmware.elf"),
            "--old-map",
            &fixture(base, "firmware.map"),
            "--new-map",
            &fixture(target, "firmware.map"),
            "--json",
        ])
        .current_dir(repo_root())
        .output()
        .expect("the fwsight binary is built for its own tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("one JSON document on stdout")
}

fn row<'a>(document: &'a Value, name: &str) -> &'a Value {
    document["symbolChanges"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("no row named {name}"))
}

#[test]
fn bookkeeping_symbols_never_reach_the_comparison() {
    let document = diff_json("nolto", "full");
    assert_eq!(document["schema"], "urn:firmwaresight:schema:diff:2");
    let excluded = &document["symbolComparison"]["excluded"];
    assert!(
        excluded["base"]["mapping"].as_u64().unwrap() > 0,
        "the build has $t / $d"
    );
    for row in document["symbolChanges"].as_array().expect("rows") {
        let name = row["name"].as_str().unwrap_or_default();
        assert!(
            !name.starts_with('$'),
            "a mapping symbol was compared: {name}"
        );
        assert_ne!(row["kind"], "File");
        assert_ne!(row["kind"], "Section");
    }
}

#[test]
fn lto_renames_and_localizations_pair_instead_of_adding_and_removing() {
    let document = diff_json("nolto", "full");
    // `t trip_resolve.part.0` -> `T trip_resolve.part.0.lto_priv.0`: a stacked fragment rename, globalized.
    let fragment = row(&document, "trip_resolve.part.0");
    assert_eq!(fragment["change"], "Changed");
    assert_eq!(fragment["pairing"], "renamed");
    assert_eq!(fragment["bindingChange"], "globalized");
    assert_eq!(fragment["targetName"], "trip_resolve.part.0.lto_priv.0");
    // `b frames` -> `B frames.lto_priv.0`: data renamed the same way.
    assert_eq!(row(&document, "frames")["pairing"], "renamed");

    // `R filter_table` -> `r filter_table` with a single partition: localized, one row.
    let one = diff_json("nolto", "one");
    let table = row(&one, "filter_table");
    assert_eq!(table["change"], "Changed");
    assert_eq!(table["bindingChange"], "localized");
}

#[test]
fn partitions_fold_into_one_row_and_the_evidence_is_stated() {
    for (target, partitions) in [("full", 8), ("partial", 9), ("one", 1)] {
        let document = diff_json("nolto", target);
        assert!(
            document["lto"]["base"].is_null(),
            "the no-LTO build carries no evidence"
        );
        let evidence = &document["lto"]["target"];
        assert_eq!(evidence["partitions"], partitions, "{target}");
        assert!(
            document["warnings"]
                .as_array()
                .expect("warnings")
                .iter()
                .any(|warning| warning["code"] == "LTO"),
            "{target}"
        );
    }
    // Partial LTO: the -fno-lto anchor stays an ordinary object beside the partitions.
    let partial = diff_json("nolto", "partial");
    assert_eq!(partial["lto"]["target"]["objectsOutside"], 1);
}

#[test]
fn the_text_report_folds_source_objects_into_the_partition_group() {
    let output = Command::new(env!("CARGO_BIN_EXE_fwsight"))
        .args([
            "diff",
            &fixture("nolto", "firmware.elf"),
            &fixture("partial", "firmware.elf"),
            "--old-map",
            &fixture("nolto", "firmware.map"),
            "--new-map",
            &fixture("partial", "firmware.map"),
        ])
        .current_dir(repo_root())
        .output()
        .expect("fwsight runs");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("Objects    1 changed, 0 added, 0 removed, 1 unchanged"),
        "{text}"
    );
    assert!(text.contains("LTO partitions: 2 object(s)"), "{text}");
    assert!(
        !text.contains(".ltrans"),
        "no partition file name reaches the report:\n{text}"
    );
    assert!(text.contains("Link-time optimization"), "{text}");
}

#[test]
fn the_ram_span_counts_the_alignment_gap_the_section_sum_leaves_out() {
    let document = diff_json("nolto", "partial");
    let ram = document["target"]["memory"]["regions"]
        .as_array()
        .expect("a fresh build carries its regions")
        .iter()
        .find(|region| region["name"] == "RAM")
        .expect("the RAM region");
    assert_eq!(ram["usedBytes"], 196);
    assert_eq!(ram["spanBytes"], 200);
    assert_eq!(ram["gaps"][0]["address"], "0x20000004");
    assert_eq!(ram["gaps"][0]["bytes"], 4);
}

fn run(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_fwsight"))
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("fwsight runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8")
}

const V1: [&str; 2] = [
    "fixtures/elf/lto-debug/v1/firmware.elf",
    "fixtures/elf/lto-debug/v1/firmware.map",
];
const V2: [&str; 2] = [
    "fixtures/elf/lto-debug/v2/firmware.elf",
    "fixtures/elf/lto-debug/v2/firmware.map",
];

/// ADR-0043 D4: with `-g`, GCC adds one early-debug object per LTO source file, named at random
/// (`ccXXXXXX.debug.temp.o`). Two links of one program must not read as objects removed and added.
#[test]
fn early_debug_objects_of_a_g_build_reach_no_output() {
    let analyzed = run(&["analyze", V1[0], "--map", V1[1], "--objects"]);
    assert!(analyzed.contains("  Objects (2)\n"), "{analyzed}");
    assert!(
        analyzed.contains("9 ltrans partition(s) in the MAP, 1 object(s) outside LTO"),
        "{analyzed}"
    );

    let scratch = std::env::temp_dir().join(format!("fwsight-lto-debug-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("a scratch folder");
    let file = |name: &str| scratch.join(name).display().to_string();
    let (html, markdown, summary, report, svg) = (
        file("r.html"),
        file("r.md"),
        file("s.md"),
        file("p.html"),
        file("r.svg"),
    );
    let pair = ["diff", V1[0], V2[0], "--old-map", V1[1], "--new-map", V2[1]];
    let with = |extra: &[&str]| run(&[&pair[..], extra].concat());
    let text = with(&[
        "--html",
        &html,
        "--markdown",
        &markdown,
        "--summary-md",
        &summary,
        "--report-html",
        &report,
        "--svg",
        &svg,
    ]);
    // anchor.o is unchanged; the only change is inside the partitions.
    assert!(
        text.contains("Objects    1 changed, 0 added, 0 removed, 1 unchanged"),
        "{text}"
    );
    let json = with(&["--json"]);
    let document: Value = serde_json::from_str(&json).expect("one JSON document");
    for side in ["base", "target"] {
        assert_eq!(document["lto"][side]["partitions"], 9, "{side}");
        assert_eq!(document["lto"][side]["objectsOutside"], 1, "{side}");
    }

    let mut outputs = vec![analyzed, text, json];
    for path in [&html, &markdown, &summary, &report, &svg] {
        outputs.push(std::fs::read_to_string(path).expect("the report was written"));
    }
    std::fs::remove_dir_all(&scratch).expect("the scratch folder is this test's own");
    for output in outputs {
        assert!(!output.contains("debug.temp"), "{output}");
    }
}
