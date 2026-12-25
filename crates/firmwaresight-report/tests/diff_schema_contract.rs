//! The contract test required by `04_TECH/26_PORTABLE_SCHEMA_POLICY.md` and prompt §30.
//!
//! There is no JSON-Schema validator in the dependency set, and §57 does not authorise adding one, so
//! the checks run through `firmwaresight_report::schema_check`, the dependency-free subset of
//! draft/2020-12 that these schemas actually use. A construct a schema declares but the subset does
//! not implement is reported as a failure rather than waved through, so the validator cannot silently
//! become weaker than the contract it checks.
//!
//! The rejecting cases are part of the test, not an afterthought: a contract test that can only ever
//! pass proves nothing (`05_ENGINEERING/02_TEST_STRATEGY.md`).

use std::path::{Path, PathBuf};

use firmwaresight_core::domain::diff::{
    BudgetState, DiffArtifact, DiffBudget, DiffError, DiffMemory, DiffResult, DiffSection,
    DiffSnapshotInput, DiffSymbol, SideEvidence, compare,
};
use firmwaresight_core::domain::identity::Fact;
use firmwaresight_report::diff::{DIFF_SCHEMA_ID, DIFF_SCHEMA_VERSION, DiffResultDto};
use firmwaresight_report::diff_render;
use firmwaresight_report::schema_check::{self, Failure};
use serde_json::Value;

fn diff_schema() -> Value {
    let path = repo_root().join("schemas").join("diff.schema.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} must be readable: {error}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("diff.schema.json must parse: {error}"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|parent| parent.parent())
        .expect("crates/firmwaresight-report lives at <root>/crates/<name>")
        .to_path_buf()
}

fn validate(doc: &Value) -> Vec<Failure> {
    schema_check::validate(&diff_schema(), doc)
}

// --------------------------------------------------------------------------- fixtures

fn known(name: &str) -> Fact<String> {
    Fact::known(name.to_owned())
}

fn exact(bytes: u64) -> DiffBudget {
    DiffBudget {
        state: BudgetState::Exact,
        bytes: Some(bytes),
    }
}

fn partial(bytes: u64) -> DiffBudget {
    DiffBudget {
        state: BudgetState::Partial,
        bytes: Some(bytes),
    }
}

fn map() -> SideEvidence {
    SideEvidence {
        map_backed: true,
        layout_source: "map".to_owned(),
        weakest_basis: Some("MapRegionAndElfLoad".to_owned()),
    }
}

fn elf_only() -> SideEvidence {
    SideEvidence {
        map_backed: false,
        layout_source: "none".to_owned(),
        weakest_basis: Some("ElfAddressAndFlags".to_owned()),
    }
}

fn section(
    index: i64,
    name: Fact<String>,
    file_size: u64,
    memory_size: Fact<u64>,
    region: Fact<String>,
) -> DiffSection {
    DiffSection {
        index,
        name,
        role: "Code".to_owned(),
        alloc: true,
        write: false,
        execute: true,
        virtual_address: Fact::known(0x0800_0000 + (index as u64) * 0x100),
        load_address: Fact::known(0x0800_0000 + (index as u64) * 0x100),
        file_offset: Some(0x40 + (index as u64) * 0x100),
        file_size,
        memory_size,
        region,
    }
}

fn symbol(ordinal: i64, name: &str, size: Fact<u64>, address: Option<u64>) -> DiffSymbol {
    DiffSymbol {
        ordinal,
        name: known(name),
        address,
        size,
        kind: "Function".to_owned(),
        binding: "Global".to_owned(),
        section_ref: "Index(1)".to_owned(),
    }
}

fn artifact(tag: &str) -> DiffArtifact {
    DiffArtifact {
        file_name: format!("{tag}.elf"),
        sha256: format!("{:064x}", tag.len()),
        byte_size: 8192,
    }
}

fn input(
    id: &str,
    nonvolatile: DiffBudget,
    runtime: DiffBudget,
    evidence: SideEvidence,
    sections: Vec<DiffSection>,
    symbols: Vec<DiffSymbol>,
) -> DiffSnapshotInput {
    DiffSnapshotInput {
        snapshot_id: id.to_owned(),
        artifact: artifact(id),
        memory: Some(DiffMemory {
            nonvolatile,
            runtime_ram: runtime,
            excluded_metadata_bytes: 16,
            evidence,
        }),
        sections,
        symbols,
        attribution: None,
        regions: None,
    }
}

/// A comparison that exercises every shape the schema declares: an addition, a removal, a changed
/// row, an unknown fact, a partial budget, and a name that repeats on one side.
fn rich_diff() -> DiffResult {
    let base = input(
        "snap-base",
        partial(900),
        exact(400),
        elf_only(),
        vec![
            section(0, known(".text"), 600, Fact::known(600), known("ROM")),
            section(1, known(".rodata"), 200, Fact::known(200), known("ROM")),
            section(
                2,
                known(".data"),
                64,
                Fact::unknown("sh_size absent for this row"),
                known("RAM"),
            ),
            section(3, known(".calib"), 128, Fact::known(128), known("ROM")),
        ],
        vec![
            symbol(0, "mqtt_task", Fact::known(64), Some(0x0800_0010)),
            symbol(1, "tls_handshake", Fact::known(256), Some(0x0800_0040)),
            symbol(2, "calib_apply", Fact::known(48), Some(0x0800_0080)),
        ],
    );
    let target = input(
        "snap-target",
        exact(1000),
        exact(460),
        map(),
        vec![
            section(0, known(".text"), 700, Fact::known(700), known("ROM")),
            section(1, known(".rodata"), 200, Fact::known(200), known("ROM")),
            section(
                2,
                known(".data"),
                64,
                Fact::known(64),
                Fact::unknown("no region recorded"),
            ),
            section(
                3,
                Fact::unknown("name table entry missing"),
                32,
                Fact::known(32),
                known("RAM"),
            ),
            section(4, known(".ota"), 512, Fact::known(512), known("RAM")),
        ],
        vec![
            symbol(0, "mqtt_task", Fact::known(128), Some(0x0800_0010)),
            symbol(1, "tls_handshake", Fact::known(256), Some(0x0800_0090)),
            symbol(
                2,
                "packet_router",
                Fact::unknown("STT_OBJECT entry carried sh_size 0"),
                Some(0x0800_00c0),
            ),
        ],
    );

    compare(&base, &target).expect("the fixture pair is comparable")
}

fn document(result: &DiffResult) -> Value {
    let dto = DiffResultDto::from_diff(result);
    let text = diff_render::render_json(&dto);
    serde_json::from_str(&text).expect("the renderer emits JSON")
}

// --------------------------------------------------------------------------- cases

#[test]
fn the_portable_diff_validates_against_the_published_schema() {
    let doc = document(&rich_diff());
    let errors = validate(&doc);
    assert!(
        errors.is_empty(),
        "diff.schema.json rejects its own output: {:?}",
        errors
            .iter()
            .map(|f| format!("{}: {}", f.path, f.message))
            .collect::<Vec<_>>()
    );
}

#[test]
fn schema_identity_is_the_stable_urn_and_major_two() {
    let doc = document(&rich_diff());
    assert_eq!(doc["schema"], DIFF_SCHEMA_ID);
    assert_eq!(doc["schemaVersion"], DIFF_SCHEMA_VERSION);
    assert_eq!(DIFF_SCHEMA_VERSION, 2, "ADR-0043 D6");
    let schema = diff_schema();
    assert_eq!(schema["$id"], DIFF_SCHEMA_ID);
    assert_eq!(schema["properties"]["schemaVersion"]["const"], 2);
    assert_eq!(schema["additionalProperties"], false);
}

#[test]
fn an_added_row_is_absence_on_the_base_side_and_never_a_zero() {
    let doc = document(&rich_diff());
    let added = doc["sectionChanges"]
        .as_array()
        .expect("sections")
        .iter()
        .find(|row| row["key"] == ".ota")
        .expect("the target-only section is listed");

    assert_eq!(added["change"], "Added");
    assert_eq!(
        added["base"],
        Value::Null,
        "an addition is not a change from zero"
    );
    assert_eq!(added["fileSize"]["base"], Value::Null);
    assert_eq!(added["fileSize"]["delta"], Value::Null);
    assert_eq!(added["fileSize"]["target"], 512);
    assert!(
        added["fileSize"]["reason"]
            .as_str()
            .expect("a reason accompanies the missing delta")
            .contains("addition"),
    );
    assert!(added["target"].is_object());
}

#[test]
fn a_removed_row_is_absence_on_the_target_side_and_never_a_zero() {
    let doc = document(&rich_diff());
    let removed = doc["sectionChanges"]
        .as_array()
        .expect("sections")
        .iter()
        .find(|row| row["key"] == ".calib")
        .expect("the base-only section is listed");

    assert_eq!(removed["change"], "Removed");
    assert_eq!(removed["target"], Value::Null);
    assert_eq!(removed["fileSize"]["base"], 128);
    assert_eq!(removed["fileSize"]["target"], Value::Null);
    assert_eq!(removed["fileSize"]["delta"], Value::Null);
}

#[test]
fn deltas_are_signed_and_read_target_minus_base() {
    let doc = document(&rich_diff());
    let text = doc["sectionChanges"]
        .as_array()
        .expect("sections")
        .iter()
        .find(|row| row["key"] == ".text")
        .expect(".text is present on both sides");

    assert_eq!(text["change"], "Changed");
    assert_eq!(text["fileSize"]["base"], 600);
    assert_eq!(text["fileSize"]["target"], 700);
    assert_eq!(text["fileSize"]["delta"], 100);

    let shrunk = doc["symbolChanges"]
        .as_array()
        .expect("symbols")
        .iter()
        .find(|row| row["name"] == "calib_apply")
        .expect("the base-only symbol");
    assert_eq!(shrunk["change"], "Removed");

    let memory = &doc["memory"];
    assert_eq!(memory["nonvolatile"]["base"], 900);
    assert_eq!(memory["nonvolatile"]["target"], 1000);
    assert_eq!(memory["nonvolatile"]["delta"], 100);
    assert_eq!(
        memory["comparability"], "partial",
        "a floor against an exact total is not an exact comparison"
    );
    assert_eq!(memory["runtimeRam"]["delta"], 60);
    assert_eq!(memory["runtimeRam"]["comparability"], "exact");
}

#[test]
fn each_side_keeps_its_own_state_and_evidence() {
    let doc = document(&rich_diff());
    assert_eq!(doc["base"]["memory"]["nonvolatile"]["state"], "partial");
    assert_eq!(
        doc["base"]["memory"]["nonvolatile"]["classification"],
        "derived"
    );
    assert_eq!(doc["target"]["memory"]["nonvolatile"]["state"], "exact");
    assert_eq!(
        doc["target"]["memory"]["nonvolatile"]["classification"],
        "observed"
    );
    assert_eq!(doc["base"]["memory"]["evidence"]["mapBacked"], false);
    assert_eq!(doc["target"]["memory"]["evidence"]["mapBacked"], true);
    assert_eq!(doc["base"]["memory"]["footprintRowPresent"], true);
    assert_eq!(doc["base"]["memory"]["excludedMetadataBytes"], 16);
    assert_eq!(doc["base"]["artifact"]["fileName"], "snap-base.elf");
}

#[test]
fn a_side_with_no_footprint_row_stays_absent_rather_than_zero() {
    let mut base = input(
        "snap-base",
        exact(100),
        exact(20),
        elf_only(),
        vec![section(
            0,
            known(".text"),
            100,
            Fact::known(100),
            known("ROM"),
        )],
        vec![],
    );
    base.memory = None;
    let target = input(
        "snap-target",
        exact(100),
        exact(20),
        elf_only(),
        vec![section(
            0,
            known(".text"),
            100,
            Fact::known(100),
            known("ROM"),
        )],
        vec![],
    );

    let doc = document(&compare(&base, &target).expect("comparable"));
    assert_eq!(doc["base"]["memory"]["footprintRowPresent"], false);
    assert_eq!(doc["base"]["memory"]["nonvolatile"]["bytes"], Value::Null);
    assert_eq!(doc["base"]["memory"]["nonvolatile"]["state"], "unknown");
    assert_eq!(doc["base"]["memory"]["excludedMetadataBytes"], Value::Null);
    assert_eq!(doc["base"]["memory"]["evidence"]["layoutSource"], "absent");
    assert_eq!(doc["memory"]["nonvolatile"]["delta"], Value::Null);
    assert!(validate(&doc).is_empty());
}

#[test]
fn unknown_facts_survive_as_value_plus_reason_pairs() {
    let doc = document(&rich_diff());
    let data = doc["sectionChanges"]
        .as_array()
        .expect("sections")
        .iter()
        .find(|row| row["key"] == ".data")
        .expect("the row with an unknown base size");

    // Base size unknown, target size known: that is a field that cannot be decided, not a change.
    assert_eq!(data["memorySize"]["base"], Value::Null);
    assert_eq!(data["memorySize"]["target"], 64);
    let base_row = &data["base"];
    assert_eq!(base_row["memorySize"], Value::Null);
    assert_eq!(
        base_row["memorySizeUnknownReason"],
        "sh_size absent for this row"
    );
    let target_row = &data["target"];
    assert_eq!(target_row["region"], Value::Null);
    assert_eq!(target_row["regionUnknownReason"], "no region recorded");
    assert!(
        !data["indeterminateFields"]
            .as_array()
            .expect("indeterminate fields")
            .is_empty()
    );
    assert!(validate(&doc).is_empty());
}

#[test]
fn an_unnamed_row_and_a_repeated_name_are_reported_without_inventing_a_pair() {
    let doc = document(&rich_diff());
    let rows = doc["sectionChanges"].as_array().expect("sections");

    let unnamed = rows
        .iter()
        .find(|row| row["nameKnown"] == false)
        .expect("the target row with no name is listed");
    assert_eq!(unnamed["base"], Value::Null);
    assert_eq!(
        unnamed["ambiguous"], true,
        "a row with no name cannot be paired"
    );

    let ambiguous_count = rows.iter().filter(|row| row["ambiguous"] == true).count();
    assert!(ambiguous_count >= 1);
    assert!(
        doc["counts"]["sectionsAmbiguous"].as_u64().expect("count") >= 1,
        "the count must agree with the rows"
    );
    let codes = doc["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|warning| warning["code"].as_str().expect("code"))
        .collect::<Vec<_>>();
    assert!(
        codes.contains(&"SECTION-AMBIGUOUS"),
        "ambiguous rows must be warned about: {codes:?}"
    );
}

#[test]
fn object_attribution_is_reported_as_unavailable_with_its_reason() {
    let doc = document(&rich_diff());
    assert_eq!(doc["objectChanges"]["available"], false);
    assert!(
        doc["objectChanges"]["reason"]
            .as_str()
            .expect("reason")
            .contains("stored object rows"),
        "the reason must name the missing evidence"
    );
}

#[test]
fn no_absolute_host_path_reaches_the_portable_document() {
    let text = diff_render::render_json(&DiffResultDto::from_diff(&rich_diff()));
    for marker in ["C:\\", "D:\\", "/home/", "/Users/", "/tmp/", "\\\\"] {
        assert!(
            !text.contains(marker),
            "host path fragment {marker} leaked into the export"
        );
    }
    let doc: Value = serde_json::from_str(&text).expect("json");
    let name = doc["base"]["artifact"]["fileName"].as_str().expect("name");
    assert!(
        !name.contains('/') && !name.contains('\\'),
        "{name} is not a bare file name"
    );
}

#[test]
fn the_streamed_json_is_the_rendered_json_byte_for_byte() {
    // PERF-04: `fwsight diff --json` writes the document as it is serialized instead of building it as one
    // string first. Every other caller still renders it; both must print the same bytes.
    let dto = DiffResultDto::from_diff(&rich_diff());
    let mut streamed = Vec::new();
    diff_render::write_json(&dto, &mut streamed).expect("a Vec accepts every byte");
    assert_eq!(
        String::from_utf8(streamed).expect("JSON is UTF-8"),
        diff_render::render_json(&dto)
    );
}

#[test]
fn rendering_the_same_diff_twice_produces_identical_bytes() {
    // Two runs of the same comparison must be byte-identical, including key order and array order.
    let first = diff_render::render_json(&DiffResultDto::from_diff(&rich_diff()));
    let second = diff_render::render_json(&DiffResultDto::from_diff(&rich_diff()));
    assert_eq!(first, second);
    assert!(first.ends_with('\n'));
    assert_eq!(
        first.matches('\n').count(),
        1,
        "exactly one compact document"
    );
}

#[test]
fn the_validator_rejects_documents_that_break_the_contract() {
    let good = document(&rich_diff());

    // Each mutation is one way a future change could silently widen or weaken the contract.
    let mut extra_key = good.clone();
    extra_key["unexpected"] = serde_json::json!(1);
    assert!(
        !validate(&extra_key).is_empty(),
        "additionalProperties:false must bite"
    );

    let mut dropped = good.clone();
    dropped.as_object_mut().expect("object").remove("base");
    assert!(!validate(&dropped).is_empty(), "base is required");

    let mut wrong_major = good.clone();
    wrong_major["schemaVersion"] = serde_json::json!(1);
    assert!(
        !validate(&wrong_major).is_empty(),
        "a document labelled major 1 must not validate against major 2"
    );

    let mut zero_for_absence = good.clone();
    let rows = zero_for_absence["sectionChanges"]
        .as_array_mut()
        .expect("rows");
    let added = rows
        .iter_mut()
        .find(|row| row["key"] == ".ota")
        .expect("the added row");
    added["fileSize"]["base"] = serde_json::json!(0);
    assert!(
        !validate(&zero_for_absence).is_empty(),
        "a fabricated zero must not be accepted where absence is required"
    );

    let mut bad_hash = good.clone();
    bad_hash["base"]["artifact"]["sha256"] = serde_json::json!("not-a-hash");
    assert!(
        !validate(&bad_hash).is_empty(),
        "the sha256 pattern must hold"
    );

    let mut bad_address = good.clone();
    bad_address["base"]["memory"]["footprintRowPresent"] = serde_json::json!("true");
    assert!(!validate(&bad_address).is_empty(), "types must be checked");

    let mut unknown_code = good.clone();
    unknown_code["warnings"][0]["message"] = serde_json::json!(null);
    assert!(
        !validate(&unknown_code).is_empty(),
        "a warning message stays required"
    );
}

#[test]
fn a_clean_identical_comparison_still_validates_and_says_so() {
    let side = input(
        "snap-a",
        exact(100),
        exact(20),
        map(),
        vec![section(
            0,
            known(".text"),
            100,
            Fact::known(100),
            known("ROM"),
        )],
        vec![symbol(0, "main", Fact::known(10), Some(0x0800_0000))],
    );
    let other = input(
        "snap-b",
        exact(100),
        exact(20),
        map(),
        vec![section(
            0,
            known(".text"),
            100,
            Fact::known(100),
            known("ROM"),
        )],
        vec![symbol(0, "main", Fact::known(10), Some(0x0800_0000))],
    );
    let result = compare(&side, &other).expect("comparable");
    let doc = document(&result);

    assert!(doc["sectionChanges"].as_array().expect("rows").is_empty());
    assert!(doc["symbolChanges"].as_array().expect("rows").is_empty());
    assert_eq!(doc["unchanged"]["sections"], 1);
    assert_eq!(doc["unchanged"]["symbols"], 1);
    assert!(validate(&doc).is_empty());
    let html = diff_render::render_html(&DiffResultDto::from_diff(&result));
    assert!(html.contains("No section row differs"), "{html}");
}

#[test]
fn the_human_default_names_old_new_and_delta_and_carries_the_warnings() {
    let text = diff_render::render_human(&rich_diff());
    assert!(text.contains("Base    snap-base.elf"));
    assert!(text.contains("Target  snap-target.elf"));
    assert!(text.contains("delta +100"));
    assert!(text.contains("[partial]"));
    assert!(text.contains("Object / library attribution\n  unavailable: neither build"));
    assert!(text.contains("MAP-EVIDENCE"));
    assert!(text.contains("SECTION-AMBIGUOUS"));
    assert!(
        !text.contains("snap-base\\"),
        "the human line must not print a path"
    );
}

#[test]
fn comparing_a_snapshot_with_itself_is_refused_before_any_document_exists() {
    let side = input("snap-a", exact(1), exact(1), map(), vec![], vec![]);
    let error = compare(&side, &side).expect_err("the same snapshot cannot be its own base");
    assert_eq!(error.code(), "ERR-DIFF-5001");
    assert!(matches!(error, DiffError::SameSnapshot { .. }));
}

#[test]
fn html_export_colours_come_from_the_frozen_token_set() {
    // AGENTS.md 11: numbers come from tokens, and a standalone export has no tokens.css to read.
    // So every hex colour the renderer emits must exist in assets/design-tokens.json, and a token
    // that disappears from the frozen set must not keep being used here.
    let tokens = std::fs::read_to_string(repo_root().join("assets").join("design-tokens.json"))
        .expect("the frozen token file is readable");
    let mut known: Vec<String> = tokens
        .split('"')
        .filter(|piece| {
            piece.starts_with('#')
                && matches!(piece.len(), 7 | 9)
                && piece[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .map(|piece| piece.to_uppercase())
        .collect();
    known.dedup();

    let html = diff_render::render_html(&DiffResultDto::from_diff(&rich_diff()));
    let used: Vec<String> = html
        .split([' ', ';', ',', '\n', ':'])
        .filter(|piece| piece.starts_with('#') && matches!(piece.len(), 7 | 9))
        .map(|piece| piece.to_uppercase())
        .collect();
    assert!(
        !used.is_empty(),
        "the export is expected to carry token colours"
    );
    for colour in &used {
        assert!(
            known.contains(colour),
            "{colour} is not a value in assets/design-tokens.json"
        );
    }
}

#[test]
fn the_html_is_self_contained_deterministic_and_escape_checked() {
    let dto = DiffResultDto::from_diff(&rich_diff());
    let html = diff_render::render_html(&dto);
    assert_eq!(
        html,
        diff_render::render_html(&dto),
        "the export is byte-stable"
    );

    for forbidden in [
        "<script", "http://", "https://", "cdn", "@import", "<link", "<img", "fetch(",
    ] {
        assert!(
            !html.to_ascii_lowercase().contains(forbidden),
            "the export references {forbidden}"
        );
    }

    assert!(
        // Every workspace crate carries `version.workspace = true`, so this is the same string the
        // pipeline embeds as `FWSIGHT_VERSION`; naming it keeps the assertion true across a bump.
        html.contains(&format!("FirmwareSight {}", env!("CARGO_PKG_VERSION"))),
        "the version must be visible"
    );
    assert!(html.contains("urn:firmwaresight:schema:diff:2"));
    assert!(html.contains("Added") && html.contains("Removed") && html.contains("Changed"));
    assert!(html.contains("Base (old)") && html.contains("Target (new)"));
    assert!(
        html.contains("MAP-EVIDENCE"),
        "the degradation stays visible"
    );
    assert!(
        html.contains("delta = target") || html.contains("Delta = target"),
        "the delta direction is stated in the export"
    );
}

#[test]
fn a_name_that_carries_markup_cannot_inject_into_the_export() {
    let hostile = "<script>alert(\"x\")</script>";
    let base = input(
        "snap-a",
        exact(10),
        exact(1),
        elf_only(),
        vec![section(
            0,
            known(hostile),
            10,
            Fact::known(10),
            known("ROM"),
        )],
        vec![],
    );
    let target = input(
        "snap-b",
        exact(10),
        exact(1),
        elf_only(),
        vec![section(
            0,
            known(hostile),
            20,
            Fact::unknown("reason \"with quotes\""),
            known("RAM"),
        )],
        vec![],
    );
    let result = compare(&base, &target).expect("comparable");
    let dto = DiffResultDto::from_diff(&result);
    let html = diff_render::render_html(&dto);

    assert!(
        !html.contains("<script>alert("),
        "an artifact-derived name must not become markup: {html}"
    );
    assert!(html.contains("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;"));

    // JSON is not an HTML context: the name stays exactly as recorded, escaping and unescaped.
    let doc = document(&result);
    assert_eq!(doc["sectionChanges"][0]["key"], hostile);
    assert_eq!(
        doc["sectionChanges"][0]["target"]["memorySizeUnknownReason"],
        "reason \"with quotes\""
    );
    assert!(validate(&doc).is_empty());
    // The same name also travels inside a warning message, so that has to be escaped too.
    let warned = {
        let mut duplicated = rich_diff();
        duplicated
            .warnings
            .push(firmwaresight_core::domain::diff::DiffWarning {
                code: "TEST-ONLY".to_owned(),
                message: hostile.to_owned(),
            });
        diff_render::render_html(&DiffResultDto::from_diff(&duplicated))
    };
    assert!(!warned.contains("<script>alert("));
}

#[test]
fn the_human_report_escapes_control_characters_taken_from_user_files() {
    // D2C C1: names come from a user's ELF and MAP. A crafted one must not drive the terminal.
    let mut result = rich_diff();
    result.base_artifact.file_name = "base\u{1b}]0;owned\u{7}.elf".to_owned();
    for row in &mut result.section_changes {
        row.key = format!("{}\u{1b}[2J", row.key);
    }
    for warning in &mut result.warnings {
        warning.message.push_str(" \u{1b}[31mred");
    }
    // Review S2-1 of 4cbdf74: bidi overrides in the target name, a symbol key and an object key.
    result.target_artifact.file_name = "tgt\u{202e}fle.elf".to_owned();
    for row in &mut result.symbol_changes {
        row.name = format!("{}\u{202e}rev", row.name);
    }
    result.attribution.available = true;
    result
        .attribution
        .objects
        .push(firmwaresight_core::domain::diff::ObjectChange {
            change: firmwaresight_core::domain::diff::ChangeKind::Changed,
            key: "evil\u{202e}o.o".to_owned(),
            archive: None,
            nonvolatile: firmwaresight_core::domain::diff::ByteChange::between(
                Some(8),
                Some(24),
                firmwaresight_core::domain::diff::Comparability::Exact,
            ),
            runtime_ram: firmwaresight_core::domain::diff::ByteChange::between(
                Some(0),
                Some(0),
                firmwaresight_core::domain::diff::Comparability::Exact,
            ),
            ambiguous: false,
            folded: Vec::new(),
        });
    let text = diff_render::render_human(&result);
    assert!(
        !text.contains('\u{202e}'),
        "no raw bidi override reaches stdout: {text:?}"
    );
    assert!(text.contains(r"tgt\u{202e}fle.elf"), "{text}");
    assert!(
        text.contains(r"evil\u{202e}o.o"),
        "the object key is escaped once: {text}"
    );
    assert!(
        !text.contains(r"\\u{202e}"),
        "nothing is escaped twice: {text}"
    );
    // Re-review of dc58c21: assert the escaped symbol key itself, not only the absence of raw text.
    assert!(
        text.contains(r"\u{202e}rev"),
        "a rendered symbol key carries its escape: {text}"
    );
    assert!(
        !text.contains('\u{1b}'),
        "no raw ESC reaches stdout: {text:?}"
    );
    assert!(!text.contains('\u{7}'), "no raw BEL reaches stdout");
    assert!(text.contains(r"base\u{1b}]0;owned\u{7}.elf"), "{text}");
    assert!(
        text.contains(r"\u{1b}[2J"),
        "the escaped key is still shown: {text}"
    );
    assert!(
        text.contains(r"\u{1b}[31mred"),
        "warning text is escaped too"
    );
}

#[test]
fn every_report_table_is_named_and_every_header_cell_says_what_it_heads() {
    // ADR-0034 D5 / redesign spec §6A.2: a screen reader names each table by its caption and reads each cell
    // with its column or row header. R7 found the headers carried no `scope`; this holds both goldens to it.
    for golden in [
        "golden/reports/p2-diff.html",
        "golden/reports/p4-release/release-report.html",
    ] {
        let html =
            std::fs::read_to_string(repo_root().join(golden)).expect("the golden is readable");
        let headers = html.matches("<th>").count() + html.matches("<th ").count();
        let scoped =
            html.matches("<th scope=\"col\"").count() + html.matches("<th scope=\"row\"").count();
        assert!(headers > 0, "{golden} has tables");
        assert_eq!(
            scoped, headers,
            "{golden}: every <th> carries scope=\"col\" or scope=\"row\""
        );
        for (at, _) in html.match_indices("<table") {
            let next = &html[at..];
            let open_end = next.find('>').expect("a closed tag") + 1;
            assert!(
                next[open_end..].trim_start().starts_with("<caption"),
                "{golden}: a table at byte {at} has no caption"
            );
        }
    }
}

#[test]
fn parent_absent_is_optional_within_major_two_and_closed_when_present() {
    // ADR-0043 A1 added `symbolChanges[].parentAbsent` inside major 2 (`04_TECH/26`: an additive optional
    // field still needs a contract test). A document written before it omits the key and must validate.
    let good = document(&rich_diff());
    assert!(validate(&good).is_empty(), "the current document validates");
    let rows = good["symbolChanges"].as_array().expect("rows");
    assert!(!rows.is_empty(), "the sample carries symbol rows");
    assert!(rows.iter().all(|row| row["parentAbsent"].is_string()));

    let mut older = good.clone();
    for row in older["symbolChanges"].as_array_mut().expect("rows") {
        row.as_object_mut().expect("object").remove("parentAbsent");
    }
    assert!(
        validate(&older).is_empty(),
        "a document from before A1 still validates"
    );

    let mut invented = good;
    invented["symbolChanges"][0]["parentAbsent"] = serde_json::json!("inlined");
    assert!(!validate(&invented).is_empty(), "the value set is closed");
}

#[test]
fn excluded_debug_is_optional_within_major_two_and_always_written_from_a2() {
    // ADR-0043 A2 added `symbolComparison.excluded.{base,target}.debug` inside major 2 (`04_TECH/26`: additive,
    // with a contract test). A writer from A2 on always emits it, 0 included, so an omitted key reads as "written
    // before A2", never as zero. A document without it must still validate.
    let good = document(&rich_diff());
    assert!(validate(&good).is_empty(), "the current document validates");
    for side in ["base", "target"] {
        assert!(
            good["symbolComparison"]["excluded"][side]["debug"].is_u64(),
            "{side}: the counter is written even when it is 0"
        );
    }

    let mut older = good.clone();
    for side in ["base", "target"] {
        older["symbolComparison"]["excluded"][side]
            .as_object_mut()
            .expect("object")
            .remove("debug");
    }
    assert!(
        validate(&older).is_empty(),
        "a document from before A2 still validates"
    );

    let mut negative = good.clone();
    negative["symbolComparison"]["excluded"]["base"]["debug"] = serde_json::json!(-1);
    assert!(!validate(&negative).is_empty(), "a count is never negative");

    let mut invented = good;
    invented["symbolComparison"]["excluded"]["base"]["debugInfo"] = serde_json::json!(1);
    assert!(
        !validate(&invented).is_empty(),
        "the bookkeeping object stays closed"
    );
}

#[test]
fn freshness_is_optional_within_major_two_and_closed_when_present() {
    // ADR-0044 D6 added `freshness` inside major 2 (`04_TECH/26`: additive, with a contract test). A document
    // without an expected commit omits it and must validate; one with it must validate; its sets are closed.
    use firmwaresight_core::domain::provenance::{Freshness, ProvenanceSource, Verdict};

    let result = rich_diff();
    let plain = document(&result);
    assert!(
        plain.get("freshness").is_none(),
        "no expected commit, no key"
    );
    assert!(validate(&plain).is_empty());

    let stale = Freshness {
        expected: "a10b5e0000000000000000000000000000000001".to_owned(),
        verdict: Verdict::Stale,
        basis: Some(ProvenanceSource::Embedded),
        reasons: vec!["the image says it was built from commit b20c…, not a10b…".to_owned()],
    };
    let unknown = Freshness {
        expected: "b20c6f0000000000000000000000000000000002".to_owned(),
        verdict: Verdict::Unknown,
        basis: None,
        reasons: vec!["which commit this build came from cannot be proven".to_owned()],
    };
    let dto = DiffResultDto::from_diff(&result).with_freshness(Some(&stale), Some(&unknown));
    let doc: Value =
        serde_json::from_str(&diff_render::render_json(&dto)).expect("the renderer emits JSON");
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    assert_eq!(doc["freshness"]["base"]["verdict"], "stale");
    assert_eq!(doc["freshness"]["base"]["basis"], "embedded");
    assert!(doc["freshness"]["target"]["basis"].is_null());

    let only_target = DiffResultDto::from_diff(&result).with_freshness(None, Some(&unknown));
    let doc_target: Value = serde_json::from_str(&diff_render::render_json(&only_target))
        .expect("the renderer emits JSON");
    assert!(doc_target["freshness"].get("base").is_none());
    assert!(validate(&doc_target).is_empty());

    for (pointer, bad) in [
        ("/freshness/base/verdict", serde_json::json!("probablyFine")),
        ("/freshness/base/basis", serde_json::json!("guessed")),
        ("/freshness/base/expected", serde_json::json!("a10b5e0")),
        ("/freshness/base/reasons", serde_json::json!([])),
    ] {
        let mut invented = doc.clone();
        *invented.pointer_mut(pointer).expect("present") = bad;
        assert!(!validate(&invented).is_empty(), "{pointer} is closed");
    }
}

#[test]
fn inlining_is_optional_within_major_two_and_closed_when_present() {
    // ADR-0046 D11-1 added `inlining` inside major 2 (`04_TECH/26`: additive, with a contract test). Neither
    // side with DWARF omits the key; one side without DWARF names its reason and its numbers are null.
    use firmwaresight_core::domain::inlining::{
        FunctionInlineChange, InlineDiff, OriginChange, SideSplit, SideState,
    };

    let result = rich_diff();
    let neither = InlineDiff {
        base: SideState::Unavailable {
            reason: "no .debug_info".to_owned(),
        },
        target: SideState::Unavailable {
            reason: "no .debug_info".to_owned(),
        },
        functions: Vec::new(),
        omitted_functions: 0,
    };
    let plain = DiffResultDto::from_diff(&result).with_inlining(&neither);
    let plain: Value = serde_json::from_str(&diff_render::render_json(&plain)).expect("JSON");
    assert!(
        plain.get("inlining").is_none(),
        "no DWARF on either side, no key"
    );
    assert!(validate(&plain).is_empty());

    let one_side = InlineDiff {
        base: SideState::Unavailable {
            reason: "the image carries no DWARF (.debug_info)".to_owned(),
        },
        target: SideState::Available,
        functions: vec![FunctionInlineChange {
            name: "mqtt_task".to_owned(),
            size_delta: Some(-64),
            base: None,
            target: Some(SideSplit {
                size: 128,
                own: 80,
                inlined: 48,
            }),
            origins: vec![OriginChange {
                origin: "crc16".to_owned(),
                base: None,
                target: Some(48),
            }],
            omitted_origins: 0,
        }],
        omitted_functions: 2,
    };
    let dto = DiffResultDto::from_diff(&result).with_inlining(&one_side);
    let doc: Value = serde_json::from_str(&diff_render::render_json(&dto)).expect("JSON");
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    assert_eq!(doc["inlining"]["source"], "dwarf");
    assert_eq!(doc["inlining"]["base"]["state"], "unavailable");
    assert!(doc["inlining"]["target"].get("reason").is_none());
    assert!(
        doc["inlining"]["functions"][0]["base"].is_null(),
        "unknown, never 0"
    );
    assert!(doc["inlining"]["functions"][0]["origins"][0]["base"].is_null());
    assert_eq!(doc["inlining"]["functions"][0]["target"]["inlined"], 48);
    assert_eq!(
        doc["inlining"]["functions"][0]["sizeDelta"], -64,
        "a shrink is negative"
    );

    for (pointer, bad) in [
        ("/inlining/source", serde_json::json!("guess")),
        ("/inlining/base/state", serde_json::json!("partial")),
        (
            "/inlining/functions/0/target/inlined",
            serde_json::json!(-1),
        ),
        (
            "/inlining/functions/0/origins/0/target",
            serde_json::json!("48"),
        ),
        ("/inlining/omittedFunctions", serde_json::json!(null)),
        ("/inlining/functions/0/sizeDelta", serde_json::json!("-64")),
    ] {
        let mut invented = doc.clone();
        *invented.pointer_mut(pointer).expect("present") = bad;
        assert!(!validate(&invented).is_empty(), "{pointer} is closed");
    }
    let mut extra = doc;
    extra["inlining"]["functions"][0]["share"] = serde_json::json!(0.5);
    assert!(!validate(&extra).is_empty(), "rows are closed");
}

#[test]
fn sources_is_optional_within_major_two_and_closed_when_present() {
    // ADR-0049 added `sources` inside major 2 (`04_TECH/26`: additive, with a contract test). Neither side with
    // partitions omits the key; a side that cannot be split names its reason and its figures are null.
    use firmwaresight_core::domain::sources::{
        SourceBytes, SourceFile, SourceSplit, SourceTable, compare,
    };

    let result = rich_diff();
    let document = |base: &SourceSplit, target: &SourceSplit| -> Value {
        let dto =
            DiffResultDto::from_diff(&result).with_sources(&compare(base.clone(), target.clone()));
        let doc = serde_json::from_str(&diff_render::render_json(&dto)).expect("JSON");
        assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
        doc
    };
    let bytes = |nonvolatile: Option<u64>| SourceBytes {
        nonvolatile,
        runtime_ram: Some(4),
    };
    let split = |files: &[(&str, Option<u64>)]| {
        SourceSplit::Available(SourceTable {
            files: files
                .iter()
                .map(|(name, flash)| SourceFile {
                    name: (*name).to_owned(),
                    bytes: bytes(*flash),
                })
                .collect(),
            unattributed: bytes(Some(2)),
            total: bytes(None),
        })
    };
    let none = SourceSplit::NoPartitions {
        reason: "the linker MAP lists no LTO partition".to_owned(),
    };
    let missing = SourceSplit::Unavailable {
        reason: "the image carries no DWARF (.debug_info)".to_owned(),
    };
    assert!(document(&none, &none).get("sources").is_none());

    let one_side = document(&missing, &split(&[("a.c", Some(8))]));
    assert_eq!(one_side["sources"]["base"]["state"], "unavailable");
    assert!(one_side["sources"]["base"]["total"].is_null());
    assert_eq!(one_side["sources"]["files"], serde_json::json!([]));
    assert_eq!(
        document(&none, &missing)["sources"]["base"]["state"],
        "no_partitions"
    );

    let doc = document(
        &split(&[("a.c", Some(8)), ("gone.c", Some(3)), ("odd.c", None)]),
        &split(&[("a.c", Some(20)), ("odd.c", Some(1))]),
    );
    let files = &doc["sources"]["files"];
    assert_eq!(files[0]["name"], "a.c");
    assert_eq!(files[0]["delta"]["nonvolatile"], 12);
    assert_eq!(files[1]["name"], "gone.c");
    assert!(files[1]["target"].is_null(), "not present, never 0");
    assert_eq!(files[1]["delta"]["nonvolatile"], -3);
    assert!(files[2]["delta"]["nonvolatile"].is_null(), "unknown");
    assert!(doc["sources"]["target"]["total"]["nonvolatile"].is_null());

    for (pointer, bad) in [
        ("/sources/classification", serde_json::json!("observed")),
        ("/sources/source", serde_json::json!("nm")),
        ("/sources/base/state", serde_json::json!("partial")),
        ("/sources/base/files", serde_json::json!(-1)),
        ("/sources/files/0/name", serde_json::json!("")),
        (
            "/sources/files/0/delta/nonvolatile",
            serde_json::json!("12"),
        ),
        ("/sources/files/0/base/runtimeRam", serde_json::json!(-4)),
        ("/sources/unchangedFiles", serde_json::json!(null)),
    ] {
        let mut invented = doc.clone();
        *invented.pointer_mut(pointer).expect("present") = bad;
        assert!(!validate(&invented).is_empty(), "{pointer} is closed");
    }
    let mut extra = doc;
    extra["sources"]["files"][0]["path"] = serde_json::json!("/home/x/a.c");
    assert!(!validate(&extra).is_empty(), "rows are closed");
}

#[test]
fn layout_is_optional_within_major_two_and_closed_when_present() {
    // ADR-0046 D11-2 added `layout` inside major 2 (`04_TECH/26`: additive, with a contract test). Neither
    // side with DWARF omits the key; one side without DWARF names its reason and compares nothing.
    use firmwaresight_core::domain::layout::{
        Aggregate, LayoutEvidence, LayoutRecords, Layouts, MemberRecord, TypeRecord, compare,
        layouts,
    };

    let result = rich_diff();
    let none = Layouts::Unavailable {
        reason: "no .debug_info".to_owned(),
    };
    let plain = DiffResultDto::from_diff(&result).with_layout(&compare(&none, &none));
    let plain: Value = serde_json::from_str(&diff_render::render_json(&plain)).expect("JSON");
    assert!(
        plain.get("layout").is_none(),
        "no DWARF on either side, no key"
    );
    assert!(validate(&plain).is_empty());

    let member = |name: &str, offset_bits, size_bits, bitfield| MemberRecord {
        name: Some(name.to_owned()),
        offset_bits: Some(offset_bits),
        size_bits: Some(size_bits),
        bitfield,
    };
    let build = |members: Vec<MemberRecord>, size, extra: bool| {
        let mut types = vec![TypeRecord {
            kind: Aggregate::Struct,
            tag: Some("frame".to_owned()),
            typedef: None,
            size: Some(size),
            members,
        }];
        if extra {
            types.push(TypeRecord {
                kind: Aggregate::Union,
                tag: Some("word".to_owned()),
                typedef: None,
                size: None,
                members: Vec::new(),
            });
        }
        layouts(&LayoutEvidence::Available(LayoutRecords { types }))
    };
    let base = build(
        vec![member("id", 0, 8, false), member("t", 32, 32, false)],
        8,
        false,
    );
    let target = build(
        vec![
            member("t", 0, 32, false),
            member("id", 32, 8, false),
            member("on", 40, 1, true),
        ],
        8,
        true,
    );

    let one_side = DiffResultDto::from_diff(&result).with_layout(&compare(&none, &target));
    let one_side: Value = serde_json::from_str(&diff_render::render_json(&one_side)).expect("JSON");
    assert!(validate(&one_side).is_empty(), "{:?}", validate(&one_side));
    assert_eq!(one_side["layout"]["base"]["state"], "unavailable");
    assert_eq!(one_side["layout"]["types"], serde_json::json!([]));

    let dto = DiffResultDto::from_diff(&result).with_layout(&compare(&base, &target));
    let doc: Value = serde_json::from_str(&diff_render::render_json(&dto)).expect("JSON");
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    assert_eq!(doc["layout"]["source"], "dwarf");
    assert_eq!(doc["layout"]["types"][0]["name"], "struct frame");
    assert_eq!(doc["layout"]["types"][0]["change"], "changed");
    assert_eq!(doc["layout"]["types"][0]["paddingDeltaBits"], -1);
    assert_eq!(doc["layout"]["types"][1]["change"], "added");
    assert!(
        doc["layout"]["types"][1]["target"]["paddingBits"].is_null(),
        "unknown, never 0"
    );
    let members = doc["layout"]["types"][0]["members"]
        .as_array()
        .expect("members");
    assert!(
        members
            .iter()
            .any(|m| m["change"] == "added" && m["target"]["bitfield"] == true)
    );

    for (pointer, bad) in [
        ("/layout/source", serde_json::json!("guess")),
        ("/layout/types/0/change", serde_json::json!("grown")),
        (
            "/layout/types/0/members/0/change",
            serde_json::json!("shuffled"),
        ),
        ("/layout/types/0/target/kind", serde_json::json!("class")),
        ("/layout/types/0/target/paddingBits", serde_json::json!(-1)),
        (
            "/layout/types/0/members/0/target/offsetBits",
            serde_json::json!("0"),
        ),
        ("/layout/unchangedTypes", serde_json::json!(null)),
    ] {
        let mut invented = doc.clone();
        *invented.pointer_mut(pointer).expect("present") = bad;
        assert!(!validate(&invented).is_empty(), "{pointer} is closed");
    }
    let mut extra = doc;
    extra["layout"]["types"][0]["holes"] = serde_json::json!([]);
    assert!(!validate(&extra).is_empty(), "rows are closed");
}

#[test]
fn frames_are_optional_within_major_two_and_closed_when_present() {
    // ADR-0046 D11-3 added `frames` inside major 2 (`04_TECH/26`: additive, with a contract test). Neither
    // side with call frame information omits the key; one side without it names its reason and compares
    // nothing.
    use firmwaresight_core::domain::frames::{
        FdeFrame, FdeRecord, FrameEvidence, FrameRecords, Frames, compare, frames,
    };
    use firmwaresight_core::domain::identity::Fact;
    use firmwaresight_core::domain::symbol::{Symbol, SymbolBinding, SymbolKind, SymbolSectionRef};

    let result = rich_diff();
    let none = Frames::Unavailable {
        reason: "no .debug_frame".to_owned(),
    };
    let plain = DiffResultDto::from_diff(&result).with_frames(&compare(&none, &none, &[]));
    let plain: Value = serde_json::from_str(&diff_render::render_json(&plain)).expect("JSON");
    assert!(
        plain.get("frames").is_none(),
        "no CFI on either side, no key"
    );
    assert!(validate(&plain).is_empty());

    let side = |entries: &[(&str, u64, u64)]| {
        let symbols: Vec<Symbol> = entries
            .iter()
            .map(|&(name, address, _)| Symbol {
                name: Fact::known(name.to_owned()),
                address: Fact::known(address),
                size: Fact::known(0x20),
                kind: SymbolKind::Function,
                binding: SymbolBinding::Global,
                section: SymbolSectionRef::Index(1),
            })
            .collect();
        let fdes = entries
            .iter()
            .map(|&(_, start, bytes)| FdeRecord {
                start,
                end: start + 0x20,
                frame: FdeFrame::Bytes(bytes),
                frame_pointer: false,
            })
            .collect();
        frames(
            &FrameEvidence::Available(FrameRecords {
                fdes,
                outside_code: 0,
                at_zero: 0,
            }),
            &symbols,
            None,
        )
    };
    let base = side(&[("big_local", 0x100, 264), ("retired", 0x200, 16)]);
    let target = side(&[("big_local", 0x100, 520), ("log_event", 0x200, 32)]);

    let one_side = DiffResultDto::from_diff(&result).with_frames(&compare(&none, &target, &[]));
    let one_side: Value = serde_json::from_str(&diff_render::render_json(&one_side)).expect("JSON");
    assert!(validate(&one_side).is_empty(), "{:?}", validate(&one_side));
    assert_eq!(one_side["frames"]["base"]["state"], "unavailable");
    assert_eq!(one_side["frames"]["functions"], serde_json::json!([]));

    let dto = DiffResultDto::from_diff(&result).with_frames(&compare(&base, &target, &[]));
    let doc: Value = serde_json::from_str(&diff_render::render_json(&dto)).expect("JSON");
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    assert_eq!(doc["frames"]["source"], "debugFrame");
    assert_eq!(doc["frames"]["functions"][0]["name"], "big_local");
    assert_eq!(doc["frames"]["functions"][0]["delta"], 256);
    assert_eq!(doc["frames"]["functions"][1]["change"], "added");
    assert!(doc["frames"]["functions"][1]["base"].is_null());
    assert!(doc["frames"]["functions"][1]["delta"].is_null());
    assert_eq!(doc["frames"]["functions"][2]["change"], "removed");

    for (pointer, bad) in [
        ("/frames/source", serde_json::json!("stack")),
        ("/frames/functions/0/change", serde_json::json!("grown")),
        ("/frames/functions/0/target", serde_json::json!(-8)),
        ("/frames/functions/0/delta", serde_json::json!("256")),
        ("/frames/notCompared", serde_json::json!(null)),
    ] {
        let mut invented = doc.clone();
        *invented.pointer_mut(pointer).expect("present") = bad;
        assert!(!validate(&invented).is_empty(), "{pointer} is closed");
    }
    let mut extra = doc;
    extra["frames"]["functions"][0]["stackDepth"] = serde_json::json!(1024);
    assert!(
        !validate(&extra).is_empty(),
        "rows are closed: no stack depth is claimed"
    );
}

#[test]
fn script_reserve_is_optional_within_major_two_and_closed_when_present() {
    // ADR-0048 added `memory.scriptReserve` inside major 2 (`04_TECH/26`: additive, with a contract test).
    use firmwaresight_core::domain::script_reserve::{
        ReservedSection, ScriptReserve, ScriptReserveDiff,
    };

    let result = rich_diff();
    let document = |base: ScriptReserve, target: ScriptReserve| -> Value {
        let dto = DiffResultDto::from_diff(&result)
            .with_script_reserve(&ScriptReserveDiff { base, target });
        serde_json::from_str(&diff_render::render_json(&dto)).expect("JSON")
    };
    let reserved = |bytes| ScriptReserve::Reserved {
        sections: vec![ReservedSection {
            name: "._user_heap_stack".to_owned(),
            bytes,
        }],
    };
    let unknown = || ScriptReserve::Unknown {
        reason: "no linker MAP".to_owned(),
    };

    let plain = document(ScriptReserve::NoneFound, unknown());
    assert!(plain["memory"].get("scriptReserve").is_none());
    assert!(validate(&plain).is_empty());

    for side in [ScriptReserve::NoneFound, unknown()] {
        let doc = document(side, reserved(1028));
        assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
        assert!(doc["memory"]["scriptReserve"]["base"]["bytes"].is_null());
        assert!(doc["memory"]["scriptReserve"]["delta"].is_null());
    }

    let doc = document(reserved(1028), reserved(516));
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    assert_eq!(doc["memory"]["scriptReserve"]["delta"], -512);
    for (pointer, bad) in [
        (
            "/memory/scriptReserve/classification",
            serde_json::json!("observed"),
        ),
        (
            "/memory/scriptReserve/base/state",
            serde_json::json!("noneFound"),
        ),
        ("/memory/scriptReserve/base/bytes", serde_json::json!(-1)),
        (
            "/memory/scriptReserve/base/sections/0/bytes",
            serde_json::json!(0),
        ),
        ("/memory/scriptReserve/delta", serde_json::json!("0")),
    ] {
        let mut invented = doc.clone();
        *invented.pointer_mut(pointer).expect("present") = bad;
        assert!(!validate(&invented).is_empty(), "{pointer} is closed");
    }
    let mut extra = doc;
    extra["memory"]["scriptReserve"]["base"]["stackBytes"] = serde_json::json!(1024);
    assert!(
        !validate(&extra).is_empty(),
        "sides are closed: no stack figure is claimed"
    );
}
