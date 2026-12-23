//! The contract test for `schemas/project-accepted.schema.json` (ADR-0047): the published shape of
//! `firmwaresight-accepted.toml` and the loader that reads it agree, and where the loader is stricter the
//! difference is named here.

use std::path::Path;

use firmwaresight_project::accepted::parse_accepted;
use firmwaresight_report::schema_check;
use serde_json::{Value, json};

/// ADR-0047 D1's example, with both optional keys in use.
const EXAMPLE: &str = r#"schema_version = 1

[[accepted]]
rule = "diff.growth"
flash = { base = 122760, target = 124008, threshold = 1024 }   # +1248 B
by = "Project owner"
date = "2026-12-15"
reason = "UART P1/P2: version and table fingerprint, batch read, telemetry push"

[[accepted]]
rule = "diff.growth"
image = "res-default"
flash = { base = 0, target = 1, threshold = 0 }
ram = { base = 14956, target = 21116, threshold = 512 }
by = "Project owner"
date = "2026-12-15"
reason = "why"
"#;

fn schema() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/firmwaresight-project lives at <root>/crates/<name>")
        .join("schemas/project-accepted.schema.json");
    serde_json::from_str(&std::fs::read_to_string(&path).expect("the schema is committed"))
        .expect("the schema parses")
}

fn document(text: &str) -> Value {
    serde_json::to_value(text.parse::<toml::Table>().expect("TOML")).expect("JSON")
}

#[test]
fn the_schema_is_the_stable_urn_at_major_one() {
    let schema = schema();
    assert_eq!(
        schema["$id"],
        json!("urn:firmwaresight:schema:project-accepted:1")
    );
    assert_eq!(schema["properties"]["schema_version"]["const"], json!(1));
}

#[test]
fn the_contract_and_the_loader_accept_the_same_files() {
    for text in [EXAMPLE, "schema_version = 1\n"] {
        let failures = schema_check::validate(&schema(), &document(text));
        assert!(failures.is_empty(), "{failures:?}");
        parse_accepted(text).expect("the loader reads what the contract describes");
    }
}

#[test]
fn the_contract_and_the_loader_refuse_the_same_mistakes() {
    for (from, to) in [
        ("schema_version = 1", "schema_version = 2"),
        ("schema_version = 1", "schema_version = 1\nexpires = true"),
        ("image = \"res-default\"", "image = \"a b\""),
        ("image = \"res-default\"", "commit = \"abc\""),
        ("rule = \"diff.growth\"", "rule = \"memory.flash_budget\""),
        ("by = \"Project owner\"\n", ""),
        ("by = \"Project owner\"", "by = \"\""),
        ("reason = \"why\"", "reason = \"\""),
        ("date = \"2026-12-15\"", "date = \"15 December\""),
        ("threshold = 512 }", "threshold = 512, upto = true }"),
        (", threshold = 512 }", " }"),
        ("base = 14956", "base = -1"),
        (
            "flash = { base = 122760, target = 124008, threshold = 1024 }",
            "",
        ),
    ] {
        assert!(EXAMPLE.contains(from), "{from}");
        let text = EXAMPLE.replace(from, to);
        assert!(
            !schema_check::validate(&schema(), &document(&text)).is_empty(),
            "the contract accepted {to:?} for {from:?}"
        );
        assert!(
            parse_accepted(&text).is_err(),
            "the loader accepted {to:?} for {from:?}"
        );
    }
}

#[test]
fn the_loader_is_the_stricter_of_the_two_where_a_schema_cannot_say_it() {
    for (from, to) in [
        ("target = 21116", "target = 15468"),
        ("date = \"2026-12-15\"", "date = \"2026-02-30\""),
        ("by = \"Project owner\"", "by = \"  \""),
        ("reason = \"why\"\n", "reason = \"why\"\n#"),
    ] {
        let mut text = EXAMPLE.replace(from, to);
        if to.ends_with('#') {
            // The second entry again.
            let second = EXAMPLE.rfind("[[accepted]]").expect("an entry");
            text.push('\n');
            text.push_str(&EXAMPLE[second..]);
        }
        let failures = schema_check::validate(&schema(), &document(&text));
        assert!(failures.is_empty(), "{to:?}: {failures:?}");
        assert!(parse_accepted(&text).is_err(), "{to:?}");
    }
}
