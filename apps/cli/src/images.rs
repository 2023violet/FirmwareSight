//! `--images` (ADR-0045): `analyze`, `diff` and `gate` over every `[[images]]` entry of `firmwaresight.toml`.
//!
//! Each image goes through exactly the single-image pipeline (`pipeline::analyze`, Core `compare`, Core
//! `assess`), one after another in config order, and at most one image's two analyses are alive at a time.
//! A file that is not there or cannot be read is a fact about that image, not the end of the run: every
//! image is processed and every output written before the exit code is chosen (ADR-0045 D7).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use firmwaresight_artifact::intake::GuardConfig;
use firmwaresight_artifact::pipeline::{self, AnalysisRequest};
use firmwaresight_core::domain::diff::{DiffError, DiffSnapshotInput, compare};
use firmwaresight_core::domain::gate::{EffectiveSeverity, GateGrowthFacts};
use firmwaresight_core::domain::provenance::{
    self, BuildProvenance, Freshness, ProvenanceRecord, ProvenanceSource, Verdict,
};
use firmwaresight_core::domain::script_reserve::{ScriptReserve, ScriptReserveDiff};
use firmwaresight_project::evidence::{
    GateRunRequest, SnapshotFacts, build_context_with_attachments, growth_facts,
    growth_facts_same_bytes, observe_release_notes,
};
use firmwaresight_project::{GitProbe, ImageEntry, LoadedProject, run_id};
use firmwaresight_report::images::{self, ImageRow, ImageStatus, ImagesVerb};
use firmwaresight_report::{
    AnalyzeResultDto, DiffResultDto, GateResultsDto, diff_render, gate_render, junit, markdown,
    render,
};
use firmwaresight_storage::StoredImage;

use super::acceptance::Acceptances;
use super::{
    AnalyzeArgs, DiffArgs, EXIT_OK, EXIT_PARSE_IMPORT, EXIT_STALE_BASELINE, EXIT_USAGE, GateArgs,
    SAME_DESTINATION, build_provenance, file_name, frames, gate_exit_code, git_state, inline,
    layout, map_state, open_store, outputs_collide, record, report_config_error,
    report_export_error, report_recorded_provenance, severity_of, sources, store_failure,
    write_export, write_markdown,
};

/// The project and the entries a run covers, in config order.
struct Selection {
    project: LoadedProject,
    entries: Vec<ImageEntry>,
}

/// Load the project and pick the entries `--image` names, or all of them. A config that declares no image
/// and a name it does not declare are usage errors (ADR-0045 D3).
fn select(
    project_dir: Option<&Path>,
    names: &[String],
    json: bool,
    operation_id: &str,
) -> Result<Selection, ExitCode> {
    let dir = project_dir.unwrap_or_else(|| Path::new("."));
    let project =
        LoadedProject::load(dir).map_err(|err| report_config_error(&err, json, operation_id))?;
    // A config that cannot serve the command is a config error, under the loader's own code for it.
    let usage = |message: String| {
        let envelope = render::ErrorEnvelope::new("ERR-CONFIG-7004", message, operation_id)
            .with_remediation(
                "Declare the images in `[[images]]` of firmwaresight.toml and name only those with --image.",
            );
        if json {
            println!("{}", envelope.to_json());
        }
        eprintln!(
            "error: {} (code {}, operation {operation_id})",
            envelope.message, envelope.code
        );
        ExitCode::from(EXIT_USAGE)
    };
    if project.config.images.is_empty() {
        return Err(usage(
            "--images needs `[[images]]` entries in firmwaresight.toml, and this config declares none"
                .to_owned(),
        ));
    }
    if let Some(unknown) = names.iter().find(|name| {
        !project
            .config
            .images
            .iter()
            .any(|image| &image.name == *name)
    }) {
        return Err(usage(format!(
            "--image `{unknown}` is not declared in `[[images]]`"
        )));
    }
    let entries = project
        .config
        .images
        .iter()
        .filter(|image| names.is_empty() || names.contains(&image.name))
        .cloned()
        .collect();
    Ok(Selection { project, entries })
}

/// One side of one image: its files under a root, analyzed, or why not.
enum Side {
    Analyzed(Box<pipeline::Analysis>, PathBuf),
    Missing,
    Unreadable(String),
}

fn analyze_entry(entry: &ImageEntry, root: &Path, guard: GuardConfig) -> Side {
    let (elf, map) = match entry.place(root) {
        Ok(placed) => placed,
        // Unreachable for an entry from a loaded config, whose paths were validated; still a fact, not a panic.
        Err(err) => return Side::Unreadable(err.to_string()),
    };
    if !elf.is_file() {
        return Side::Missing;
    }
    let mut request = AnalysisRequest::new(elf.clone()).with_guard(guard);
    match map {
        Some(map) if map.is_file() => request = request.with_map(map),
        Some(_) => eprintln!(
            "diagnostics: image {}: the declared MAP is not under the root; analyzed without it",
            entry.name
        ),
        None => {}
    }
    match pipeline::analyze(&request) {
        Ok(analysis) => Side::Analyzed(Box::new(analysis), elf),
        Err(err) => Side::Unreadable(format!("{}: {}", err.stable_code(), err.user_message())),
    }
}

fn leaf(entry: &ImageEntry) -> String {
    entry
        .elf
        .rsplit('/')
        .next()
        .unwrap_or(&entry.elf)
        .to_owned()
}

fn embedded_config(analysis: &pipeline::Analysis) -> Option<&str> {
    analysis
        .provenance
        .record()
        .and_then(|record| record.config.as_deref())
}

fn analysis_value(analysis: &pipeline::Analysis) -> firmwaresight_report::images::Value {
    images::analysis_value(&analysis.snapshot)
}

/// The exit code of a finished run (ADR-0045 D7): an image never judged outranks every verdict.
fn finish(rows: &[ImageRow], stale_base: bool) -> ExitCode {
    if rows.iter().any(|row| row.status.is_incomplete()) {
        eprintln!(
            "error: at least one declared image was not judged; see the rows marked missing or unreadable (exit {EXIT_PARSE_IMPORT})"
        );
        return ExitCode::from(EXIT_PARSE_IMPORT);
    }
    if stale_base {
        eprintln!(
            "error: at least one base image is STALE; --require-fresh-baseline stops here (exit {EXIT_STALE_BASELINE})"
        );
        return ExitCode::from(EXIT_STALE_BASELINE);
    }
    ExitCode::from(EXIT_OK)
}

fn missing_reason() -> String {
    "the declared ELF is not under the root".to_owned()
}

/// `fwsight analyze --images` (ADR-0045 D3).
pub(crate) fn run_analyze(args: AnalyzeArgs, operation_id: &str) -> ExitCode {
    let selection = match select(
        args.project.as_deref(),
        &args.image,
        args.json,
        operation_id,
    ) {
        Ok(selection) => selection,
        Err(code) => return code,
    };
    let root = args
        .root
        .clone()
        .unwrap_or_else(|| selection.project.root.clone());
    let guard = args
        .max_bytes
        .map_or_else(GuardConfig::default, GuardConfig::with_limit);
    let mut db = None;
    if args.record {
        match open_store(args.store.as_deref(), args.json, operation_id) {
            Ok(opened) => db = Some(opened),
            Err(code) => return ExitCode::from(code),
        }
    }

    let mut rows = Vec::with_capacity(selection.entries.len());
    for entry in &selection.entries {
        let analysis = match analyze_entry(entry, &root, guard) {
            Side::Analyzed(analysis, _) => analysis,
            Side::Missing => {
                rows.push(ImageRow::unjudged(
                    &entry.name,
                    &leaf(entry),
                    ImageStatus::Missing,
                    missing_reason(),
                ));
                continue;
            }
            Side::Unreadable(reason) => {
                rows.push(ImageRow::unjudged(
                    &entry.name,
                    &leaf(entry),
                    ImageStatus::Unreadable,
                    reason,
                ));
                continue;
            }
        };
        let file = leaf(entry);
        if let Some(db) = db.as_mut() {
            // ADR-0045 D5: the entry's name is declared with the commit; without one nothing can be declared.
            let declared: Vec<ProvenanceRecord> = args
                .commit
                .iter()
                .map(|commit| ProvenanceRecord {
                    source: ProvenanceSource::DeclaredAtBuild,
                    commit: commit.clone(),
                    dirty: args.dirty.then_some(true),
                    config: Some(entry.name.clone()),
                    artifact_predates_head: None,
                })
                .collect();
            if let Err(code) = record(db, &analysis, &declared, args.json, operation_id) {
                // Each image is its own transaction: the images named above stay recorded (ADR-0045 D7).
                return ExitCode::from(code);
            }
            eprintln!("diagnostics: image {}: recorded", entry.name);
            if declared.is_empty() {
                eprintln!(
                    "diagnostics: image {}: no --commit was given, so its name was not stored",
                    entry.name
                );
            }
            report_recorded_provenance(db, &analysis, Path::new(&file), &declared);
        }

        let dto = AnalyzeResultDto::from_snapshot(&analysis.snapshot, &file);
        let (flash, ram) = images::analysis_cells(&dto);
        let mismatch = provenance::slot_mismatch(embedded_config(&analysis), &entry.name);
        eprintln!(
            "diagnostics: image {} map {}",
            entry.name,
            map_state(&analysis)
        );
        rows.push(ImageRow {
            name: entry.name.clone(),
            file_name: file,
            status: if mismatch.is_some() {
                ImageStatus::ConfigMismatch
            } else {
                ImageStatus::Ok
            },
            reason: mismatch,
            document: args.json.then(|| analysis_value(&analysis)),
            analysis: None,
            flash,
            ram,
            freshness: None,
            freshness_pair: None,
            text: (!args.json).then(|| {
                format!(
                    "{}{}{}{}{}",
                    render::render_human_with_reserve(
                        &dto,
                        &analysis.memory.region_usage,
                        &analysis.script_reserve()
                    ),
                    firmwaresight_report::sources::render_analysis(
                        &sources::split(&analysis),
                        false
                    ),
                    firmwaresight_report::inlining::render_analysis(&inline::attribution(
                        &analysis
                    )),
                    firmwaresight_report::layout::render_analysis(&layout::layouts(&analysis)),
                    firmwaresight_report::frames::render_analysis(
                        &frames::frames(&analysis, None),
                        false
                    )
                )
            }),
            markdown: args.markdown.is_some().then(|| {
                markdown::analysis_with_reserve(
                    &dto,
                    &analysis.memory.region_usage,
                    &analysis.script_reserve(),
                )
            }),
            summary: None,
            gate: None,
        });
    }

    if let Some(path) = &args.markdown
        && let Some(code) = write_markdown(
            path,
            &images::markdown(ImagesVerb::Analyze, &rows),
            args.json,
            operation_id,
        )
    {
        return ExitCode::from(code);
    }
    if args.json {
        print!("{}", images::document_json(ImagesVerb::Analyze, &rows));
    } else {
        print!("{}", images::render_human(ImagesVerb::Analyze, &rows));
    }
    eprintln!("diagnostics: operation {operation_id}");
    finish(&rows, false)
}

/// Freshness of one side, with the entry as its slot (ADR-0045 D5).
fn assess_side(
    expected: Option<&String>,
    analysis: &pipeline::Analysis,
    elf: &Path,
    entry: &ImageEntry,
    db: Option<&firmwaresight_storage::Database>,
    json: bool,
    operation_id: &str,
) -> Result<Option<Freshness>, ExitCode> {
    let Some(expected) = expected else {
        return Ok(None);
    };
    let mut side = build_provenance(analysis, elf, db, expected).map_err(|err| {
        ExitCode::from(store_failure(
            err.stable_code(),
            err.to_string(),
            err.remediation(),
            json,
            operation_id,
        ))
    })?;
    side.slot = Some(entry.name.clone());
    Ok(Some(provenance::assess(expected, &side)))
}

/// The base side of one image in `diff --images`, wherever it came from.
enum Base {
    /// The file at the entry's path under `--base-root`, analyzed.
    File(Box<pipeline::Analysis>, PathBuf),
    /// The stored build of `--base-commit` named like the entry (`--base-from-store`, ADR-0045 D8).
    /// The store has no MAP to read again, so what the linker script reserved comes with it (ADR-0048 D4).
    Stored(Box<StoredImage>, Box<(DiffSnapshotInput, ScriptReserve)>),
    /// No base to compare with: why, and the base's verdict when the store holds builds of the expected
    /// commit that cannot be told apart (D8: FirmwareSight never picks among them).
    Absent {
        reason: String,
        freshness: Option<Freshness>,
    },
}

/// The base of `entry` from the store (ADR-0045 D8, D10c-3): the stored builds of `commit` whose
/// configuration key the store can match, the entry's name and its file name.
///
/// - One set of bytes: that build, read with `load_diff_input`. When several builds hold the same bytes
///   (one recorded with its MAP, one without, say), the first by build id is read.
/// - Several sets of bytes under the name: INCONSISTENT, and no comparison.
/// - None under the name, but builds of the commit with the same file name and no configuration name:
///   configuration indistinguishable, and no comparison. An unnamed build is never taken as the base,
///   since it may be another image.
/// - Nothing at all: no base.
fn stored_base(
    db: &firmwaresight_storage::Database,
    commit: &str,
    entry: &ImageEntry,
    file: &str,
) -> Result<Base, firmwaresight_storage::StorageError> {
    let same_file: Vec<StoredImage> = db
        .images_of_commit(commit)?
        .into_iter()
        .filter(|image| image.file_name == file)
        .collect();
    let named: Vec<&StoredImage> = same_file
        .iter()
        .filter(|image| image.config.as_deref() == Some(entry.name.as_str()))
        .collect();
    let distinct = |images: &[&StoredImage]| {
        let mut bytes: Vec<&str> = images.iter().map(|image| image.sha256.as_str()).collect();
        bytes.sort_unstable();
        bytes.dedup();
        bytes.len()
    };
    let strongest = |images: &[&StoredImage]| {
        images
            .iter()
            .flat_map(|image| image.records.iter())
            .filter(|record| record.commit == commit)
            .map(|record| record.source)
            .min()
    };
    let not_compared =
        |verdict: Verdict, basis: Option<ProvenanceSource>, reason: String| Base::Absent {
            reason: format!(
                "{reason}; FirmwareSight does not pick one, so this image was not compared"
            ),
            freshness: Some(Freshness {
                expected: commit.to_owned(),
                verdict,
                basis,
                reasons: vec![reason],
            }),
        };
    match distinct(&named) {
        1 => {
            let image = named[0].clone();
            let input = db.load_diff_input(&image.snapshot_id)?;
            let reserve = db.script_reserve(&input)?;
            Ok(Base::Stored(Box::new(image), Box::new((input, reserve))))
        }
        0 => {
            let unnamed: Vec<&StoredImage> = same_file
                .iter()
                .filter(|image| image.config.is_none())
                .collect();
            if unnamed.is_empty() {
                return Ok(Base::Absent {
                    reason: format!(
                        "the store holds no build of commit {commit} named `{}` with this file name",
                        entry.name
                    ),
                    freshness: None,
                });
            }
            Ok(not_compared(
                Verdict::ConfigIndistinguishable,
                strongest(&unnamed),
                format!(
                    "the store holds {} build(s) of commit {commit} with this file name but no configuration name, so none can be matched to image `{}`; record the images with `analyze --images --record --commit`",
                    distinct(&unnamed),
                    entry.name
                ),
            ))
        }
        many => Ok(not_compared(
            Verdict::Inconsistent,
            strongest(&named),
            format!(
                "the store holds {many} builds of commit {commit} named `{}` with this file name and different bytes",
                entry.name
            ),
        )),
    }
}

/// The freshness of a stored base (ADR-0045 D8): its stored records, its peers in the store, and the entry
/// as its slot, assessed by Core like any other side.
fn assess_stored(
    db: &firmwaresight_storage::Database,
    commit: &str,
    image: &StoredImage,
    entry: &ImageEntry,
) -> Result<Freshness, firmwaresight_storage::StorageError> {
    let side = BuildProvenance {
        sha256: image.sha256.clone(),
        file_name: image.file_name.clone(),
        toolchain_sha256: image.toolchain_sha256.clone(),
        records: image.records.clone(),
        embedded_note: None,
        peers: Some(db.provenance_peers(commit, Some(&image.build_id))?),
        slot: Some(entry.name.clone()),
    };
    Ok(provenance::assess(commit, &side))
}

/// `fwsight diff --images --base-root DIR` or `--base-from-store` (ADR-0045 D3, D8).
pub(crate) fn run_diff(args: DiffArgs, operation_id: &str) -> ExitCode {
    if outputs_collide(&[&args.markdown, &args.summary_md]) {
        return report_export_error(SAME_DESTINATION, args.json, operation_id);
    }
    let selection = match select(
        args.project.as_deref(),
        &args.image,
        args.json,
        operation_id,
    ) {
        Ok(selection) => selection,
        Err(code) => return code,
    };
    let target_root = args
        .root
        .clone()
        .unwrap_or_else(|| selection.project.root.clone());
    // clap requires exactly one of --base-root and --base-from-store with --images, and --base-commit with
    // the latter; the refusals below are kept rather than a panic.
    let store_commit = if args.base_from_store {
        let Some(commit) = args.base_commit.clone() else {
            return ExitCode::from(EXIT_USAGE);
        };
        Some(commit)
    } else {
        None
    };
    let base_root = args.base_root.clone();
    if store_commit.is_none() && base_root.is_none() {
        return ExitCode::from(EXIT_USAGE);
    }
    let guard = GuardConfig::default();
    let mut db = None;
    if args.record || args.store.is_some() || store_commit.is_some() {
        match open_store(args.store.as_deref(), args.json, operation_id) {
            Ok(opened) => db = Some(opened),
            Err(code) => return ExitCode::from(code),
        }
    }

    let mut rows = Vec::with_capacity(selection.entries.len());
    let mut stale_base = false;
    for entry in &selection.entries {
        let file = leaf(entry);
        let (target, target_elf) = match analyze_entry(entry, &target_root, guard) {
            Side::Analyzed(analysis, elf) => (analysis, elf),
            Side::Missing => {
                rows.push(ImageRow::unjudged(
                    &entry.name,
                    &file,
                    ImageStatus::Missing,
                    missing_reason(),
                ));
                continue;
            }
            Side::Unreadable(reason) => {
                rows.push(ImageRow::unjudged(
                    &entry.name,
                    &file,
                    ImageStatus::Unreadable,
                    reason,
                ));
                continue;
            }
        };
        let base = match (&store_commit, &base_root, db.as_ref()) {
            (Some(commit), _, Some(db)) => match stored_base(db, commit, entry, &file) {
                Ok(base) => base,
                Err(err) => {
                    return ExitCode::from(store_failure(
                        err.stable_code(),
                        err.to_string(),
                        err.remediation(),
                        args.json,
                        operation_id,
                    ));
                }
            },
            (None, Some(base_root), _) => match analyze_entry(entry, base_root, guard) {
                Side::Analyzed(analysis, elf) => Base::File(analysis, elf),
                Side::Missing => Base::Absent {
                    reason: "no base image at the same path under the base root".to_owned(),
                    freshness: None,
                },
                Side::Unreadable(reason) => {
                    rows.push(ImageRow::unjudged(
                        &entry.name,
                        &file,
                        ImageStatus::Unreadable,
                        format!("base side: {reason}"),
                    ));
                    continue;
                }
            },
            // Unreachable: the store is opened whenever the base comes from it.
            _ => return ExitCode::from(EXIT_USAGE),
        };
        if let Base::Stored(image, _) = &base {
            eprintln!(
                "diagnostics: image {}: base from the store, SHA-256 {}",
                entry.name, image.sha256
            );
        }

        // ADR-0044 D6 order, per image: record, then assess. A stored base is already recorded.
        if args.record
            && let Some(db) = db.as_mut()
        {
            let base_analysis = match &base {
                Base::File(analysis, _) => Some(analysis),
                _ => None,
            };
            for analysis in [Some(&target), base_analysis].into_iter().flatten() {
                if let Err(code) = record(db, analysis, &[], args.json, operation_id) {
                    return ExitCode::from(code);
                }
            }
            eprintln!("diagnostics: image {}: recorded", entry.name);
        }
        let base_freshness = match &base {
            Base::File(analysis, elf) => match assess_side(
                args.base_commit.as_ref(),
                analysis,
                elf,
                entry,
                db.as_ref(),
                args.json,
                operation_id,
            ) {
                Ok(freshness) => freshness,
                Err(code) => return code,
            },
            Base::Stored(image, _) => {
                let (Some(commit), Some(db)) = (store_commit.as_deref(), db.as_ref()) else {
                    return ExitCode::from(EXIT_USAGE);
                };
                match assess_stored(db, commit, image, entry) {
                    Ok(freshness) => Some(freshness),
                    Err(err) => {
                        return ExitCode::from(store_failure(
                            err.stable_code(),
                            err.to_string(),
                            err.remediation(),
                            args.json,
                            operation_id,
                        ));
                    }
                }
            }
            Base::Absent { freshness, .. } => freshness.clone(),
        };
        let target_freshness = match assess_side(
            args.target_commit.as_ref(),
            &target,
            &target_elf,
            entry,
            db.as_ref(),
            args.json,
            operation_id,
        ) {
            Ok(freshness) => freshness,
            Err(code) => return code,
        };
        if base_freshness
            .as_ref()
            .is_some_and(|freshness| freshness.verdict == Verdict::Stale)
        {
            stale_base = true;
        }
        let freshness = images::freshness_cell(base_freshness.as_ref(), target_freshness.as_ref());
        let base_config: Option<String> = match &base {
            Base::File(analysis, _) => embedded_config(analysis).map(str::to_owned),
            Base::Stored(image, _) => image
                .records
                .iter()
                .find(|record| record.source == ProvenanceSource::Embedded)
                .and_then(|record| record.config.clone()),
            Base::Absent { .. } => None,
        };
        let mismatches: Vec<String> = [
            ("target", embedded_config(&target)),
            ("base", base_config.as_deref()),
        ]
        .into_iter()
        .filter_map(|(side, config)| {
            provenance::slot_mismatch(config, &entry.name).map(|reason| format!("{side}: {reason}"))
        })
        .collect();
        let mismatch = (!mismatches.is_empty()).then(|| mismatches.join("; "));

        // ADR-0046 D11-1: a stored base keeps no DWARF, so its side is unavailable, never 0.
        let base_inline = match &base {
            Base::File(analysis, _) => inline::attribution(analysis),
            Base::Stored(..) | Base::Absent { .. } => inline::stored(),
        };
        // D11-2: nor its layout.
        let base_types = match &base {
            Base::File(analysis, _) => layout::layouts(analysis),
            Base::Stored(..) | Base::Absent { .. } => layout::stored(),
        };
        // D11-3: nor its frames.
        let base_frames = match &base {
            Base::File(analysis, _) => frames::frames(analysis, None),
            Base::Stored(..) | Base::Absent { .. } => frames::stored(),
        };
        // ADR-0049: nor what splits its LTO partitions.
        let base_sources = match &base {
            Base::File(analysis, _) => sources::split(analysis),
            Base::Stored(_, stored) => sources::stored(stored.0.attribution.as_ref()),
            Base::Absent { .. } => sources::stored(None),
        };
        let absent = match base {
            Base::File(analysis, _) => Ok((
                DiffSnapshotInput::from_snapshot(&analysis.snapshot),
                analysis.script_reserve(),
            )),
            Base::Stored(_, stored) => Ok(*stored),
            Base::Absent { reason, .. } => Err(reason),
        };
        let (base_input, base_reserve) = match absent {
            Ok(base) => base,
            Err(absent) => {
                let dto = AnalyzeResultDto::from_snapshot(&target.snapshot, &file);
                let (flash, ram) = images::analysis_cells(&dto);
                let reason = match &mismatch {
                    Some(mismatch) => format!("{absent}; {mismatch}"),
                    None => absent,
                };
                rows.push(ImageRow {
                    name: entry.name.clone(),
                    file_name: file,
                    status: ImageStatus::NoBaseline,
                    reason: Some(reason),
                    document: None,
                    analysis: args.json.then(|| analysis_value(&target)),
                    flash: format!("not present → {flash}"),
                    ram: format!("not present → {ram}"),
                    freshness,
                    freshness_pair: images::freshness_pair(
                        base_freshness.as_ref(),
                        target_freshness.as_ref(),
                    ),
                    text: (!args.json).then(|| {
                        render::render_human_with_reserve(
                            &dto,
                            &target.memory.region_usage,
                            &target.script_reserve(),
                        )
                    }),
                    markdown: args.markdown.is_some().then(|| {
                        markdown::analysis_with_reserve(
                            &dto,
                            &target.memory.region_usage,
                            &target.script_reserve(),
                        )
                    }),
                    summary: None,
                    gate: None,
                });
                continue;
            }
        };
        let target_input = DiffSnapshotInput::from_snapshot(&target.snapshot);
        let result = match compare(&base_input, &target_input) {
            Ok(result) => result,
            Err(DiffError::SameSnapshot { .. }) => {
                // An untouched image: the same bytes on both sides (ADR-0045 D6, `unchanged`).
                let dto = AnalyzeResultDto::from_snapshot(&target.snapshot, &file);
                let (flash, ram) = images::analysis_cells(&dto);
                rows.push(ImageRow {
                    name: entry.name.clone(),
                    file_name: file,
                    status: ImageStatus::Unchanged,
                    reason: mismatch,
                    document: None,
                    analysis: args.json.then(|| analysis_value(&target)),
                    flash: format!("{flash}, unchanged"),
                    ram: format!("{ram}, unchanged"),
                    freshness,
                    freshness_pair: images::freshness_pair(
                        base_freshness.as_ref(),
                        target_freshness.as_ref(),
                    ),
                    text: (!args.json).then(|| {
                        format!(
                            "base and target are the same bytes (SHA-256 {})\n",
                            target.sha256().hex()
                        )
                    }),
                    markdown: None,
                    summary: None,
                    gate: None,
                });
                continue;
            }
        };
        let inline_diff = firmwaresight_core::domain::inlining::compare(
            &base_inline,
            &inline::attribution(&target),
            &result,
        );
        let reserve_diff = ScriptReserveDiff {
            base: base_reserve,
            target: target.script_reserve(),
        };
        let layout_diff =
            firmwaresight_core::domain::layout::compare(&base_types, &layout::layouts(&target));
        let frame_diff = firmwaresight_core::domain::frames::compare(
            &base_frames,
            &frames::frames(&target, None),
            &result.symbol_changes,
        );
        let source_diff =
            firmwaresight_core::domain::sources::compare(base_sources, sources::split(&target));
        let dto = DiffResultDto::from_diff(&result)
            .with_freshness(base_freshness.as_ref(), target_freshness.as_ref())
            .with_script_reserve(&reserve_diff)
            .with_inlining(&inline_diff)
            .with_layout(&layout_diff)
            .with_frames(&frame_diff)
            .with_sources(&source_diff);
        let (flash, ram) = images::diff_cells(&result);
        rows.push(ImageRow {
            name: entry.name.clone(),
            file_name: file,
            status: if mismatch.is_some() {
                ImageStatus::ConfigMismatch
            } else {
                ImageStatus::Ok
            },
            reason: mismatch,
            document: args.json.then(|| images::diff_value(&dto)),
            analysis: None,
            flash,
            ram,
            freshness,
            // The diff document carries these.
            freshness_pair: None,
            text: (!args.json).then(|| {
                format!(
                    "{}{}{}{}{}{}",
                    diff_render::render_human_with_reserve(&result, &reserve_diff),
                    diff_render::render_freshness(
                        base_freshness.as_ref(),
                        target_freshness.as_ref()
                    ),
                    firmwaresight_report::sources::render_diff(dto.sources.as_ref()),
                    firmwaresight_report::inlining::render_diff(&inline_diff),
                    firmwaresight_report::layout::render_diff(&layout_diff),
                    firmwaresight_report::frames::render_diff(&frame_diff)
                )
            }),
            markdown: args.markdown.is_some().then(|| {
                format!(
                    "{}{}{}{}{}",
                    markdown::comparison_with_reserve(&result, &reserve_diff),
                    firmwaresight_report::sources::markdown_diff(dto.sources.as_ref()),
                    firmwaresight_report::inlining::markdown_diff(&inline_diff),
                    firmwaresight_report::layout::markdown_diff(&layout_diff),
                    firmwaresight_report::frames::markdown_diff(&frame_diff)
                )
            }),
            summary: args.summary_md.is_some().then(|| {
                images::summary_details(&result, base_freshness.as_ref(), target_freshness.as_ref())
            }),
            gate: None,
        });
    }

    if let Some(path) = &args.markdown
        && let Some(code) = write_markdown(
            path,
            &images::markdown(ImagesVerb::Diff, &rows),
            args.json,
            operation_id,
        )
    {
        return ExitCode::from(code);
    }
    if let Some(path) = &args.summary_md
        && let Some(code) = write_export(
            path,
            &images::summary(ImagesVerb::Diff, &rows),
            "summary Markdown",
            args.json,
            operation_id,
        )
    {
        return ExitCode::from(code);
    }
    if args.json {
        print!("{}", images::document_json(ImagesVerb::Diff, &rows));
    } else {
        print!("{}", images::render_human(ImagesVerb::Diff, &rows));
    }
    eprintln!("diagnostics: operation {operation_id}");
    finish(&rows, args.require_fresh_baseline && stale_base)
}

/// The exit code of a finished `gate --images` run (ADR-0045 D7): an image never judged (3) outranks any
/// BLOCK (5), which outranks any REVIEW (4). Each image counts with its accepted reviews (ADR-0047 D4).
fn finish_gate(rows: &[ImageRow]) -> ExitCode {
    if rows.iter().any(|row| row.status.is_incomplete()) {
        eprintln!(
            "error: at least one declared image was not judged; see the rows marked missing or unreadable (exit {EXIT_PARSE_IMPORT})"
        );
        return ExitCode::from(EXIT_PARSE_IMPORT);
    }
    let worst = rows
        .iter()
        .filter_map(|row| row.gate.as_ref())
        .map(|gate| severity_of(gate.disposition()))
        .max_by_key(|severity| match severity {
            EffectiveSeverity::Pass => 0,
            EffectiveSeverity::Review => 1,
            EffectiveSeverity::Block => 2,
        })
        .unwrap_or(EffectiveSeverity::Pass);
    ExitCode::from(gate_exit_code(worst))
}

/// `fwsight gate --images [--baseline-root DIR]` (ADR-0045 D3, D4).
///
/// Each image gets its own complete Gate from the single-image engine: its own policy (the project policy
/// with the entry's budgets), fingerprint and run id. Git and the Release Notes are observed once, before
/// the first image, and the same observation is given to every image, so the project-wide rules see one set
/// of facts by construction.
pub(crate) fn run_gate(args: GateArgs, operation_id: &str) -> ExitCode {
    if outputs_collide(&[&args.markdown, &args.junit, &args.summary_md]) {
        return report_export_error(SAME_DESTINATION, args.json, operation_id);
    }
    let selection = match select(Some(&args.project), &args.image, args.json, operation_id) {
        Ok(selection) => selection,
        Err(code) => return code,
    };
    let project = &selection.project;
    let mut acceptances = match Acceptances::load(project, args.json, operation_id) {
        Ok(acceptances) => acceptances,
        Err(code) => return code,
    };
    let root = args.root.clone().unwrap_or_else(|| project.root.clone());
    let guard = GuardConfig::default();

    let git = GitProbe::system().observe(&project.root);
    let release_notes = project
        .policy
        .require_release_notes
        .then(|| observe_release_notes(&project.root, &project.policy.release_notes_path));

    let mut rows = Vec::with_capacity(selection.entries.len());
    for entry in &selection.entries {
        let file = leaf(entry);
        let target = match analyze_entry(entry, &root, guard) {
            Side::Analyzed(analysis, _) => analysis,
            Side::Missing => {
                rows.push(ImageRow::unjudged(
                    &entry.name,
                    &file,
                    ImageStatus::Missing,
                    missing_reason(),
                ));
                continue;
            }
            Side::Unreadable(reason) => {
                rows.push(ImageRow::unjudged(
                    &entry.name,
                    &file,
                    ImageStatus::Unreadable,
                    reason,
                ));
                continue;
            }
        };
        eprintln!(
            "diagnostics: image {} map {}",
            entry.name,
            map_state(&target)
        );

        // The baseline side: none asked for, absent (new image), the same bytes, or another build.
        let mut status = ImageStatus::Ok;
        let mut reasons: Vec<String> = Vec::new();
        let target_input = DiffSnapshotInput::from_snapshot(&target.snapshot);
        let mut baseline_config: Option<String> = None;
        let growth = match &args.baseline_root {
            None => GateGrowthFacts::without_baseline(),
            Some(baseline_root) => match analyze_entry(entry, baseline_root, guard) {
                Side::Missing => {
                    status = ImageStatus::NoBaseline;
                    reasons.push(
                        "no baseline image at the same path under the baseline root; growth is unknown"
                            .to_owned(),
                    );
                    GateGrowthFacts::without_baseline()
                }
                Side::Unreadable(reason) => {
                    rows.push(ImageRow::unjudged(
                        &entry.name,
                        &file,
                        ImageStatus::Unreadable,
                        format!("baseline side: {reason}"),
                    ));
                    continue;
                }
                Side::Analyzed(base, _) => {
                    baseline_config = embedded_config(&base).map(str::to_owned);
                    let base_input = DiffSnapshotInput::from_snapshot(&base.snapshot);
                    // The same Core diff `fwsight gate --baseline` runs (§23).
                    match compare(&base_input, &target_input) {
                        Ok(diff) => growth_facts(&diff),
                        Err(DiffError::SameSnapshot { .. }) => {
                            status = ImageStatus::Unchanged;
                            growth_facts_same_bytes(&target_input)
                        }
                    }
                }
            },
        };

        let mismatches: Vec<String> = [
            ("target", embedded_config(&target)),
            ("baseline", baseline_config.as_deref()),
        ]
        .into_iter()
        .filter_map(|(side, config)| {
            provenance::slot_mismatch(config, &entry.name).map(|reason| format!("{side}: {reason}"))
        })
        .collect();
        if !mismatches.is_empty() {
            if status == ImageStatus::Ok {
                status = ImageStatus::ConfigMismatch;
            }
            reasons.extend(mismatches);
        }

        let policy = entry.effective_policy(&project.policy);
        let policy_sha256 = firmwaresight_project::policy_sha256(&policy);
        let facts = SnapshotFacts::from_snapshot(&target.snapshot);
        let context = build_context_with_attachments(
            &GateRunRequest {
                target: &facts,
                growth,
                git: &git,
                policy,
                release_notes: release_notes.clone(),
            },
            &[],
        );
        let run = run_id(&context);
        let evaluation = context.evaluate(&run);
        let dto = GateResultsDto::from_evaluation(
            &context,
            &evaluation,
            &policy_sha256,
            project.config.schema_version,
        );
        let dto = acceptances.apply(Some(&entry.name), &context, &evaluation, dto);
        let analyzed = AnalyzeResultDto::from_snapshot(&target.snapshot, &file);
        let (flash, ram) = images::analysis_cells(&analyzed);
        rows.push(ImageRow {
            name: entry.name.clone(),
            file_name: file,
            status,
            reason: (!reasons.is_empty()).then(|| reasons.join("; ")),
            document: args.json.then(|| images::gate_value(&dto)),
            analysis: None,
            flash,
            ram,
            freshness: None,
            freshness_pair: None,
            text: (!args.json).then(|| {
                gate_render::render_human_accepted(
                    &evaluation,
                    &policy_sha256,
                    dto.extensions.acceptance.as_ref(),
                )
            }),
            markdown: args.markdown.is_some().then(|| markdown::gate(&dto)),
            summary: None,
            gate: Some(dto),
        });
    }

    if let Some(path) = &args.markdown
        && let Some(code) = write_markdown(
            path,
            &images::markdown(ImagesVerb::Gate, &rows),
            args.json,
            operation_id,
        )
    {
        return ExitCode::from(code);
    }
    if let Some(path) = &args.junit {
        let suites: Vec<junit::ImageSuite<'_>> = rows
            .iter()
            .map(|row| match &row.gate {
                Some(results) => junit::ImageSuite::Judged {
                    name: &row.name,
                    results,
                },
                None => junit::ImageSuite::NotJudged {
                    name: &row.name,
                    status: row.status.as_str(),
                    reason: row.reason.as_deref().unwrap_or(""),
                },
            })
            .collect();
        if let Some(code) = write_export(
            path,
            &junit::gate_images(&suites),
            "JUnit",
            args.json,
            operation_id,
        ) {
            return ExitCode::from(code);
        }
    }
    if let Some(path) = &args.summary_md
        && let Some(code) = write_export(
            path,
            &images::summary(ImagesVerb::Gate, &rows),
            "summary Markdown",
            args.json,
            operation_id,
        )
    {
        return ExitCode::from(code);
    }
    if args.json {
        print!("{}", images::document_json(ImagesVerb::Gate, &rows));
    } else {
        print!("{}", images::render_human(ImagesVerb::Gate, &rows));
    }
    eprintln!("diagnostics: git {}", git_state(&git));
    eprintln!(
        "diagnostics: this run is not stored; the desktop Release page writes the reviewable record"
    );
    acceptances.print_diagnostics(&git);
    for warning in &project.warnings {
        eprintln!("warning: {warning}");
    }
    eprintln!("diagnostics: operation {operation_id}");
    finish_gate(&rows)
}

/// `project doctor`: each declared image and whether its files are under the project root (ADR-0045 slice
/// D10c-1). Names and file names only.
pub(crate) fn print_doctor_images(project_dir: &Path) {
    let Ok(project) = LoadedProject::load(project_dir) else {
        return;
    };
    if project.config.images.is_empty() {
        println!("Images: none declared");
        return;
    }
    println!(
        "Images declared: {} (checked under the project directory)",
        project.config.images.len()
    );
    for entry in &project.config.images {
        let (elf, map) = match entry.place(&project.root) {
            Ok(placed) => placed,
            Err(_) => continue,
        };
        let found = |path: &Path| if path.is_file() { "found" } else { "not found" };
        let map_note = map
            .as_deref()
            .map_or_else(String::new, |map| format!(" · MAP {}", found(map)));
        println!(
            "  - {} · {} {}{map_note}",
            entry.name,
            file_name(&elf),
            found(&elf)
        );
    }
}
