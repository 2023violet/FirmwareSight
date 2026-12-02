//! `--images` (ADR-0045): `analyze` and `diff` over every `[[images]]` entry of `firmwaresight.toml`.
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
use firmwaresight_core::domain::provenance::{
    self, Freshness, ProvenanceRecord, ProvenanceSource, Verdict,
};
use firmwaresight_project::{ImageEntry, LoadedProject};
use firmwaresight_report::images::{self, ImageRow, ImageStatus, ImagesVerb};
use firmwaresight_report::{AnalyzeResultDto, DiffResultDto, diff_render, markdown, render};

use super::{
    AnalyzeArgs, DiffArgs, EXIT_OK, EXIT_PARSE_IMPORT, EXIT_STALE_BASELINE, EXIT_USAGE,
    SAME_DESTINATION, build_provenance, file_name, map_state, open_store, outputs_collide, record,
    report_config_error, report_export_error, report_recorded_provenance, store_failure,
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
                render::render_human_with_region_usage(&dto, &analysis.memory.region_usage)
            }),
            markdown: args
                .markdown
                .is_some()
                .then(|| markdown::analysis(&dto, &analysis.memory.region_usage)),
            summary: None,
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

/// `fwsight diff --images --base-root DIR` (ADR-0045 D3).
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
    let Some(base_root) = args.base_root.clone() else {
        // clap requires --base-root with --images; kept as a refusal rather than a panic.
        return ExitCode::from(EXIT_USAGE);
    };
    let guard = GuardConfig::default();
    let mut db = None;
    if args.record || args.store.is_some() {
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
        let base = match analyze_entry(entry, &base_root, guard) {
            Side::Analyzed(analysis, elf) => Some((analysis, elf)),
            Side::Missing => None,
            Side::Unreadable(reason) => {
                rows.push(ImageRow::unjudged(
                    &entry.name,
                    &file,
                    ImageStatus::Unreadable,
                    format!("base side: {reason}"),
                ));
                continue;
            }
        };

        // ADR-0044 D6 order, per image: record, then assess.
        if args.record
            && let Some(db) = db.as_mut()
        {
            let sides = [Some(&target), base.as_ref().map(|(analysis, _)| analysis)];
            for analysis in sides.into_iter().flatten() {
                if let Err(code) = record(db, analysis, &[], args.json, operation_id) {
                    return ExitCode::from(code);
                }
            }
            eprintln!("diagnostics: image {}: recorded", entry.name);
        }
        let base_freshness = match &base {
            Some((analysis, elf)) => match assess_side(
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
            None => None,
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
        let mismatches: Vec<String> = [
            ("target", Some(&target)),
            ("base", base.as_ref().map(|(analysis, _)| analysis)),
        ]
        .into_iter()
        .filter_map(|(side, analysis)| {
            provenance::slot_mismatch(embedded_config(analysis?), &entry.name)
                .map(|reason| format!("{side}: {reason}"))
        })
        .collect();
        let mismatch = (!mismatches.is_empty()).then(|| mismatches.join("; "));

        let Some((base, _)) = base else {
            let dto = AnalyzeResultDto::from_snapshot(&target.snapshot, &file);
            let (flash, ram) = images::analysis_cells(&dto);
            let reason = match &mismatch {
                Some(mismatch) => {
                    format!("no base image at the same path under the base root; {mismatch}")
                }
                None => "no base image at the same path under the base root".to_owned(),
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
                freshness_pair: images::freshness_pair(None, target_freshness.as_ref()),
                text: (!args.json).then(|| {
                    render::render_human_with_region_usage(&dto, &target.memory.region_usage)
                }),
                markdown: args
                    .markdown
                    .is_some()
                    .then(|| markdown::analysis(&dto, &target.memory.region_usage)),
                summary: None,
            });
            continue;
        };

        let base_input = DiffSnapshotInput::from_snapshot(&base.snapshot);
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
                });
                continue;
            }
        };
        let dto = DiffResultDto::from_diff(&result)
            .with_freshness(base_freshness.as_ref(), target_freshness.as_ref());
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
                    "{}{}",
                    diff_render::render_human(&result),
                    diff_render::render_freshness(
                        base_freshness.as_ref(),
                        target_freshness.as_ref()
                    )
                )
            }),
            markdown: args
                .markdown
                .is_some()
                .then(|| markdown::comparison(&result)),
            summary: args.summary_md.is_some().then(|| {
                images::summary_details(&result, base_freshness.as_ref(), target_freshness.as_ref())
            }),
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
