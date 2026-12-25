//! `fwsight` — the FirmwareSight command line.
//!
//! P3 implemented `analyze`, `diff` and `gate`; P4 added `release prepare`, which assembles the portable
//! Release Bundle. `project doctor` is still defined in `04_TECH/07_CLI_SPEC.md` and still *not registered
//! here*, so a user cannot mistake it for a working feature. Exit codes 4 (gate review) and 5 (gate block)
//! became reachable with `gate`; code 6 became reachable with the P2 export, and is what a bundle that could
//! not be written or could not be verified reports.
//!
//! `gate` is the whole CLI Gate path in one sentence: it reads `firmwaresight.toml` from the project
//! directory, analyzes the artifact and an optional baseline in the same process, asks the workspace
//! Git what it knows, and prints Core's answer. It creates no database and stores nothing — a Gate
//! record becomes reviewable when the desktop persists it, and a command line that quietly left a
//! project database behind would be a side effect nobody asked for (prompt §38).
//!
//! `release prepare` reads the same four sources and then publishes through the same staging and swap engine
//! the desktop exports with (§35: one bundle semantics, not two). It has no review history to draw on, so a
//! Gate aggregating to REVIEW or BLOCK ends the run at 4 or 5 instead of bundling around a finding nobody
//! accepted: headless releases are the clean-pass ones, and accepting a review stays a desktop audit action
//! (§33). Like `gate`, it writes no database.

mod acceptance;
mod frames;
mod images;
mod inline;
mod layout;
mod sources;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tracing_subscriber::{Layer, layer::SubscriberExt, util::SubscriberInitExt};

use acceptance::Acceptances;
use clap::{Parser, Subcommand};
use firmwaresight_artifact::ArtifactError;
use firmwaresight_artifact::intake::GuardConfig;
use firmwaresight_artifact::pipeline::{self, AnalysisRequest};
use firmwaresight_core::domain::diff::{DiffError, DiffSnapshotInput, compare};
use firmwaresight_core::domain::gate::{EffectiveSeverity, GateGrowthFacts};
use firmwaresight_core::domain::provenance::{
    self, BuildProvenance, EmbeddedProvenance, Freshness, ProvenanceRecord, ProvenanceSource,
    Verdict,
};
use firmwaresight_core::domain::release::ReleaseError;
use firmwaresight_core::domain::script_reserve::ScriptReserveDiff;
use firmwaresight_project::evidence::{SnapshotFacts, growth_facts, observe_release_notes};
use firmwaresight_project::readiness::{ProjectReadiness, ReadinessNotes};
use firmwaresight_project::{
    AttachmentError, AttachmentSelection, BundleError, BundleRequest, GateRunRequest,
    GitObservation, GitProbe, LoadedProject, ProjectError, ReleaseAttachment,
    build_context_with_attachments, declared_kind_for_path, inspect_project, observe_attachment,
    prepare_with_attachments, run_id,
};
use firmwaresight_report::{
    AnalyzeResultDto, DiffResultDto, GateResultsDto, diff_render, gate_render, junit, markdown,
    render, summary,
    visual::{self, VisualFormat, VisualReport},
};

/// Exit codes frozen by 04_TECH/07_CLI_SPEC.md. `1` is intentionally not defined.
const EXIT_OK: u8 = 0;
const EXIT_USAGE: u8 = 2;
const EXIT_PARSE_IMPORT: u8 = 3;
/// The Gate aggregate is REVIEW: the release may go out once a named person has accepted each review.
const EXIT_GATE_REVIEW: u8 = 4;
/// The Gate aggregate is BLOCK: something failed, or a budget lost the evidence a hard verdict needs.
const EXIT_GATE_BLOCK: u8 = 5;
/// The requested export or bundle could not be written, or a bundle that was written did not verify against
/// its own bytes. §34 puts every destination and source-file problem behind this one code.
const EXIT_EXPORT: u8 = 6;
/// `diff --require-fresh-baseline`: the base build is STALE against `--base-commit` (ADR-0044 D6). Every other
/// freshness verdict passes, with its reasons printed.
const EXIT_STALE_BASELINE: u8 = 7;

#[derive(Debug, Parser)]
#[command(
    name = "fwsight",
    version,
    about = "Know exactly what ships.",
    long_about = "FirmwareSight local firmware analysis and release workflow.\n\n`project doctor` observes project configuration and workspace facts; it is not a Gate result."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Analyze ELF metadata (32/64-bit, either endian), with an optional GNU ld, armlink or IAR ILINK MAP.
    Analyze(AnalyzeArgs),
    /// Compare two artifacts and report what changed between them.
    Diff(DiffArgs),
    /// Evaluate the release Gate for one artifact against a project's policy.
    Gate(GateArgs),
    /// Publish the portable Release Bundle for a Gate that passed.
    Release(ReleaseArgs),
    /// Inspect local project configuration and workspace facts.
    Project(ProjectArgs),
}

#[derive(Debug, Parser)]
struct ProjectArgs {
    #[command(subcommand)]
    command: ProjectCommands,
}

#[derive(Debug, Subcommand)]
enum ProjectCommands {
    /// Observe project readiness without running a Gate or writing project state.
    Doctor(ProjectDoctorArgs),
}

#[derive(Debug, Parser)]
struct ProjectDoctorArgs {
    /// Directory holding `firmwaresight.toml`.
    #[arg(value_name = "DIR")]
    project: PathBuf,
}

#[derive(Debug, Subcommand)]
enum ReleaseCommands {
    /// Assemble, verify and write one Release Bundle.
    Prepare(ReleasePrepareArgs),
}

/// `fwsight release prepare` (§33).
///
/// The four artifact arguments are the frozen spec's `release prepare --project . --out dist/release`
/// resolved with the paths the project config deliberately does not name: `firmwaresight.toml` describes a
/// *policy*, not which build is being released, and only the release owner knows which bytes are shipping.
/// This is an implementation clarification of that example, not a new product verb.
#[derive(Debug, Parser)]
struct ReleasePrepareArgs {
    /// Directory holding `firmwaresight.toml`. Its policy is what the Gate was evaluated against.
    #[arg(long, value_name = "DIR", default_value = ".")]
    project: PathBuf,

    /// The artifact this release ships.
    #[arg(long, value_name = "FILE")]
    artifact: PathBuf,

    /// Linker MAP file (GNU ld, armlink or IAR ILINK) for the shipped artifact.
    #[arg(long, value_name = "FILE")]
    map: Option<PathBuf>,

    /// The baseline build the comparison ships with.
    #[arg(long, value_name = "FILE")]
    baseline: Option<PathBuf>,

    /// Linker MAP file (GNU ld, armlink or IAR ILINK) for the baseline artifact.
    #[arg(long, value_name = "FILE")]
    baseline_map: Option<PathBuf>,

    /// A BIN or Intel HEX file to ship inside the bundle as byte evidence. Repeatable, one per file.
    ///
    /// A relative path is read against the project directory named by `--project`, not against the
    /// directory this command runs in, and it stays inside that directory: a name carrying `..` is refused
    /// rather than resolved above the project root. `gate --attach` reads the same flag from the current
    /// working directory instead, so one relative name reaches two different files depending on the verb.
    ///
    /// One observation rule covers both: the file's bytes are hashed, shipped under `artifacts/` and
    /// indexed, its kind is the one its name declares, and its build provenance stays unestablished.
    /// Re-observed before the write, so a file that changed after the preview stops the export instead of
    /// shipping two answers.
    #[arg(long, value_name = "FILE")]
    attach: Vec<PathBuf>,

    /// The folder the bundle directory is created in.
    #[arg(long, value_name = "DIR")]
    out: PathBuf,

    /// Authorize replacing an existing FirmwareSight bundle in that folder.
    #[arg(long)]
    force: bool,

    /// Emit exactly the `release-manifest.json` document the bundle carries on stdout.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Parser)]
struct ReleaseArgs {
    #[command(subcommand)]
    command: ReleaseCommands,
}

#[derive(Debug, Parser)]
struct AnalyzeArgs {
    /// ELF artifact to analyze. Not with --images.
    #[arg(required_unless_present = "images", conflicts_with = "images")]
    path: Option<PathBuf>,

    /// Analyze every `[[images]]` entry of firmwaresight.toml instead of one ELF (ADR-0045).
    #[arg(
        long,
        conflicts_with_all = ["map", "svg", "png", "report_html", "objects", "config", "workspace"]
    )]
    images: bool,

    /// With --images: the directory holding firmwaresight.toml. Defaults to the current directory.
    #[arg(long, value_name = "DIR")]
    project: Option<PathBuf>,

    /// With --images: the build tree the entry paths are read under. Defaults to the project directory.
    #[arg(long, value_name = "DIR")]
    root: Option<PathBuf>,

    /// With --images: run only this entry. Repeatable.
    #[arg(long, value_name = "NAME", value_parser = config_name)]
    image: Vec<String>,

    /// Linker MAP file (GNU ld, armlink or IAR ILINK) for region and load-address evidence.
    #[arg(long, value_name = "FILE")]
    map: Option<PathBuf>,

    /// Emit exactly one machine-readable JSON document on stdout.
    #[arg(long)]
    json: bool,

    /// Write a standalone visual SVG summary without replacing an existing file.
    #[arg(long, value_name = "FILE")]
    svg: Option<PathBuf>,

    /// Write a standalone visual PNG summary without replacing an existing file.
    #[arg(long, value_name = "FILE")]
    png: Option<PathBuf>,

    /// Write a self-contained print-ready HTML report without replacing an existing file.
    #[arg(long, value_name = "FILE")]
    report_html: Option<PathBuf>,

    /// Full-buffer size ceiling in bytes. Defaults to the baseline 512 MiB.
    #[arg(long, value_name = "BYTES")]
    max_bytes: Option<u64>,

    /// Also print which object files and libraries use Flash and RAM (needs --map). Text only:
    /// the JSON document's shape does not change (ADR-0033 D7).
    #[arg(long, conflicts_with = "json")]
    objects: bool,

    /// Also print the members of the struct or union with this name, with its padding, from the image's
    /// DWARF (ADR-0046 D11-2). `struct foo`, `foo` or a typedef name. Text only. Not with --images.
    #[arg(long, value_name = "NAME", conflicts_with_all = ["json", "images"])]
    layout: Option<String>,

    /// Also print every function's frame size from the image's `.debug_frame` (ADR-0046 D11-3), largest
    /// first. Text only. Not with --images.
    #[arg(long, conflicts_with_all = ["json", "images"])]
    frames: bool,

    /// GCC `-fstack-usage` output to check the frame sizes against: a `.su` file, or a directory searched
    /// for them. Repeatable. A difference is reported, not resolved. Text only. Not with --images.
    #[arg(long, value_name = "PATH", conflicts_with_all = ["json", "images"])]
    su: Vec<PathBuf>,

    /// Write a Markdown report (GFM, no HTML) for a pull request or a review record, without replacing an
    /// existing file. It is a reading copy and never part of a release bundle.
    #[arg(long, value_name = "FILE")]
    markdown: Option<PathBuf>,

    /// Also store this analysis in the local FirmwareSight store, so it appears in the desktop's History
    /// and Trends (ADR-0042). Off by default: without it the CLI writes nothing.
    #[arg(long)]
    record: bool,

    /// The store file `--record` writes. Defaults to the desktop's own store on this machine.
    #[arg(long, value_name = "FILE", requires = "record")]
    store: Option<PathBuf>,

    /// Record the commit this image was built from, as declared by the build (ADR-0044). A full 40- or
    /// 64-character lowercase hex commit id.
    #[arg(long, value_name = "SHA", requires = "record", value_parser = commit_id)]
    commit: Option<String>,

    /// With --commit: the build had uncommitted changes.
    #[arg(long, requires = "commit")]
    dirty: bool,

    /// With --commit: the build configuration's name (1-64 of A-Z a-z 0-9 . _ -).
    #[arg(long, value_name = "NAME", requires = "commit", value_parser = config_name)]
    config: Option<String>,

    /// Also record the Git HEAD of this workspace as observed when recording (ADR-0044). It says where the
    /// workspace is now, not which commit the image was built from.
    #[arg(long, value_name = "DIR", requires = "record")]
    workspace: Option<PathBuf>,
}

#[derive(Debug, Parser)]
#[command(group(clap::ArgGroup::new("base_side").args(["base_root", "base_from_store"]).multiple(false)))]
struct DiffArgs {
    /// The older ELF artifact. Deltas are measured from this side. Not with --images.
    #[arg(required_unless_present = "images", conflicts_with = "images")]
    old: Option<PathBuf>,

    /// The newer ELF artifact. Deltas are measured to this side. Not with --images.
    #[arg(required_unless_present = "images", conflicts_with = "images")]
    new: Option<PathBuf>,

    /// Compare every `[[images]]` entry with the same path under --base-root, or with its stored build of
    /// --base-commit under --base-from-store (ADR-0045).
    #[arg(
        long,
        requires = "base_side",
        conflicts_with_all = ["old_map", "new_map", "html", "svg", "png", "report_html"]
    )]
    images: bool,

    /// With --images: take each image's base from the local store instead of a build tree. The base is the
    /// stored build of --base-commit whose configuration name is the entry's name. When the store holds
    /// none, or several with different bytes, the image is not compared (ADR-0045 D8).
    #[arg(long, requires_all = ["images", "base_commit"])]
    base_from_store: bool,

    /// With --images: the directory holding firmwaresight.toml. Defaults to the current directory.
    #[arg(long, value_name = "DIR")]
    project: Option<PathBuf>,

    /// With --images: the newer build tree. Defaults to the project directory.
    #[arg(long, value_name = "DIR")]
    root: Option<PathBuf>,

    /// With --images: the older build tree, holding each image at the same relative path.
    #[arg(long, value_name = "DIR")]
    base_root: Option<PathBuf>,

    /// With --images: run only this entry. Repeatable.
    #[arg(long, value_name = "NAME", value_parser = config_name)]
    image: Vec<String>,

    /// Linker MAP file (GNU ld, armlink or IAR ILINK) for the older artifact.
    #[arg(long, value_name = "FILE")]
    old_map: Option<PathBuf>,

    /// Linker MAP file (GNU ld, armlink or IAR ILINK) for the newer artifact.
    #[arg(long, value_name = "FILE")]
    new_map: Option<PathBuf>,

    /// Emit exactly one machine-readable diff document on stdout.
    #[arg(long)]
    json: bool,

    /// Write the deterministic self-contained HTML report to this file.
    #[arg(long, value_name = "FILE")]
    html: Option<PathBuf>,

    /// Write a standalone visual SVG summary without replacing an existing file.
    #[arg(long, value_name = "FILE")]
    svg: Option<PathBuf>,

    /// Write a standalone visual PNG summary without replacing an existing file.
    #[arg(long, value_name = "FILE")]
    png: Option<PathBuf>,

    /// Write a self-contained print-ready HTML report without replacing an existing file.
    #[arg(long, value_name = "FILE")]
    report_html: Option<PathBuf>,

    /// Write a Markdown report (GFM, no HTML) for a pull request or a review record, without replacing an
    /// existing file. It is a reading copy and never part of a release bundle.
    #[arg(long, value_name = "FILE")]
    markdown: Option<PathBuf>,

    /// A short Markdown block for a pull-request comment or a CI job summary (ADR-0040).
    #[arg(long, value_name = "FILE")]
    summary_md: Option<PathBuf>,

    /// Also store both builds in the local store, with their embedded provenance (ADR-0042, ADR-0044).
    #[arg(long)]
    record: bool,

    /// The store `--record` writes and the freshness check reads. Defaults to the desktop's own store.
    /// Without --store or --record the store is not touched.
    #[arg(long, value_name = "FILE")]
    store: Option<PathBuf>,

    /// The commit the older build should come from; prints its freshness verdict (ADR-0044).
    #[arg(long, value_name = "SHA", value_parser = commit_id)]
    base_commit: Option<String>,

    /// The commit the newer build should come from; prints its freshness verdict (ADR-0044).
    #[arg(long, value_name = "SHA", value_parser = commit_id)]
    target_commit: Option<String>,

    /// Exit 7 when the older build is STALE against --base-commit. Every other verdict passes.
    #[arg(long, requires = "base_commit")]
    require_fresh_baseline: bool,
}

#[derive(Debug, Parser)]
struct GateArgs {
    /// Directory holding `firmwaresight.toml`. Its policy is what the Gate evaluates against.
    /// `firmwaresight-accepted.toml` beside it, if there is one, names the growth reviews the project has
    /// accepted (ADR-0047).
    #[arg(long, value_name = "DIR", default_value = ".")]
    project: PathBuf,

    /// The artifact this release ships. Not with --images.
    #[arg(
        long,
        value_name = "FILE",
        required_unless_present = "images",
        conflicts_with = "images"
    )]
    artifact: Option<PathBuf>,

    /// Evaluate the Gate for every `[[images]]` entry of firmwaresight.toml instead of one artifact (ADR-0045).
    #[arg(
        long,
        conflicts_with_all = ["map", "baseline", "baseline_map", "attach"]
    )]
    images: bool,

    /// With --images: the build tree the entry paths are read under. Defaults to the project directory.
    #[arg(long, value_name = "DIR")]
    root: Option<PathBuf>,

    /// With --images: the baseline build tree, holding each image at the same relative path. Without it,
    /// growth is unknown for every image and follows `on_unknown`, as `gate` without `--baseline`.
    #[arg(long, value_name = "DIR")]
    baseline_root: Option<PathBuf>,

    /// With --images: run only this entry. Repeatable.
    #[arg(long, value_name = "NAME", value_parser = config_name)]
    image: Vec<String>,

    /// Linker MAP file (GNU ld, armlink or IAR ILINK) for the shipped artifact.
    #[arg(long, value_name = "FILE")]
    map: Option<PathBuf>,

    /// The baseline build to measure growth against, when `[diff]` names a threshold.
    #[arg(long, value_name = "FILE")]
    baseline: Option<PathBuf>,

    /// Linker MAP file (GNU ld, armlink or IAR ILINK) for the baseline artifact.
    #[arg(long, value_name = "FILE")]
    baseline_map: Option<PathBuf>,

    /// A BIN or Intel HEX file this release ships as byte evidence. Repeatable, one per file.
    ///
    /// A relative path is read against the current working directory, not against the project directory
    /// named by `--project`: the attachment is observed before any project-relative path is built.
    /// `release prepare --attach` reads the same flag from the project directory instead, so one relative
    /// name reaches two different files depending on the verb.
    ///
    /// FirmwareSight records the file's size and SHA-256 under a kind its name declares, and does not
    /// analyze it. A `.bin` is declared `bin`, a `.hex` is declared `hex`, in any letter case, and any other
    /// name is declared `unknown` — which satisfies no required kind. Nothing here reads the file as a
    /// container, so no name promises valid records, an address span or symbols.
    #[arg(long, value_name = "FILE")]
    attach: Vec<PathBuf>,

    /// Emit exactly one gate-results JSON document on stdout.
    #[arg(long)]
    json: bool,

    /// Write a Markdown report (GFM, no HTML) for a pull request or a review record, without replacing an
    /// existing file. It is a reading copy and never part of a release bundle.
    #[arg(long, value_name = "FILE")]
    markdown: Option<PathBuf>,

    /// The Gate as a JUnit test suite, one test case per rule (ADR-0040).
    #[arg(long, value_name = "FILE")]
    junit: Option<PathBuf>,

    /// A short Markdown block for a pull-request comment or a CI job summary (ADR-0040).
    #[arg(long, value_name = "FILE")]
    summary_md: Option<PathBuf>,
}

fn main() -> ExitCode {
    // Diagnostics belong on stderr so that `--json` stdout stays a single clean document.
    // Dependency diagnostics can contain font/source host paths. Only our typed,
    // path-free operation events belong on the CLI output boundary, even with RUST_LOG=trace.
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_filter(tracing_subscriber::filter::filter_fn(|metadata| {
                    metadata.target() == "fwsight"
                })),
        )
        .init();

    // Parsing goes through `parse_from` rather than `Cli::parse`, because `parse` exits the
    // process itself: the frozen usage code would be clap's, not the one this table promises.
    let cli = match parse_from(std::env::args_os()) {
        Ok(cli) => cli,
        Err(code) => return ExitCode::from(code),
    };
    let operation_id = next_operation_id();

    match cli.command {
        Commands::Analyze(args) => run_analyze(args, &operation_id),
        Commands::Diff(args) => run_diff(args, &operation_id),
        Commands::Gate(args) => run_gate(args, &operation_id),
        Commands::Release(args) => match args.command {
            ReleaseCommands::Prepare(prepare) => run_release_prepare(prepare, &operation_id),
        },
        Commands::Project(args) => match args.command {
            ProjectCommands::Doctor(doctor) => run_project_doctor(doctor),
        },
    }
}

fn run_project_doctor(args: ProjectDoctorArgs) -> ExitCode {
    match inspect_project(&args.project) {
        Ok(readiness) => {
            print_project_readiness(&readiness);
            images::print_doctor_images(&args.project);
            ExitCode::from(EXIT_OK)
        }
        Err(error) => {
            eprintln!(
                "error: project configuration could not be loaded; correct `firmwaresight.toml` (code {})",
                error.code()
            );
            ExitCode::from(EXIT_USAGE)
        }
    }
}

fn print_project_readiness(readiness: &ProjectReadiness) {
    println!("Project readiness — configuration and workspace observation; not a Gate result");
    println!("Project: {}", readiness.project_name);
    println!(
        "Schema: {} · policy SHA-256 {}",
        readiness.schema_version, readiness.policy_sha256
    );
    if readiness.warnings.is_empty() {
        println!("Configuration findings: none reported");
    } else {
        println!("Configuration findings: {}", readiness.warnings.len());
        for warning in &readiness.warnings {
            println!("  - {warning}");
        }
    }
    if readiness.unknown_key_count > 0 {
        println!(
            "Unsupported configuration keys: {} (key values are not displayed)",
            readiness.unknown_key_count
        );
    }
    match (&readiness.git.head_commit, readiness.git.clean) {
        (Some(head), Some(clean)) => println!(
            "Git: available · HEAD {} · workspace {}",
            &head[..head.len().min(12)],
            if clean { "clean" } else { "modified" }
        ),
        _ => println!(
            "Git: Unknown · {}",
            readiness
                .git
                .unknown_reason
                .as_deref()
                .unwrap_or("workspace facts could not be established")
        ),
    }
    match &readiness.release_notes {
        None => println!("Release Notes: not configured"),
        Some(ReadinessNotes::Present { sha256 }) => println!(
            "Release Notes: present{}",
            sha256
                .as_ref()
                .map(|value| format!(" · SHA-256 {value}"))
                .unwrap_or_default()
        ),
        Some(ReadinessNotes::Missing) => println!("Release Notes: missing"),
        Some(ReadinessNotes::Unreadable { reason }) => {
            println!("Release Notes: Unknown · {reason}")
        }
    }
    if readiness.required_artifacts.is_empty() {
        println!("Required artifacts: none declared");
    } else {
        let kinds = readiness
            .required_artifacts
            .iter()
            .map(|artifact| artifact.kind.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "Required artifacts declared by policy: {kinds}; attached build evidence not checked"
        );
    }
    println!("Build evidence: not checked; select a build and run Analyze/Gate.");
    println!("Next: run `fwsight gate --project <DIR> --artifact <FILE>` to evaluate policy.");
}

/// A per-run identifier for diagnostics. It is deliberately never written into the
/// deterministic JSON payload, whose output must be reproducible across runs.
fn next_operation_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("op-{:x}-{:x}", std::process::id(), nanos)
}

fn run_analyze(args: AnalyzeArgs, operation_id: &str) -> ExitCode {
    if outputs_collide(&[&args.svg, &args.png, &args.report_html, &args.markdown]) {
        return report_export_error(SAME_DESTINATION, args.json, operation_id);
    }
    if args.images {
        return images::run_analyze(args, operation_id);
    }
    if args.project.is_some() || args.root.is_some() || !args.image.is_empty() {
        return images_only();
    }
    // clap requires the path whenever --images is absent.
    let Some(path) = args.path.clone() else {
        return ExitCode::from(EXIT_USAGE);
    };
    let guard = match args.max_bytes {
        Some(limit) => GuardConfig::with_limit(limit),
        None => GuardConfig::default(),
    };

    let mut request = AnalysisRequest::new(path.clone()).with_guard(guard);
    if let Some(map_path) = &args.map {
        request = request.with_map(map_path.clone());
    }

    // The .su files the user named are read first: a run that cannot read them stops before it writes
    // anything.
    let stack_usage = if args.su.is_empty() {
        None
    } else {
        match firmwaresight_artifact::stack_usage::read(&args.su) {
            Ok(usage) => Some(usage),
            Err(err) => {
                eprintln!(
                    "error: {err} (code {}, operation {operation_id})",
                    err.stable_code()
                );
                return ExitCode::from(EXIT_PARSE_IMPORT);
            }
        }
    };

    match pipeline::analyze(&request) {
        Ok(analysis) => {
            let dto = AnalyzeResultDto::from_snapshot(&analysis.snapshot, &file_name(&path));

            if args.svg.is_some() || args.png.is_some() || args.report_html.is_some() {
                let report = VisualReport::analyze(&dto, &analysis.memory.region_usage);
                if let Some(code) = write_visual_exports(
                    &report,
                    &args.svg,
                    &args.png,
                    &args.report_html,
                    args.json,
                    operation_id,
                ) {
                    return ExitCode::from(code);
                }
            }

            if let Some(path) = &args.markdown {
                let text = markdown::analysis_with_reserve(
                    &dto,
                    &analysis.memory.region_usage,
                    &analysis.script_reserve(),
                );
                if let Some(code) = write_markdown(path, &text, args.json, operation_id) {
                    return ExitCode::from(code);
                }
            }

            // Like the exports, before stdout: a failed record leaves one document (the error) under
            // --json, never the analysis followed by an error.
            if args.record {
                let declared = declared_records(&args, &path);
                let recorded = open_store(args.store.as_deref(), args.json, operation_id).and_then(
                    |mut db| {
                        record(&mut db, &analysis, &declared, args.json, operation_id)?;
                        Ok(db)
                    },
                );
                match recorded {
                    Ok(db) => report_recorded_provenance(&db, &analysis, &path, &declared),
                    Err(code) => return ExitCode::from(code),
                }
            }

            if args.json {
                // stdout carries nothing but the JSON document.
                print!("{}", render::render_json(&dto));
            } else {
                let inlined = inline::attribution(&analysis);
                let source_files = sources::split(&analysis);
                let types = layout::layouts(&analysis);
                let function_frames = frames::frames(
                    &analysis,
                    stack_usage.as_ref().map(|usage| usage.rows.as_slice()),
                );
                print!(
                    "{}{}{}{}{}",
                    render::render_human_with_reserve(
                        &dto,
                        &analysis.memory.region_usage,
                        &analysis.script_reserve()
                    ),
                    firmwaresight_report::sources::render_analysis(&source_files, args.objects),
                    firmwaresight_report::inlining::render_analysis(&inlined),
                    firmwaresight_report::layout::render_analysis(&types),
                    firmwaresight_report::frames::render_analysis(
                        &function_frames,
                        args.frames || stack_usage.is_some()
                    )
                );
                if let Some(name) = &args.layout {
                    print!(
                        "{}",
                        firmwaresight_report::layout::render_types(&types, name)
                    );
                }
                if args.frames {
                    print!(
                        "{}",
                        firmwaresight_report::frames::render_frames(&function_frames)
                    );
                }
                if args.objects {
                    print!(
                        "{}",
                        render::render_objects(object_summary(&analysis).as_ref())
                    );
                }
                eprintln!("diagnostics: map {}", map_state(&analysis));
                eprintln!("diagnostics: inlining {}", inline::state(&inlined));
                eprintln!("diagnostics: layout {}", layout::state(&types));
                if source_files.has_partitions() || analysis.snapshot.lto_evidence().is_some() {
                    eprintln!("diagnostics: sources {}", sources::state(&source_files));
                }
                match &stack_usage {
                    Some(usage) => eprintln!(
                        "diagnostics: frames {}; .su {} file(s), {} row(s), {} malformed line(s)",
                        frames::state(&function_frames),
                        usage.files,
                        usage.rows.len(),
                        usage.malformed
                    ),
                    None => eprintln!("diagnostics: frames {}", frames::state(&function_frames)),
                }
                eprintln!("diagnostics: provenance {}", provenance_line(&analysis));
                eprintln!(
                    "diagnostics: hash {} ms, read {} ms, parse {} ms, normalize {} ms, operation {operation_id}",
                    analysis.input.hash_ms,
                    analysis.input.read_ms,
                    analysis.parse_ms,
                    analysis.normalize_ms
                );
            }
            ExitCode::from(EXIT_OK)
        }
        Err(err) => {
            let envelope =
                render::ErrorEnvelope::new(err.stable_code(), err.user_message(), operation_id)
                    .with_remediation(err.remediation());

            if args.json {
                // Errors are still machine-readable under --json, and still the only document.
                println!("{}", envelope.to_json());
            }
            eprintln!(
                "error: {} (code {}, operation {operation_id})",
                envelope.message, envelope.code
            );
            if matches!(err, ArtifactError::MapUnsupported { .. }) {
                eprintln!("next: {}", err.remediation());
            }
            tracing::error!(operation_id, code = err.stable_code(), "analysis failed");
            ExitCode::from(exit_code_for(&err))
        }
    }
}

/// Compare two artifacts. Each side is analyzed with the same pipeline `analyze` uses, then handed
/// to Core, which owns every diff rule.
fn run_diff(args: DiffArgs, operation_id: &str) -> ExitCode {
    if args.images {
        return images::run_diff(args, operation_id);
    }
    if args.project.is_some()
        || args.root.is_some()
        || args.base_root.is_some()
        || args.base_from_store
        || !args.image.is_empty()
    {
        return images_only();
    }
    // clap requires both paths whenever --images is absent.
    let (Some(old), Some(new)) = (args.old.clone(), args.new.clone()) else {
        return ExitCode::from(EXIT_USAGE);
    };
    // `--html` replaces its file, so a Markdown or visual export naming the same file would be silently lost.
    if outputs_collide(&[
        &args.html,
        &args.svg,
        &args.png,
        &args.report_html,
        &args.markdown,
        &args.summary_md,
    ]) {
        return report_export_error(SAME_DESTINATION, args.json, operation_id);
    }
    let base = match analyze_side(&old, args.old_map, "old", args.json, operation_id) {
        Ok(analysis) => analysis,
        Err(code) => return ExitCode::from(code),
    };
    let target = match analyze_side(&new, args.new_map, "new", args.json, operation_id) {
        Ok(analysis) => analysis,
        Err(code) => return ExitCode::from(code),
    };

    let base_input = DiffSnapshotInput::from_snapshot(&base.snapshot);
    let target_input = DiffSnapshotInput::from_snapshot(&target.snapshot);

    let result = match compare(&base_input, &target_input) {
        Ok(result) => result,
        Err(err) => return report_diff_error(&err, args.json, operation_id),
    };

    // ADR-0044 D6: record, then assess. Both before any export or stdout, so a store failure leaves one
    // document under --json and the exports carry the same verdicts as the report. Without --record or
    // --store the store is not opened.
    let mut db = None;
    if args.record || args.store.is_some() {
        match open_store(args.store.as_deref(), args.json, operation_id) {
            Ok(opened) => db = Some(opened),
            Err(code) => return ExitCode::from(code),
        }
    }
    if args.record
        && let Some(db) = db.as_mut()
    {
        for analysis in [&base, &target] {
            if let Err(code) = record(db, analysis, &[], args.json, operation_id) {
                return ExitCode::from(code);
            }
        }
    }
    let mut assessed: [Option<Freshness>; 2] = [None, None];
    for (slot, (expected, analysis, path)) in assessed.iter_mut().zip([
        (&args.base_commit, &base, &old),
        (&args.target_commit, &target, &new),
    ]) {
        let Some(expected) = expected else { continue };
        match build_provenance(analysis, path, db.as_ref(), expected) {
            Ok(side) => *slot = Some(provenance::assess(expected, &side)),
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
    let [base_freshness, target_freshness] = assessed;

    let reserve_diff = ScriptReserveDiff {
        base: base.script_reserve(),
        target: target.script_reserve(),
    };
    let (base_inline, target_inline) = (inline::attribution(&base), inline::attribution(&target));
    let inline_diff =
        firmwaresight_core::domain::inlining::compare(&base_inline, &target_inline, &result);
    let (base_types, target_types) = (layout::layouts(&base), layout::layouts(&target));
    let layout_diff = firmwaresight_core::domain::layout::compare(&base_types, &target_types);
    let (base_frames, target_frames) = (frames::frames(&base, None), frames::frames(&target, None));
    let frame_diff = firmwaresight_core::domain::frames::compare(
        &base_frames,
        &target_frames,
        &result.symbol_changes,
    );
    let source_diff = firmwaresight_core::domain::sources::compare(
        sources::split(&base),
        sources::split(&target),
    );
    let dto = DiffResultDto::from_diff(&result)
        .with_freshness(base_freshness.as_ref(), target_freshness.as_ref())
        .with_script_reserve(&reserve_diff)
        .with_inlining(&inline_diff)
        .with_layout(&layout_diff)
        .with_frames(&frame_diff)
        .with_sources(&source_diff);

    if args.svg.is_some() || args.png.is_some() || args.report_html.is_some() {
        let report = VisualReport::compare(&dto, &result);
        if let Some(code) = write_visual_exports(
            &report,
            &args.svg,
            &args.png,
            &args.report_html,
            args.json,
            operation_id,
        ) {
            return ExitCode::from(code);
        }
    }

    // The export is written before anything is printed: a run that cannot produce the file the user
    // asked for must not already have announced success on stdout.
    if let Some(path) = &args.markdown
        && let Some(code) = write_markdown(
            path,
            &format!(
                "{}{}{}{}{}",
                markdown::comparison_with_reserve(&result, &reserve_diff),
                firmwaresight_report::sources::markdown_diff(dto.sources.as_ref()),
                firmwaresight_report::inlining::markdown_diff(&inline_diff),
                firmwaresight_report::layout::markdown_diff(&layout_diff),
                firmwaresight_report::frames::markdown_diff(&frame_diff)
            ),
            args.json,
            operation_id,
        )
    {
        return ExitCode::from(code);
    }
    if let Some(path) = &args.summary_md
        && let Some(code) = write_export(
            path,
            &summary::comparison_with_freshness(
                &result,
                base_freshness.as_ref(),
                target_freshness.as_ref(),
            ),
            "summary Markdown",
            args.json,
            operation_id,
        )
    {
        return ExitCode::from(code);
    }
    if let Some(path) = &args.html {
        let html = diff_render::render_html(&dto);
        if std::fs::write(path, html).is_err() {
            return report_export_error(
                "Could not write the detailed HTML export.",
                args.json,
                operation_id,
            );
        }
    }

    if args.json {
        // Streamed: the document of two large images runs to tens of MB, and holding it as one string
        // beside the DTO was the largest single allocation of a diff (PERF-04). The bytes are
        // `render_json`'s. A failed write ends the process as `print!` did.
        let mut out = std::io::BufWriter::new(std::io::stdout().lock());
        if let Err(err) =
            diff_render::write_json(&dto, &mut out).and_then(|()| std::io::Write::flush(&mut out))
        {
            panic!("failed printing to stdout: {err}");
        }
    } else {
        print!(
            "{}",
            diff_render::render_human_with_reserve(&result, &reserve_diff)
        );
        print!(
            "{}{}{}{}{}",
            diff_render::render_freshness(base_freshness.as_ref(), target_freshness.as_ref()),
            firmwaresight_report::sources::render_diff(dto.sources.as_ref()),
            firmwaresight_report::inlining::render_diff(&inline_diff),
            firmwaresight_report::layout::render_diff(&layout_diff),
            firmwaresight_report::frames::render_diff(&frame_diff)
        );
        eprintln!("diagnostics: old map {}", map_state(&base));
        eprintln!("diagnostics: new map {}", map_state(&target));
        eprintln!(
            "diagnostics: inlining old {} · new {}",
            inline::state(&base_inline),
            inline::state(&target_inline)
        );
        eprintln!(
            "diagnostics: layout old {} · new {}",
            layout::state(&base_types),
            layout::state(&target_types)
        );
        eprintln!(
            "diagnostics: frames old {} · new {}",
            frames::state(&base_frames),
            frames::state(&target_frames)
        );
        if source_diff.any_partitions() {
            eprintln!(
                "diagnostics: sources old {} · new {}",
                sources::state(&source_diff.base),
                sources::state(&source_diff.target)
            );
        }
        if args.html.is_some() {
            eprintln!("diagnostics: html written to the requested file");
        }
        eprintln!("diagnostics: operation {operation_id}");
    }
    // The verdict is the exit code, after every requested output exists (ADR-0044 D6).
    if args.require_fresh_baseline
        && let Some(freshness) = &base_freshness
        && freshness.verdict == Verdict::Stale
    {
        eprintln!(
            "error: the base build is STALE against {}; --require-fresh-baseline stops here (exit {EXIT_STALE_BASELINE})",
            freshness.expected
        );
        return ExitCode::from(EXIT_STALE_BASELINE);
    }
    ExitCode::from(EXIT_OK)
}

/// Evaluate the release Gate for one artifact against one project's policy.
///
/// The four fact sources are the ones prompt §38 names: `firmwaresight.toml` in the project directory,
/// the artifact (and optional baseline) analyzed in this process, the workspace Git consulted read-only,
/// and the project-relative Release Notes file. Core decides what each of them means; this function only
/// assembles facts and prints the answer, and it stores nothing.
fn run_gate(args: GateArgs, operation_id: &str) -> ExitCode {
    if args.images {
        return images::run_gate(args, operation_id);
    }
    if args.root.is_some() || args.baseline_root.is_some() || !args.image.is_empty() {
        return images_only_flags("--root, --baseline-root and --image");
    }
    // clap requires --artifact whenever --images is absent.
    let Some(artifact) = args.artifact.clone() else {
        return ExitCode::from(EXIT_USAGE);
    };
    if outputs_collide(&[&args.markdown, &args.junit, &args.summary_md]) {
        return report_export_error(SAME_DESTINATION, args.json, operation_id);
    }
    let project = match LoadedProject::load(&args.project) {
        Ok(loaded) => loaded,
        Err(err) => return report_config_error(&err, args.json, operation_id),
    };
    let mut acceptances = match Acceptances::load(&project, args.json, operation_id) {
        Ok(acceptances) => acceptances,
        Err(code) => return code,
    };

    let target = match analyze_side(
        &artifact,
        args.map.clone(),
        "artifact",
        args.json,
        operation_id,
    ) {
        Ok(analysis) => analysis,
        Err(code) => return ExitCode::from(code),
    };

    // A baseline is compared with the same Core diff `fwsight diff` runs, so the growth a Gate blocks
    // on and the growth a release owner reads in Compare are one calculation, not two (§23).
    let growth = match &args.baseline {
        None => GateGrowthFacts::without_baseline(),
        Some(path) => {
            let base = match analyze_side(
                path,
                args.baseline_map.clone(),
                "baseline",
                args.json,
                operation_id,
            ) {
                Ok(analysis) => analysis,
                Err(code) => return ExitCode::from(code),
            };
            let base_input = DiffSnapshotInput::from_snapshot(&base.snapshot);
            let target_input = DiffSnapshotInput::from_snapshot(&target.snapshot);
            match compare(&base_input, &target_input) {
                Ok(diff) => growth_facts(&diff),
                Err(err) => return report_diff_error(&err, args.json, operation_id),
            }
        }
    };

    let git = GitProbe::system().observe(&project.root);
    let release_notes = project
        .policy
        .require_release_notes
        .then(|| observe_release_notes(&project.root, &project.policy.release_notes_path));
    let facts = SnapshotFacts::from_snapshot(&target.snapshot);
    let selections = attachment_selections(&args.attach);
    let attached = match observe_selections(&selections) {
        Ok(rows) => rows,
        Err(error) => return report_attachment_error(&error, args.json, operation_id),
    };
    let context = build_context_with_attachments(
        &GateRunRequest {
            target: &facts,
            growth,
            git: &git,
            policy: project.policy.clone(),
            release_notes,
        },
        &attached,
    );

    let run = run_id(&context);
    let evaluation = context.evaluate(&run);
    let dto = GateResultsDto::from_evaluation(
        &context,
        &evaluation,
        &project.policy_sha256,
        project.config.schema_version,
    );
    let dto = acceptances.apply(None, &context, &evaluation, dto);

    if let Some(path) = &args.markdown {
        let text = markdown::gate(&dto);
        if let Some(code) = write_markdown(path, &text, args.json, operation_id) {
            return ExitCode::from(code);
        }
    }
    if let Some(path) = &args.junit
        && let Some(code) = write_export(path, &junit::gate(&dto), "JUnit", args.json, operation_id)
    {
        return ExitCode::from(code);
    }
    if let Some(path) = &args.summary_md
        && let Some(code) = write_export(
            path,
            &summary::gate(&dto),
            "summary Markdown",
            args.json,
            operation_id,
        )
    {
        return ExitCode::from(code);
    }

    if args.json {
        // stdout carries nothing but the Gate document.
        print!("{}", gate_render::render_json(&dto));
    } else {
        print!(
            "{}",
            gate_render::render_human_accepted(
                &evaluation,
                &project.policy_sha256,
                dto.extensions.acceptance.as_ref()
            )
        );
    }
    // These lines are diagnostics in both modes: they say what the run read and that the CLI
    // stored nothing, which is exactly the stderr half of the `--json` contract (§39).
    eprintln!("diagnostics: map {}", map_state(&target));
    if let Some(baseline) = &args.baseline {
        eprintln!("diagnostics: baseline {}", file_name(baseline));
    }
    if !attached.is_empty() {
        // The kinds stated back as the names declared them, before the document says the same thing: this is
        // the stderr half of the `--json` contract (§39), and a release owner reading it learns that a
        // `--attach payload.img` was taken as `unknown`, not as a BIN they did not name.
        let declared: Vec<String> = attached
            .iter()
            .map(|row| format!("{}={}", row.file_name, row.kind.word()))
            .collect();
        eprintln!("diagnostics: attachments {}", declared.join(", "));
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

    ExitCode::from(gate_exit_code(severity_of(dto.disposition())))
}

/// Which process code a verdict produces. `UNKNOWN` never arrives as its own answer here: Core carried
/// the rule's disposition into the aggregate's effective severity, so a gap mapped to review exits 4
/// and a gap mapped to block exits 5 (prompt §39).
#[must_use]
pub const fn gate_exit_code(severity: EffectiveSeverity) -> u8 {
    match severity {
        EffectiveSeverity::Pass => EXIT_OK,
        EffectiveSeverity::Review => EXIT_GATE_REVIEW,
        EffectiveSeverity::Block => EXIT_GATE_BLOCK,
    }
}

/// The severity a Gate document's disposition word names. The words are Core's own, so an unknown one cannot
/// arrive; it would be read as the worst answer, never as a pass.
fn severity_of(word: &str) -> EffectiveSeverity {
    [EffectiveSeverity::Pass, EffectiveSeverity::Review]
        .into_iter()
        .find(|severity| severity.as_str() == word)
        .unwrap_or(EffectiveSeverity::Block)
}

/// Publish one Release Bundle (§33) and report which code the run earns (§34).
///
/// The Gate is run by the same engine the desktop exports through — `prepare` recomputes the run from the
/// project, Git and artifact facts and refuses anything that does not aggregate to `PASS` — so the command
/// line neither re-derives a verdict nor keeps a second copy of the rule that requires one (§35). It has no
/// review history and prompts for nothing, so a REVIEW here means a finding nobody accepted yet, which ends
/// the run at 4 with nothing written rather than bundling around it (§33).
fn run_release_prepare(args: ReleasePrepareArgs, operation_id: &str) -> ExitCode {
    let project = match LoadedProject::load(&args.project) {
        Ok(loaded) => loaded,
        Err(err) => return report_config_error(&err, args.json, operation_id),
    };

    let target = match analyze_side(
        &args.artifact,
        args.map.clone(),
        "artifact",
        args.json,
        operation_id,
    ) {
        Ok(analysis) => analysis,
        Err(code) => return ExitCode::from(code),
    };

    // One comparison, shipped as `diff.json` and read by the Gate's growth rule from the same bytes: the
    // delta a release owner counts in the bundle is the delta that was scored (§23).
    let comparison = match &args.baseline {
        None => None,
        Some(path) => {
            let base = match analyze_side(
                path,
                args.baseline_map.clone(),
                "baseline",
                args.json,
                operation_id,
            ) {
                Ok(analysis) => analysis,
                Err(code) => return ExitCode::from(code),
            };
            let base_input = DiffSnapshotInput::from_snapshot(&base.snapshot);
            let target_input = DiffSnapshotInput::from_snapshot(&target.snapshot);
            match compare(&base_input, &target_input) {
                Ok(diff) => Some(diff),
                Err(err) => return report_diff_error(&err, args.json, operation_id),
            }
        }
    };

    let git = GitProbe::system().observe(&project.root);
    // `acceptances` is empty and `selected_run_id` is None because the command line holds neither: review
    // acceptance is a Desktop audit action stored against a recorded run (§33).
    let request = BundleRequest {
        project: &project,
        git: &git,
        snapshot: &target.snapshot,
        comparison: comparison.as_ref(),
        selected_run_id: None,
        acceptances: &[],
        fwsight_version: pipeline::FWSIGHT_VERSION,
    };

    let selections = attachment_selections(&args.attach);

    let plan = match prepare_with_attachments(&request, &selections) {
        Ok(plan) => plan,
        Err(error) => {
            return report_bundle_error(&error, release_exit_code(&error), args.json, operation_id);
        }
    };
    // §28 re-checks every input against what the preview was built from, so the second `publish` argument is
    // not a formality: a file that moved between the two calls stops the write — and that now includes an
    // attached file, which the same call re-observes by path before anything is created.
    let outcome = match plan.publish_with_attachments(&request, &selections, &args.out, args.force)
    {
        Ok(outcome) => outcome,
        Err(error) => {
            return report_bundle_error(&error, release_exit_code(&error), args.json, operation_id);
        }
    };

    if args.json {
        // The stdout copy is the bundle copy: one string, read from the plan that wrote those bytes (§34).
        print!("{}", plan.manifest_document());
    } else {
        print!(
            "Release bundle written\n\
             \x20 directory   {}\n\
             \x20 release     {}\n\
             \x20 version     {}\n\
             \x20 gate run    {}\n\
             \x20 files       {} ({} bytes)\n\
             \x20 artifacts   {}\n\
             \x20 comparison  {}\n\
             \x20 notes       {}\n",
            outcome.directory_name,
            outcome.release_id,
            outcome.release_version,
            outcome.gate_run_id,
            outcome.verification.file_count,
            outcome.verification.total_bytes,
            outcome.verification.artifact_count,
            yes_if(
                outcome.verification.carries_comparison,
                "shipped",
                "not shipped"
            ),
            yes_if(
                outcome.verification.carries_release_notes,
                "shipped",
                "not shipped"
            ),
        );
        if outcome.replaced {
            eprintln!("diagnostics: the recognized bundle that was there has been replaced");
        }
    }
    eprintln!("diagnostics: map {}", map_state(&target));
    if let Some(baseline) = &args.baseline {
        eprintln!("diagnostics: baseline {}", file_name(baseline));
    }
    eprintln!("diagnostics: git {}", git_state(&git));
    eprintln!("diagnostics: integrity verified against the bundle's own SHA256SUMS and manifest");
    eprintln!(
        "diagnostics: this run is not stored; the desktop Release page writes the release record"
    );
    for warning in &project.warnings {
        eprintln!("warning: {warning}");
    }
    eprintln!("diagnostics: operation {operation_id}");
    ExitCode::from(EXIT_OK)
}

/// One of two words, for the two lines of the human summary that report a conditional file.
#[must_use]
const fn yes_if(held: bool, present: &'static str, absent: &'static str) -> &'static str {
    if held { present } else { absent }
}

/// Which of §34's codes one refusal earns.
///
/// Core's aggregate decides 4 against 5, and it does so in the refusal itself: `GateNotReady` carries the
/// effective severity the aggregate produced, so the CLI reads the disposition rather than computing a second
/// one. A version that cannot be resolved is the §34 "version resolution error" and exits 2; everything about
/// the bundle — its sources, its destination, its own verification — is 6.
#[must_use]
fn release_exit_code(error: &BundleError) -> u8 {
    match error {
        BundleError::Release(ReleaseError::GateNotReady { disposition }) => {
            gate_exit_code(*disposition)
        }
        BundleError::Release(ReleaseError::VersionUnavailable { .. }) => EXIT_USAGE,
        _ => EXIT_EXPORT,
    }
}

/// Report a bundle refusal with the engine's own code and remediation, rather than a CLI re-wording of a
/// decision the engine made. Nothing was written, and the message carries no host path: every name in a
/// `BundleError` is bundle-relative or a display name (§34).
fn report_bundle_error(error: &BundleError, code: u8, json: bool, operation_id: &str) -> ExitCode {
    let envelope = render::ErrorEnvelope::new(error.code(), error.to_string(), operation_id)
        .with_remediation(error.remediation());
    if json {
        println!("{}", envelope.to_json());
    }
    eprintln!(
        "error: {} (code {}, operation {operation_id})",
        envelope.message, envelope.code
    );
    if matches!(error, BundleError::Attachment(_)) {
        eprintln!("{ATTACH_BASE_HINT_RELEASE}");
    }
    tracing::error!(operation_id, code = error.code(), "release bundle refused");
    ExitCode::from(code)
}

/// A config problem is a usage error (exit 2), never a Gate verdict: there is no run to score until the
/// policy can be read.
fn report_config_error(err: &ProjectError, json: bool, operation_id: &str) -> ExitCode {
    let envelope = render::ErrorEnvelope::new(err.code(), err.to_string(), operation_id)
        .with_remediation(match err {
            ProjectError::AcceptedUnreadable { .. } | ProjectError::AcceptedInvalid { .. } => {
                "Correct `firmwaresight-accepted.toml` in the project directory, or remove it. An \
                     acceptance FirmwareSight cannot read fully accepts nothing."
            }
            _ => {
                "Correct `firmwaresight.toml` in the project directory. FirmwareSight refuses a \
                     policy it cannot read fully rather than filling the gap with a default."
            }
        });
    if json {
        println!("{}", envelope.to_json());
    }
    eprintln!(
        "error: {} (code {}, operation {operation_id})",
        envelope.message, envelope.code
    );
    tracing::error!(operation_id, code = err.code(), "project config rejected");
    ExitCode::from(EXIT_USAGE)
}

/// The `--attach` arguments as the engine's own selection type, in the order they were typed.
///
/// Kind comes from the file name and from nowhere else, because `04_TECH/28` §9 freezes this command's
/// carrier as a repeatable `--attach <FILE>` with no kind flag. The name is the statement the release owner
/// made; recording anything stronger would be a format claim the CLI never tested, and recording nothing
/// would leave the engine with no declaration to bind (`ADR-0030` D-8).
fn attachment_selections(paths: &[PathBuf]) -> Vec<AttachmentSelection> {
    paths
        .iter()
        .map(|path| AttachmentSelection {
            path: path.clone(),
            declared_kind: declared_kind_for_path(path),
        })
        .collect()
}

/// Observe every selection on the engine's one observation path, stopping at the first refusal.
///
/// One path, not a CLI version of it: the digest, the length and the sanitized leaf a `gate` run binds are
/// the same three facts `release prepare` will re-derive from the same bytes before it writes them.
fn observe_selections(
    selections: &[AttachmentSelection],
) -> Result<Vec<ReleaseAttachment>, AttachmentError> {
    selections
        .iter()
        .map(|choice| observe_attachment(&choice.path, choice.declared_kind))
        .collect()
}

/// Which directory a relative `--attach` was read against, stated by role. `N01-F01` measured that the two
/// verbs differ, and neither an error code nor a leaf name tells a release owner which one applied to the
/// name they just typed. Neither line quotes the directory: a host path stays out of CLI output, which
/// `gate_cli.rs` pins for the refusal this hint travels with.
const ATTACH_BASE_HINT_GATE: &str =
    "hint: `gate` read that path from the current working directory";
const ATTACH_BASE_HINT_RELEASE: &str =
    "hint: `release prepare` read that path from the project directory named by --project";

/// Refuse an attachment the engine could not observe, in the engine's words and under the engine's code.
///
/// A file that cannot be read is an input this run could not take, which is the parse/import half of the
/// frozen table (3) rather than a verdict (4, 5) and rather than a write failure (6) — an attach failure on
/// the export path is a different event and travels as a `BundleError` through [`report_bundle_error`].
/// Nothing was written and no run was judged when this returns.
fn report_attachment_error(error: &AttachmentError, json: bool, operation_id: &str) -> ExitCode {
    let envelope = render::ErrorEnvelope::new(error.code(), error.to_string(), operation_id)
        .with_remediation(error.remediation());
    if json {
        println!("{}", envelope.to_json());
    }
    eprintln!(
        "error: {} (code {}, operation {operation_id})",
        envelope.message, envelope.code
    );
    eprintln!("{}", ATTACH_BASE_HINT_GATE);
    tracing::error!(
        operation_id,
        code = error.code(),
        "release attachment refused"
    );
    ExitCode::from(EXIT_PARSE_IMPORT)
}

/// One line about what the workspace Git said. It describes the *directory the release owner pointed
/// at*, and never claims the artifact was built from it (`04_TECH/24`, prompt §50).
fn git_state(git: &GitObservation) -> String {
    if !git.facts.available {
        return "not consulted".to_owned();
    }
    let dirty = match git.facts.dirty.value() {
        Some(true) => "dirty",
        Some(false) => "clean",
        None => "state unknown",
    };
    let tag = match git.facts.exact_tag.value() {
        Some(tag) => format!("tag {tag}"),
        None => "no exact tag".to_owned(),
    };
    let ambiguous = if git.ambiguous_tags() {
        " (several tags on HEAD)"
    } else {
        ""
    };
    format!("{dirty}, {tag}{ambiguous}")
}

/// The build's object and library usage, or `None` when its MAP supplied no object rows.
fn object_summary(
    analysis: &pipeline::Analysis,
) -> Option<firmwaresight_core::domain::attribution::AttributionSummary> {
    DiffSnapshotInput::from_snapshot(&analysis.snapshot).attribution
}

/// Analyze one side of a comparison. A failure here is an import failure, so no partial diff is
/// printed and the process exits 3.
fn analyze_side(
    path: &Path,
    map: Option<PathBuf>,
    side: &str,
    json: bool,
    operation_id: &str,
) -> Result<pipeline::Analysis, u8> {
    let mut request = AnalysisRequest::new(path.to_path_buf()).with_guard(GuardConfig::default());
    if let Some(map_path) = map {
        request = request.with_map(map_path);
    }

    pipeline::analyze(&request).map_err(|err| {
        let envelope =
            render::ErrorEnvelope::new(err.stable_code(), err.user_message(), operation_id)
                .with_details(format!("{side} side: {}", file_name(path)))
                .with_remediation(err.remediation());
        if json {
            println!("{}", envelope.to_json());
        }
        eprintln!(
            "error: {} (code {}, operation {operation_id})",
            envelope.message, envelope.code
        );
        tracing::error!(
            operation_id,
            side,
            code = err.stable_code(),
            "diff input failed"
        );
        exit_code_for(&err)
    })
}

/// `--project`, `--root`, `--base-root` and `--image` without `--images` (ADR-0045 D3). clap's `requires` does
/// not see a boolean flag's absence, so the rule is checked here, before any work, and reported the way clap
/// reports a usage error: one line on stderr and exit 2.
fn images_only() -> ExitCode {
    images_only_flags("--project, --root, --base-root, --base-from-store and --image")
}

/// [`images_only`] for a verb whose `--images`-only flags are another list (`gate` has its own `--project`).
fn images_only_flags(flags: &str) -> ExitCode {
    eprintln!("error: {flags} apply only with --images\n\nFor more information, try '--help'.");
    ExitCode::from(EXIT_USAGE)
}

/// Selecting the same build twice is a usage error, not an empty comparison. Answering with empty
/// tables would read as "nothing changed" rather than "nothing compared".
fn report_diff_error(err: &DiffError, json: bool, operation_id: &str) -> ExitCode {
    let (message, remediation) = match err {
        DiffError::SameSnapshot { snapshot_id } => (
            format!(
                "both sides resolve to the same snapshot ({snapshot_id}); there is nothing to compare"
            ),
            "Choose two different builds, or compare the same file against a rebuilt one.",
        ),
    };
    let envelope =
        render::ErrorEnvelope::new(err.code(), message, operation_id).with_remediation(remediation);
    if json {
        println!("{}", envelope.to_json());
    }
    eprintln!(
        "error: {} (code {}, operation {operation_id})",
        envelope.message, envelope.code
    );
    ExitCode::from(EXIT_USAGE)
}

/// One output boundary for export failures. Callers pass trusted static categories,
/// never destination names or raw OS errors, to either stream or tracing.
fn report_export_error(message: &'static str, json: bool, operation_id: &str) -> ExitCode {
    let envelope = render::ErrorEnvelope::new(
        render::EXPORT_FAILED_CODE,
        message,
        operation_id,
    )
    .with_remediation(
        "Choose a writable destination with an existing parent; for visual exports choose a new file, then retry.",
    );
    if json {
        println!("{}", envelope.to_json());
    }
    eprintln!(
        "error: {} (code {}, operation {operation_id}); {}",
        envelope.message,
        envelope.code,
        envelope.remediation.as_deref().unwrap_or_default()
    );
    tracing::error!(operation_id, "export failed");
    ExitCode::from(EXIT_EXPORT)
}

fn write_visual_exports(
    report: &VisualReport,
    svg: &Option<PathBuf>,
    png: &Option<PathBuf>,
    html: &Option<PathBuf>,
    json: bool,
    operation_id: &str,
) -> Option<u8> {
    for (path, format) in [
        (svg.as_ref(), VisualFormat::Svg),
        (png.as_ref(), VisualFormat::Png),
        (html.as_ref(), VisualFormat::Html),
    ] {
        let Some(path) = path else { continue };
        let result =
            visual::render(report, format).and_then(|bytes| visual::write_new(path, &bytes));
        if let Err(error) = result {
            let message = match error {
                visual::VisualError::Render => {
                    "Visual rendering failed; check installed local fonts and retry."
                }
                visual::VisualError::Exists => "Export destination exists; choose a new file.",
                visual::VisualError::Write => {
                    "Export could not be written; choose a writable directory and retry."
                }
            };
            report_export_error(message, json, operation_id);
            return Some(EXIT_EXPORT);
        }
        let label = match format {
            VisualFormat::Svg => "SVG",
            VisualFormat::Png => "PNG",
            VisualFormat::Html => "print HTML",
        };
        eprintln!("diagnostics: visual {label} export written");
    }
    None
}

const SAME_DESTINATION: &str = "Two exports name the same file; choose a separate file for each.";

/// Whether two of one command's exports name the same file (R6 review S3). Refused before any work, so
/// one export can never overwrite or block another written a moment earlier in the same run.
fn outputs_collide(paths: &[&Option<PathBuf>]) -> bool {
    let named: Vec<&PathBuf> = paths.iter().filter_map(|path| path.as_ref()).collect();
    named
        .iter()
        .enumerate()
        .any(|(i, path)| named[i + 1..].contains(path))
}

/// Report a store failure as exit 6 with the store's own code and words (ADR-0042 D4). Under `--json` the
/// error is the one document.
fn store_failure(
    code: &str,
    message: String,
    remediation: &str,
    json: bool,
    operation_id: &str,
) -> u8 {
    let envelope =
        render::ErrorEnvelope::new(code, message, operation_id).with_remediation(remediation);
    if json {
        println!("{}", envelope.to_json());
    }
    eprintln!(
        "error: {} (code {}, operation {operation_id}); {}",
        envelope.message,
        envelope.code,
        envelope.remediation.as_deref().unwrap_or_default()
    );
    tracing::error!(operation_id, code = envelope.code, "store failed");
    EXIT_EXPORT
}

/// Open the store `--store` names, or the desktop's own (ADR-0042 D2). Opening migrates an older store with
/// the desktop's backup, as `--record` always has.
fn open_store(
    store: Option<&Path>,
    json: bool,
    operation_id: &str,
) -> Result<firmwaresight_storage::Database, u8> {
    let path = match store {
        Some(path) => path.to_path_buf(),
        None => {
            let Some(path) = firmwaresight_storage::default_store_path() else {
                return Err(store_failure(
                    "ERR-STORAGE-4001",
                    "No application-data folder is set for this user, so the local store has no place."
                        .to_owned(),
                    "Name a store file with --store FILE.",
                    json,
                    operation_id,
                ));
            };
            // The desktop creates this folder on first start; a CLI that runs first creates it too.
            if let Some(parent) = path.parent()
                && let Err(err) = std::fs::create_dir_all(parent)
            {
                return Err(store_failure(
                    "ERR-STORAGE-4001",
                    format!("The local store folder could not be created: {err}"),
                    "Name a writable store file with --store FILE.",
                    json,
                    operation_id,
                ));
            }
            path
        }
    };
    firmwaresight_storage::Database::open(&path).map_err(|err| {
        store_failure(
            err.stable_code(),
            err.to_string(),
            err.remediation(),
            json,
            operation_id,
        )
    })
}

/// `--record` (ADR-0042, ADR-0044 D6): store the analysis, its embedded provenance and any `declared`
/// records in the local store the desktop reads, in one transaction.
///
/// The same project and the same call the desktop uses, so the same build is stored once whichever of
/// the two writes it first. A failure is exit 6 with the store's own code and words.
fn record(
    db: &mut firmwaresight_storage::Database,
    analysis: &pipeline::Analysis,
    declared: &[ProvenanceRecord],
    json: bool,
    operation_id: &str,
) -> Result<String, u8> {
    let mut records: Vec<ProvenanceRecord> =
        analysis.provenance.record().cloned().into_iter().collect();
    records.extend(declared.iter().cloned());
    let (outcome, writes) = db
        .record_build(
            firmwaresight_storage::LOCAL_PROJECT_ID,
            firmwaresight_storage::LOCAL_PROJECT_NAME,
            &analysis.snapshot,
            &records,
            analysis.toolchain_sha256.as_deref(),
        )
        .map_err(|err| {
            store_failure(
                err.stable_code(),
                err.to_string(),
                err.remediation(),
                json,
                operation_id,
            )
        })?;
    match &outcome {
        firmwaresight_storage::RecordOutcome::Stored(id) => {
            eprintln!("diagnostics: recorded build {id} in the local store");
        }
        firmwaresight_storage::RecordOutcome::AlreadyStored(id) => {
            eprintln!("diagnostics: build {id} was already recorded in the local store");
        }
    }
    for write in writes {
        match write {
            firmwaresight_storage::ProvenanceWrite::Stored(record) => eprintln!(
                "diagnostics: provenance {} commit {} recorded",
                record.source.as_str(),
                record.commit
            ),
            firmwaresight_storage::ProvenanceWrite::AlreadyStored(record) => eprintln!(
                "diagnostics: provenance {} commit {} was already recorded",
                record.source.as_str(),
                record.commit
            ),
            firmwaresight_storage::ProvenanceWrite::KeptEarlier { kept, .. } => eprintln!(
                "diagnostics: warning: provenance {} commit {} was recorded earlier with other values; the earlier record is kept",
                kept.source.as_str(),
                kept.commit
            ),
        }
    }
    Ok(outcome.build_id().to_owned())
}

/// What is known about one analyzed build's provenance: the image's own section and, with a store, the
/// store's records and the other images of `expected` (ADR-0044 D3).
fn build_provenance(
    analysis: &pipeline::Analysis,
    path: &Path,
    db: Option<&firmwaresight_storage::Database>,
    expected: &str,
) -> Result<BuildProvenance, firmwaresight_storage::StorageError> {
    let mut records: Vec<ProvenanceRecord> =
        analysis.provenance.record().cloned().into_iter().collect();
    let mut peers = None;
    if let Some(db) = db {
        let build_id = db.build_id_for_snapshot(analysis.snapshot.id().as_str())?;
        if let Some(build_id) = &build_id {
            for stored in db.build_provenance(build_id)? {
                if !records.contains(&stored) {
                    records.push(stored);
                }
            }
        }
        peers = Some(db.provenance_peers(expected, build_id.as_deref())?);
    }
    records.sort_by(|a, b| (a.source, &a.commit).cmp(&(b.source, &b.commit)));
    Ok(BuildProvenance {
        sha256: analysis.sha256().hex().to_owned(),
        file_name: file_name(path),
        toolchain_sha256: analysis.toolchain_sha256.clone(),
        records,
        embedded_note: match &analysis.provenance {
            EmbeddedProvenance::Malformed(reason) => Some(reason.clone()),
            _ => None,
        },
        peers,
        slot: None,
    })
}

/// The records `analyze --record --commit / --workspace` adds to the image's own (ADR-0044 D6), and one
/// diagnostics line for a workspace Git could not read.
fn declared_records(args: &AnalyzeArgs, path: &Path) -> Vec<ProvenanceRecord> {
    let mut records = Vec::new();
    if let Some(commit) = &args.commit {
        records.push(ProvenanceRecord {
            source: ProvenanceSource::DeclaredAtBuild,
            commit: commit.clone(),
            dirty: args.dirty.then_some(true),
            config: args.config.clone(),
            artifact_predates_head: None,
        });
    }
    if let Some(workspace) = &args.workspace {
        let probe = GitProbe::system();
        let observation = probe.observe(workspace);
        match observation.facts.head_commit.value() {
            Some(head) => {
                let modified = std::fs::metadata(path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .and_then(|age| i64::try_from(age.as_secs()).ok());
                let predates = match (modified, probe.head_commit_time(workspace)) {
                    (Some(modified), Some(committed)) => Some(modified < committed),
                    _ => None,
                };
                records.push(ProvenanceRecord {
                    source: ProvenanceSource::ObservedAtRecord,
                    commit: head.clone(),
                    dirty: observation.facts.dirty.value().copied(),
                    config: None,
                    artifact_predates_head: predates,
                });
            }
            None => eprintln!(
                "diagnostics: warning: no workspace provenance was recorded: {}",
                observation
                    .facts
                    .head_commit
                    .reason_if_unknown()
                    .unwrap_or("git could not say which commit the workspace is at")
            ),
        }
    }
    records
}

/// After `analyze --record`: what the stored provenance says about this build, as Core assesses it against
/// its own strongest commit (ADR-0044 D6). A source conflict, a dirty source, an image older than HEAD and
/// a peer finding are each one diagnostics line; a clean, consistent build prints nothing more.
fn report_recorded_provenance(
    db: &firmwaresight_storage::Database,
    analysis: &pipeline::Analysis,
    path: &Path,
    declared: &[ProvenanceRecord],
) {
    if let EmbeddedProvenance::Malformed(reason) = &analysis.provenance {
        eprintln!("diagnostics: warning: {reason}");
    }
    // Every commit this run recorded by the build's own evidence, embedded first; a workspace observation
    // only when there is none. A build may carry several commits (ADR-0044 correction 2), and each one
    // this run stated is the one its warnings belong to (review of D10b).
    let mut own: Vec<&ProvenanceRecord> = analysis.provenance.record().into_iter().collect();
    own.extend(
        declared
            .iter()
            .filter(|record| record.source == ProvenanceSource::DeclaredAtBuild),
    );
    if own.is_empty() {
        own.extend(declared.iter());
    }
    let mut commits: Vec<&str> = Vec::new();
    for record in own {
        if !commits.contains(&record.commit.as_str()) {
            commits.push(&record.commit);
        }
    }
    let note = match &analysis.provenance {
        EmbeddedProvenance::Malformed(reason) => Some(reason.as_str()),
        _ => None,
    };
    for commit in commits {
        let Ok(side) = build_provenance(analysis, path, Some(db), commit) else {
            continue;
        };
        let assessed = provenance::assess(commit, &side);
        if assessed.verdict == Verdict::Fresh {
            continue;
        }
        for reason in assessed
            .reasons
            .iter()
            .filter(|reason| Some(reason.as_str()) != note)
        {
            eprintln!(
                "diagnostics: warning: provenance {} for commit {commit}: {reason}",
                diff_render::verdict_word(assessed.verdict)
            );
        }
    }
}

/// The image's own provenance, as one diagnostics line of `analyze` text output.
fn provenance_line(analysis: &pipeline::Analysis) -> String {
    match &analysis.provenance {
        EmbeddedProvenance::Absent => format!("none ({} section absent)", provenance::SECTION_NAME),
        EmbeddedProvenance::Malformed(reason) => reason.clone(),
        EmbeddedProvenance::Present(record) => {
            let mut line = format!("embedded commit {}", record.commit);
            if let Some(dirty) = record.dirty {
                line.push_str(if dirty { ", dirty" } else { ", clean" });
            }
            if let Some(config) = &record.config {
                line.push_str(&format!(", config {config}"));
            }
            line
        }
    }
}

/// Write one Markdown report without replacing an existing file (R6). The same refusal words and exit code
/// as the visual exports, because one failure has one code (`ERR-EXPORT-6001`).
fn write_markdown(path: &Path, text: &str, json: bool, operation_id: &str) -> Option<u8> {
    write_export(path, text, "Markdown", json, operation_id)
}

/// Write one text export (Markdown, JUnit, summary) without replacing an existing file.
fn write_export(
    path: &Path,
    text: &str,
    label: &str,
    json: bool,
    operation_id: &str,
) -> Option<u8> {
    if let Err(error) = visual::write_new(path, text.as_bytes()) {
        let message = match error {
            visual::VisualError::Exists => "Export destination exists; choose a new file.",
            _ => "Export could not be written; choose a writable directory and retry.",
        };
        report_export_error(message, json, operation_id);
        return Some(EXIT_EXPORT);
    }
    eprintln!("diagnostics: {label} export written");
    None
}

fn map_state(analysis: &pipeline::Analysis) -> String {
    match (&analysis.map_input, &analysis.map_evidence) {
        (Some(_), Some(evidence)) => format!("parsed with the {} adapter", evidence.adapter_id),
        (Some(_), None) => "supplied but not parsed".to_owned(),
        (None, _) => "not provided".to_owned(),
    }
}

/// Map an error onto the frozen exit-code table. Everything the CLI can hit while reading a build is
/// a parse/import failure, which is 3. Usage mistakes — including a `firmwaresight.toml` this build
/// cannot read — are rejected before any verdict exists and exit 2; the export path reports 6 itself;
/// a completed Gate reports 4 or 5 from its own aggregate through `gate_exit_code`.
#[must_use]
pub fn exit_code_for(_err: &ArtifactError) -> u8 {
    EXIT_PARSE_IMPORT
}

/// A full commit id for `--commit`, `--base-commit` and `--target-commit` (ADR-0044 D2).
fn commit_id(value: &str) -> Result<String, String> {
    if provenance::is_full_commit_id(value) {
        Ok(value.to_owned())
    } else {
        Err(
            "expected a full 40- or 64-character lowercase hex commit id; a prefix is not accepted"
                .to_owned(),
        )
    }
}

/// A configuration name for `--config` (ADR-0044 D2).
fn config_name(value: &str) -> Result<String, String> {
    if provenance::is_valid_config_name(value) {
        Ok(value.to_owned())
    } else {
        Err("expected 1 to 64 characters of letters, digits, `.`, `_` or `-`".to_owned())
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Parse the command line and translate a clap failure into the frozen exit code.
///
/// Kept explicit so the usage-error path is testable without spawning a process, and so
/// `main` exits with the code this table promises rather than one chosen by the argument parser.
/// The return value is the numeric code rather than an `ExitCode`, whose value is not readable
/// on stable Rust.
fn parse_from<I, T>(args: I) -> Result<Cli, u8>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    match Cli::try_parse_from(args) {
        Ok(cli) => Ok(cli),
        Err(clap_err) => {
            let code = if clap_err.use_stderr() {
                EXIT_USAGE
            } else {
                EXIT_OK
            };
            // Help and version print to stdout; everything else to stderr.
            let _ = clap_err.print();
            Err(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn usage_errors_exit_with_the_frozen_usage_code() {
        // No subcommand at all.
        let err = parse_from(Vec::<OsString>::new()).expect_err("no arguments is a usage error");
        assert_eq!(err, EXIT_USAGE);
    }

    #[test]
    fn unregistered_future_commands_are_still_not_accepted() {
        for command in ["watch", "doctor"] {
            let args: Vec<OsString> = ["fwsight", command].iter().map(OsString::from).collect();
            assert!(
                parse_from(args.clone()).is_err(),
                "`{command}` is not implemented and must not be registered"
            );
        }
    }

    /// The one verb of the `release` family, unwrapped. A `let … else` would be an irrefutable pattern here,
    /// because §33 froze exactly one verb, so the extraction is a match rather than a panic branch nobody can
    /// reach — the closed family is asserted by the process-level test instead.
    fn prepared(cli: Cli) -> ReleasePrepareArgs {
        let Commands::Release(release) = cli.command else {
            panic!("release must route to its own subcommand family");
        };
        match release.command {
            ReleaseCommands::Prepare(prepare) => prepare,
        }
    }

    #[test]
    fn release_is_now_a_registered_command_family() {
        // P4 authorizes the Release Bundle. This replaces the P0 test that asserted `release` must be
        // rejected, so the change is recorded rather than silent. `project doctor` stays unregistered above.
        let args: Vec<OsString> = ["fwsight", "release", "prepare"]
            .iter()
            .map(OsString::from)
            .collect();
        // The two required paths are missing, which is a usage error — but the *route* exists, so clap
        // complains about the arguments rather than about an unknown subcommand.
        let err = parse_from(args).expect_err("prepare needs an artifact and a destination");
        assert_eq!(err, EXIT_USAGE);

        let args: Vec<OsString> = [
            "fwsight",
            "release",
            "prepare",
            "--artifact",
            "firmware.elf",
            "--out",
            "dist/release",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let prepare = prepared(parse_from(args).expect("release prepare parses"));
        assert_eq!(
            prepare.project,
            PathBuf::from("."),
            "--project defaults to here"
        );
        assert_eq!(prepare.artifact, PathBuf::from("firmware.elf"));
        assert_eq!(prepare.out, PathBuf::from("dist/release"));
        assert!(prepare.map.is_none());
        assert!(prepare.baseline.is_none() && prepare.baseline_map.is_none());
        assert!(!prepare.force, "overwriting is never the default (§30)");
        assert!(!prepare.json);
    }

    #[test]
    fn release_prepare_options_parse_into_their_named_slots() {
        let args: Vec<OsString> = [
            "fwsight",
            "release",
            "prepare",
            "--project",
            "release/brake-node",
            "--artifact",
            "out/firmware.elf",
            "--map",
            "out/firmware.map",
            "--baseline",
            "out/previous.elf",
            "--baseline-map",
            "out/previous.map",
            "--out",
            "dist/release",
            "--force",
            "--json",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let prepare = prepared(parse_from(args).expect("the full release option set parses"));
        assert_eq!(prepare.project, PathBuf::from("release/brake-node"));
        assert_eq!(prepare.artifact, PathBuf::from("out/firmware.elf"));
        assert_eq!(prepare.map, Some(PathBuf::from("out/firmware.map")));
        assert_eq!(prepare.baseline, Some(PathBuf::from("out/previous.elf")));
        assert_eq!(
            prepare.baseline_map,
            Some(PathBuf::from("out/previous.map"))
        );
        assert_eq!(prepare.out, PathBuf::from("dist/release"));
        assert!(prepare.force);
        assert!(prepare.json);
    }

    #[test]
    fn a_release_without_an_artifact_or_a_destination_is_a_usage_error() {
        // Neither of these has any answer to bundle. Writing a folder of documents about an unspecified
        // build would read as a release of something the release owner never chose (§33).
        let without_artifact: Vec<OsString> = ["fwsight", "release", "prepare", "--out", "dist"]
            .iter()
            .map(OsString::from)
            .collect();
        assert_eq!(
            parse_from(without_artifact).expect_err("no artifact"),
            EXIT_USAGE
        );

        let without_out: Vec<OsString> = [
            "fwsight",
            "release",
            "prepare",
            "--artifact",
            "firmware.elf",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        assert_eq!(
            parse_from(without_out).expect_err("no destination"),
            EXIT_USAGE
        );
    }

    #[test]
    fn a_refusal_maps_to_the_code_its_own_words_describe() {
        use firmwaresight_core::domain::gate::EffectiveSeverity::{Block, Review};
        // §34's split: the Gate's verdict is 4 or 5, a version that cannot be resolved is a config error at
        // 2, and anything about the bundle itself is 6.
        for (error, expected) in [
            (
                BundleError::Release(ReleaseError::GateNotReady {
                    disposition: Review,
                }),
                EXIT_GATE_REVIEW,
            ),
            (
                BundleError::Release(ReleaseError::GateNotReady { disposition: Block }),
                EXIT_GATE_BLOCK,
            ),
            (
                BundleError::Release(ReleaseError::VersionUnavailable {
                    reason: "no tag".to_owned(),
                }),
                EXIT_USAGE,
            ),
            (
                BundleError::DestinationExists {
                    display: "motor-controller-1.4.2-release-abc".to_owned(),
                },
                EXIT_EXPORT,
            ),
            (
                BundleError::UnsafeDestination {
                    display: "notes".to_owned(),
                    detail: "it is not a bundle".to_owned(),
                },
                EXIT_EXPORT,
            ),
            (
                BundleError::Release(ReleaseError::NoReleaseArtifacts),
                EXIT_EXPORT,
            ),
        ] {
            assert_eq!(release_exit_code(&error), expected, "{error}");
        }
    }

    #[test]
    fn gate_is_now_a_registered_command() {
        // P3 authorizes the Release Gate. This replaces the P0 test that asserted `gate` must be
        // rejected, so the change is recorded rather than silent; `release` stays rejected above.
        let args: Vec<OsString> = ["fwsight", "gate", "--artifact", "firmware.elf"]
            .iter()
            .map(OsString::from)
            .collect();
        let cli = parse_from(args).expect("gate parses");
        let Commands::Gate(gate) = cli.command else {
            panic!("gate must route to GateArgs");
        };
        assert_eq!(
            gate.project,
            PathBuf::from("."),
            "--project defaults to here"
        );
        assert_eq!(gate.artifact, Some(PathBuf::from("firmware.elf")));
        assert!(gate.map.is_none());
        assert!(gate.baseline.is_none() && gate.baseline_map.is_none());
        assert!(!gate.json);
    }

    #[test]
    fn gate_options_parse_into_their_named_slots() {
        let args: Vec<OsString> = [
            "fwsight",
            "gate",
            "--project",
            "release/brake-node",
            "--artifact",
            "out/firmware.elf",
            "--map",
            "out/firmware.map",
            "--baseline",
            "out/previous.elf",
            "--baseline-map",
            "out/previous.map",
            "--json",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let cli = parse_from(args).expect("the full gate option set parses");
        let Commands::Gate(gate) = cli.command else {
            panic!("gate must route to GateArgs");
        };
        assert_eq!(gate.project, PathBuf::from("release/brake-node"));
        assert_eq!(gate.artifact, Some(PathBuf::from("out/firmware.elf")));
        assert_eq!(gate.map, Some(PathBuf::from("out/firmware.map")));
        assert_eq!(gate.baseline, Some(PathBuf::from("out/previous.elf")));
        assert_eq!(gate.baseline_map, Some(PathBuf::from("out/previous.map")));
        assert!(gate.json);
    }

    #[test]
    fn a_gate_without_an_artifact_is_a_usage_error() {
        // A Gate with no artifact has nothing to score. Answering with an all-N/A verdict would read
        // as a release that passed ten rules.
        let args: Vec<OsString> = ["fwsight", "gate", "--project", "."]
            .iter()
            .map(OsString::from)
            .collect();
        assert_eq!(
            parse_from(args).expect_err("no artifact is no gate"),
            EXIT_USAGE
        );
    }

    #[test]
    fn every_aggregate_maps_to_its_own_exit_code_and_none_of_them_is_one() {
        use firmwaresight_core::domain::gate::EffectiveSeverity;
        assert_eq!(gate_exit_code(EffectiveSeverity::Pass), EXIT_OK);
        assert_eq!(gate_exit_code(EffectiveSeverity::Review), EXIT_GATE_REVIEW);
        assert_eq!(gate_exit_code(EffectiveSeverity::Block), EXIT_GATE_BLOCK);
    }

    #[test]
    fn diff_is_now_a_registered_command() {
        // P2 authorizes Compare. This replaces the P0 test that asserted `diff` must be rejected,
        // so the change is recorded rather than silent.
        let args: Vec<OsString> = ["fwsight", "diff", "a.elf", "b.elf"]
            .iter()
            .map(OsString::from)
            .collect();
        let cli = parse_from(args).expect("diff parses");
        let Commands::Diff(diff) = cli.command else {
            panic!("diff must route to DiffArgs");
        };
        assert_eq!(diff.old, Some(PathBuf::from("a.elf")));
        assert_eq!(diff.new, Some(PathBuf::from("b.elf")));
        assert!(diff.old_map.is_none() && diff.new_map.is_none());
        assert!(!diff.json);
        assert!(diff.html.is_none());
    }

    #[test]
    fn diff_options_parse_into_their_named_slots() {
        let args: Vec<OsString> = [
            "fwsight",
            "diff",
            "a.elf",
            "b.elf",
            "--old-map",
            "a.map",
            "--new-map",
            "b.map",
            "--json",
            "--html",
            "out.html",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let cli = parse_from(args).expect("the full option set parses");
        let Commands::Diff(diff) = cli.command else {
            panic!("diff must route to DiffArgs");
        };
        assert_eq!(diff.old_map, Some(PathBuf::from("a.map")));
        assert_eq!(diff.new_map, Some(PathBuf::from("b.map")));
        assert!(diff.json);
        assert_eq!(diff.html, Some(PathBuf::from("out.html")));
    }

    #[test]
    fn visual_export_options_parse_for_analyze_and_diff() {
        let analyze_args: Vec<OsString> = [
            "fwsight",
            "analyze",
            "firmware.elf",
            "--svg",
            "out/analyze.svg",
            "--png",
            "out/analyze.png",
            "--report-html",
            "out/analyze.html",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let Commands::Analyze(analyze) = parse_from(analyze_args)
            .expect("analyze visual export options parse")
            .command
        else {
            panic!("analyze must route to AnalyzeArgs");
        };
        assert_eq!(analyze.svg, Some(PathBuf::from("out/analyze.svg")));
        assert_eq!(analyze.png, Some(PathBuf::from("out/analyze.png")));
        assert_eq!(analyze.report_html, Some(PathBuf::from("out/analyze.html")));

        let diff_args: Vec<OsString> = [
            "fwsight",
            "diff",
            "old.elf",
            "new.elf",
            "--svg",
            "out/diff.svg",
            "--png",
            "out/diff.png",
            "--report-html",
            "out/diff.html",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let Commands::Diff(diff) = parse_from(diff_args)
            .expect("diff visual export options parse")
            .command
        else {
            panic!("diff must route to DiffArgs");
        };
        assert_eq!(diff.svg, Some(PathBuf::from("out/diff.svg")));
        assert_eq!(diff.png, Some(PathBuf::from("out/diff.png")));
        assert_eq!(diff.report_html, Some(PathBuf::from("out/diff.html")));
    }

    #[test]
    fn a_diff_without_both_paths_is_a_usage_error() {
        let args: Vec<OsString> = ["fwsight", "diff", "a.elf"]
            .iter()
            .map(OsString::from)
            .collect();
        assert_eq!(
            parse_from(args).expect_err("one path is not a comparison"),
            EXIT_USAGE
        );
    }

    #[test]
    fn analyze_diff_and_gate_are_the_three_registered_routes() {
        let args: Vec<OsString> = ["fwsight", "analyze", "x.elf"]
            .iter()
            .map(OsString::from)
            .collect();
        let cli = parse_from(args.clone()).expect("analyze parses");
        assert!(matches!(cli.command, Commands::Analyze(_)));

        let args: Vec<OsString> = ["fwsight", "diff", "a.elf", "b.elf"]
            .iter()
            .map(OsString::from)
            .collect();
        let cli = parse_from(args).expect("diff parses");
        assert!(matches!(cli.command, Commands::Diff(_)));

        let args: Vec<OsString> = ["fwsight", "gate", "--artifact", "x.elf"]
            .iter()
            .map(OsString::from)
            .collect();
        let cli = parse_from(args).expect("gate parses");
        assert!(matches!(cli.command, Commands::Gate(_)));
    }

    #[test]
    fn every_user_facing_error_maps_to_exit_three() {
        let cases = [
            ArtifactError::InputNotFound {
                path: "x".to_owned(),
            },
            ArtifactError::ArtifactTooLarge {
                path: "x".to_owned(),
                byte_size: 10,
                limit_bytes: 1,
            },
            ArtifactError::UnsupportedFormat {
                detected: "pe".to_owned(),
            },
            ArtifactError::InvalidElf {
                detail: "truncated".to_owned(),
            },
            ArtifactError::MapUnsupported {
                detected: "iar".to_owned(),
            },
            ArtifactError::MapParseFailed {
                line: 3,
                detail: "bad".to_owned(),
            },
            ArtifactError::InternalBug {
                detail: "invariant".to_owned(),
            },
        ];

        for case in cases {
            assert_eq!(
                exit_code_for(&case),
                EXIT_PARSE_IMPORT,
                "{case:?} must exit 3"
            );
            assert!(
                !case.user_message().is_empty(),
                "{case:?} must carry a human message"
            );
        }
    }

    #[test]
    fn exit_code_one_is_never_produced() {
        // `1` is not part of the frozen table, so nothing may return it.
        let all = [
            EXIT_OK,
            EXIT_USAGE,
            EXIT_PARSE_IMPORT,
            EXIT_GATE_REVIEW,
            EXIT_GATE_BLOCK,
            EXIT_EXPORT,
        ];
        assert!(!all.contains(&1));
        assert_eq!(
            all,
            [0, 2, 3, 4, 5, 6],
            "the P3 exit-code surface is 0, 2, 3, 4, 5 and 6; 4 and 5 arrived with the Gate, and 1 \
             stays undefined"
        );
    }
}
