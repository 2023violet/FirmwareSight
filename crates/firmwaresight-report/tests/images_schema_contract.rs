//! The contract test for `schemas/images.schema.json` (ADR-0045 D6, `04_TECH/26`).
//!
//! The envelope is checked here with the rows' documents reduced to what the envelope promises. Real
//! documents from real images are validated end to end by `apps/cli/tests/images_cli.rs`, through the same
//! `schemas::validate_images` this file exercises.

use firmwaresight_report::images::{
    IMAGES_SCHEMA_ID, ImageRow, ImageStatus, ImagesVerb, document_json,
};
use firmwaresight_report::schema_check;
use firmwaresight_report::schemas::{self, IMAGES};
use serde_json::{Value, json};

fn envelope_errors(doc: &Value) -> Vec<String> {
    schema_check::validate(&schemas::parse(IMAGES), doc)
        .into_iter()
        .map(|failure| failure.to_string())
        .collect()
}

fn doc(rows: Value) -> Value {
    json!({ "schema": IMAGES_SCHEMA_ID, "schemaVersion": 1, "verb": "diff", "images": rows })
}

#[test]
fn every_status_needs_what_it_promises() {
    let fine = doc(json!([
        { "name": "a", "fileName": "a.elf", "status": "ok", "document": {} },
        { "name": "b", "fileName": "b.elf", "status": "missing", "reason": "not built" },
        { "name": "c", "fileName": "c.elf", "status": "noBaseline", "reason": "new", "analysis": {} },
        { "name": "d", "fileName": "d.elf", "status": "configMismatch", "reason": "res-g", "document": {} },
        { "name": "e", "fileName": "e.elf", "status": "unchanged", "analysis": {} }
    ]));
    assert!(
        envelope_errors(&fine).is_empty(),
        "{:?}",
        envelope_errors(&fine)
    );

    for row in [
        json!({ "name": "a", "fileName": "a.elf", "status": "ok" }),
        json!({ "name": "a", "fileName": "a.elf", "status": "unreadable" }),
        json!({ "name": "a", "fileName": "a.elf", "status": "noBaseline", "reason": "new" }),
        json!({ "name": "a", "fileName": "a.elf", "status": "unchanged" }),
        json!({ "name": "a", "fileName": "a.elf", "status": "configMismatch", "document": {} }),
        json!({ "name": "a b", "fileName": "a.elf", "status": "missing", "reason": "x" }),
        json!({ "name": "a", "fileName": "a.elf", "status": "skipped", "reason": "x" }),
        json!({ "name": "a", "fileName": "a.elf", "status": "missing", "reason": "x", "path": "/home" }),
    ] {
        let broken = doc(json!([row.clone()]));
        assert!(!envelope_errors(&broken).is_empty(), "accepted {row}");
    }
}

#[test]
fn the_envelope_is_closed_and_names_its_major() {
    let mut extra = doc(json!([]));
    extra["root"] = json!("/build");
    assert!(!envelope_errors(&extra).is_empty());
    let mut unknown = doc(json!([]));
    unknown["verb"] = json!("release");
    assert!(!envelope_errors(&unknown).is_empty());
}

fn gate_doc(rows: Value) -> Value {
    json!({ "schema": IMAGES_SCHEMA_ID, "schemaVersion": 1, "verb": "gate", "images": rows })
}

#[test]
fn a_gate_row_that_was_read_is_judged_whatever_its_baseline() {
    // ADR-0045 D4: a gate image with no baseline, or the same bytes as its baseline, still has its own Gate.
    let fine = gate_doc(json!([
        { "name": "a", "fileName": "a.elf", "status": "ok", "document": {} },
        { "name": "b", "fileName": "b.elf", "status": "noBaseline", "reason": "new", "document": {} },
        { "name": "c", "fileName": "c.elf", "status": "unchanged", "document": {} },
        { "name": "d", "fileName": "d.elf", "status": "missing", "reason": "not built" }
    ]));
    assert!(
        envelope_errors(&fine).is_empty(),
        "{:?}",
        envelope_errors(&fine)
    );
    for row in [
        json!({ "name": "b", "fileName": "b.elf", "status": "noBaseline", "reason": "new", "analysis": {} }),
        json!({ "name": "c", "fileName": "c.elf", "status": "unchanged", "analysis": {} }),
    ] {
        let broken = gate_doc(json!([row.clone()]));
        assert!(!envelope_errors(&broken).is_empty(), "accepted {row}");
    }
}

#[test]
fn a_gate_row_document_is_checked_against_gate_results() {
    let broken = gate_doc(json!([
        { "name": "a", "fileName": "a.elf", "status": "ok", "document": { "schema_version": 1 } }
    ]));
    let failures = schemas::validate_images(&broken);
    assert!(!failures.is_empty());
    assert!(
        failures
            .iter()
            .all(|failure| failure.path.starts_with("$.images[0].document")),
        "{failures:?}"
    );
}

#[test]
fn a_row_document_is_checked_against_its_own_contract_with_the_row_s_pointer() {
    let broken = doc(json!([
        { "name": "a", "fileName": "a.elf", "status": "ok", "document": { "schemaVersion": 2 } }
    ]));
    let failures = schemas::validate_images(&broken);
    assert!(!failures.is_empty());
    assert!(
        failures
            .iter()
            .all(|failure| failure.path.starts_with("$.images[0].document")),
        "{failures:?}"
    );
}

#[test]
fn the_rendered_document_satisfies_the_envelope() {
    let rows = [ImageRow::unjudged(
        "boot",
        "boot.elf",
        ImageStatus::Missing,
        "the declared ELF is not under the root".to_owned(),
    )];
    let rendered: Value =
        serde_json::from_str(&document_json(ImagesVerb::Analyze, &rows)).expect("json");
    assert!(schemas::validate_images(&rendered).is_empty());
}
