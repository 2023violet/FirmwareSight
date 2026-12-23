//! FirmwareSight project boundary: `firmwaresight.toml`, workspace provenance, the deterministic
//! fingerprints a Gate run is identified by, and the Release Bundle's publication engine.
//!
//! ADR-0027 authorizes this crate and fixes its edges. It reads the outside world — a config file, a
//! release-notes file, a read-only `git` process — and hands `firmwaresight-core` plain facts. It never
//! decides what a fact means: no Gate rule, no state, no severity and no aggregate is computed here,
//! because the CLI and the desktop must get the same answer from the same input.
//!
//! ```text
//! firmwaresight.toml ─┐
//! project files      ─┤ firmwaresight-project      firmwaresight-core
//! system git (ro)    ─┘ facts + fingerprints  ──▶  rule evaluation  ──▶  GateRun
//!                            │
//!                            └──▶ bundle staging ──▶ <bundle-root>/
//! ```
//!
//! The bundle engine is the one part of this crate that writes rather than reads, and it is here for a
//! reason: `firmwaresight-report` composes the portable bytes, while the CLI and the desktop have to stage,
//! publish, swap and verify them through *one* engine (prompt §35). A crate that already opens files, runs
//! Git and owns `sha2` is the only place that engine can live without a sixth crate (§65).
//!
//! What this crate must not do, stated because each one has a real temptation behind it: depend on
//! Tauri, SQLite or Tokio; parse a firmware artifact; implement a Gate rule; build a UI; reach the
//! network; or surface the project root, which is a host path (`AGENTS.md` 3, 6, 7).

#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod accepted;
pub mod bundle;
pub mod config;
pub mod error;
pub mod evidence;
pub mod fingerprint;
pub mod git;
pub mod readiness;
pub mod version;

pub use accepted::{
    ACCEPTED_FILE_NAME, ACCEPTED_SCHEMA_VERSION, AcceptedEntry, MAX_ACCEPTED, MAX_ACCEPTED_BYTES,
    entry_to_complete, load_accepted,
};
pub use bundle::{
    BundleAcceptance, BundleError, BundleOutcome, BundlePlan, BundlePreview, BundleRequest,
    BundleVerification, FileRole, PlannedFile, is_recognizable_bundle, prepare,
    prepare_with_attachments, verify_bundle,
};
pub use config::{
    CONFIG_FILE_NAME, ImageEntry, LoadedProject, MAX_IMAGES, ProjectConfig,
    REQUIRED_ARTIFACT_VOCABULARY, SUPPORTED_SCHEMA_VERSION, to_gate_policy,
};
pub use error::ProjectError;
pub use evidence::{
    AttachmentError, AttachmentSelection, FOOTPRINT_EVIDENCE_FIELDS, GateRunRequest,
    ReleaseAttachment, SnapshotFacts, build_context, build_context_with_attachments,
    declared_kind_for_path, footprint_evidence_id, observe_attachment, observe_release_notes,
};
pub use fingerprint::{policy_sha256, run_id};
pub use git::{GitObservation, GitProbe};
pub use readiness::{
    DeclaredArtifact, HIDDEN_PROJECT_DISPLAY_NAME, MAX_PROJECT_DISPLAY_CHARS, ProjectReadiness,
    ReadinessGit, ReadinessNotes, inspect_project, safe_project_display_name,
};

#[cfg(test)]
mod fixtures;
