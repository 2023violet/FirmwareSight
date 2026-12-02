//! The D10b provenance fixtures (ADR-0044 D2), read through the shipped pipeline.
//!
//! Each fixture is `fixtures/elf/lto/nolto/firmware.elf` plus one `.fwsight.provenance` section, so these
//! tests also prove the section changes nothing the snapshot measures.

use std::path::PathBuf;

use firmwaresight_artifact::pipeline::{self, AnalysisRequest};
use firmwaresight_core::domain::provenance::{EmbeddedProvenance, ProvenanceSource};

const COMMIT_A: &str = "a10b5e0000000000000000000000000000000001";
const COMMIT_B: &str = "b20c6f0000000000000000000000000000000002";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("crate sits two levels under the workspace root")
        .to_path_buf()
}

fn analyze(relative: &str) -> pipeline::Analysis {
    let path = repo_root().join(relative);
    assert!(
        path.exists(),
        "missing committed fixture: {}",
        path.display()
    );
    pipeline::analyze(&AnalysisRequest::new(path))
        .unwrap_or_else(|err| panic!("{relative} must analyze: {err}"))
}

fn variant(name: &str) -> pipeline::Analysis {
    analyze(&format!("fixtures/elf/provenance/{name}/firmware.elf"))
}

#[test]
fn an_image_without_the_section_has_none() {
    let plain = analyze("fixtures/elf/lto/nolto/firmware.elf");
    assert_eq!(plain.provenance, EmbeddedProvenance::Absent);
}

#[test]
fn the_clean_image_names_its_commit_and_configuration() {
    let clean = variant("clean");
    let record = clean.provenance.record().expect("the section is present");
    assert_eq!(record.source, ProvenanceSource::Embedded);
    assert_eq!(record.commit, COMMIT_A);
    assert_eq!(record.dirty, Some(false));
    assert_eq!(record.config.as_deref(), Some("res-default"));
}

#[test]
fn the_dirty_and_other_images_say_so() {
    let dirty = variant("dirty");
    assert_eq!(dirty.provenance.record().map(|r| r.dirty), Some(Some(true)));
    let other = variant("other");
    assert_eq!(
        other.provenance.record().map(|r| r.commit.as_str()),
        Some(COMMIT_B)
    );
}

#[test]
fn a_prefix_is_malformed_not_a_commit() {
    let malformed = variant("malformed");
    match malformed.provenance {
        EmbeddedProvenance::Malformed(reason) => assert!(reason.contains("full 40- or 64")),
        other => panic!("expected malformed, got {other:?}"),
    }
}

#[test]
fn the_section_changes_no_measured_byte_and_keeps_the_toolchain_fingerprint() {
    let plain = analyze("fixtures/elf/lto/nolto/firmware.elf");
    let clean = variant("clean");
    assert_eq!(
        plain.memory.nonvolatile, clean.memory.nonvolatile,
        "Flash must not change"
    );
    assert_eq!(
        plain.memory.runtime_ram, clean.memory.runtime_ram,
        "RAM must not change"
    );
    let fingerprint = plain
        .toolchain_sha256
        .as_deref()
        .expect("GCC writes .comment");
    assert_eq!(fingerprint.len(), 64);
    assert_eq!(clean.toolchain_sha256.as_deref(), Some(fingerprint));
}
