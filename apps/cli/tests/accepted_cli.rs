//! `firmwaresight-accepted.toml` through the real binary (ADR-0047 "Done when"): which reviews it closes,
//! which it never does, what every output says about it, and what stays as it was.
//!
//! Every project is a throwaway directory outside a Git repository, except where Git is the subject.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

use firmwaresight_report::schemas;
use serde_json::Value;

const TARGET: &str = "fixtures/elf/p2-diff/target/firmware";
const BASE: &str = "fixtures/elf/p2-diff/base/firmware";
const FILE: &str = "firmwaresight-accepted.toml";
/// Both thresholds are far below what the fixture pair grows by on the side a case names.
const FLASH_POLICY: &str = "[diff]\nflash_growth_review_bytes = 100\n";

static NEXT: AtomicU32 = AtomicU32::new(0);

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("apps/cli lives at <root>/apps/cli")
        .to_path_buf()
}

struct Project(PathBuf);

impl Project {
    fn new(policy: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "fwsight-accepted-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a project directory");
        let project = Self(dir);
        project.write(
            "firmwaresight.toml",
            &format!(
                "schema_version = 1\n[project]\nname = \"n\"\n[artifacts]\nrequired = [\"elf\"]\n\
                 [release]\nrequire_clean_git = false\nrequire_release_notes = false\n{policy}"
            ),
        );
        project
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).expect("a file in the project");
    }

    /// Accept with these `[[accepted]]` bodies: everything but `rule`, `by`, `date` and `reason`.
    fn accept(&self, bodies: &[&str]) {
        let mut text = "schema_version = 1\n".to_owned();
        for body in bodies {
            text.push_str(&format!(
                "[[accepted]]\nrule = \"diff.growth\"\n{body}\nby = \"A <b>|owner|</b>\"\n\
                 date = \"2026-12-15\"\nreason = \"UART \\u001b[31m driver\\u202e\"\n"
            ));
        }
        self.write(FILE, &text);
    }

    fn gate(&self, extra: &[&str]) -> Output {
        let dir = self.path("");
        let (artifact, map) = (format!("{TARGET}.elf"), format!("{TARGET}.map"));
        let mut args = vec![
            "gate",
            "--project",
            &dir,
            "--artifact",
            &artifact,
            "--map",
            &map,
        ];
        args.extend_from_slice(extra);
        run(&args)
    }

    fn gate_against_base(&self, extra: &[&str]) -> Output {
        let (base, map) = (format!("{BASE}.elf"), format!("{BASE}.map"));
        let mut args = vec!["--baseline", base.as_str(), "--baseline-map", map.as_str()];
        args.extend_from_slice(extra);
        self.gate(&args)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(args: &[&str]) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_fwsight"))
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("the fwsight binary is built for its own tests");
    assert!(!errors(&output).contains("panicked"), "{}", errors(&output));
    output
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn errors(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("stdout is one JSON document")
}

fn code(output: &Output, expected: i32) {
    assert_eq!(output.status.code(), Some(expected), "{}", errors(output));
}

fn finding(document: &Value) -> Value {
    document["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|finding| finding["rule_id"] == "diff.growth")
        .expect("one growth finding")
        .clone()
}

/// The fixture pair's two memory sides, `(base, target)`, as `fwsight diff` reports them.
fn sides() -> [(u64, u64); 2] {
    let of = |path: &str, extension: &str| format!("{path}.{extension}");
    let output = run(&[
        "diff",
        &of(BASE, "elf"),
        &of(TARGET, "elf"),
        "--old-map",
        &of(BASE, "map"),
        "--new-map",
        &of(TARGET, "map"),
        "--json",
    ]);
    let doc = json(&output);
    ["nonvolatile", "runtimeRam"].map(|side| {
        let change = &doc["memory"][side];
        (
            change["base"]
                .as_u64()
                .unwrap_or_else(|| panic!("{side} in {}", doc["memory"])),
            change["target"].as_u64().expect("target"),
        )
    })
}

fn side(key: &str, (base, target): (u64, u64), threshold: u64) -> String {
    format!("{key} = {{ base = {base}, target = {target}, threshold = {threshold} }}")
}

#[test]
fn an_accepted_growth_exits_zero_and_moves_neither_the_run_nor_the_finding() {
    let project = Project::new(FLASH_POLICY);
    let open = project.gate_against_base(&["--json"]);
    code(&open, 4);
    let open = json(&open);
    assert!(open["extensions"].get("acceptance").is_none());

    project.accept(&[&side("flash", sides()[0], 100)]);
    let accepted = project.gate_against_base(&["--json"]);
    code(&accepted, 0);
    let accepted = json(&accepted);
    assert_eq!(accepted["run_id"], open["run_id"]);
    assert_eq!(accepted["findings"], open["findings"]);
    assert_eq!(finding(&accepted)["state"], "REVIEW");
    let extensions = &accepted["extensions"];
    assert_eq!(extensions["overall_effective_severity"], "REVIEW");
    assert_eq!(
        extensions["policy_sha256"],
        open["extensions"]["policy_sha256"]
    );
    let acceptance = &extensions["acceptance"];
    assert_eq!(acceptance["disposition"], "PASS");
    assert_eq!(acceptance["basis"], "declared");
    let one = &acceptance["accepted"][0];
    assert_eq!(one["finding_id"], finding(&accepted)["id"]);
    assert_eq!(one["rule_id"], "diff.growth");
    assert_eq!(one["by"], "A <b>|owner|</b>");
    assert_eq!(one["date"], "2026-12-15");
    assert_eq!(one["reason"], "UART \u{1b}[31m driver\u{202e}");
    let failures = schemas::validate("gate-results.json", &accepted).expect("a contract");
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn another_base_target_or_threshold_is_a_new_review() {
    let (base, target) = sides()[0];
    for (label, body) in [
        (
            "one byte more was accepted",
            side("flash", (base, target + 1), 100),
        ),
        (
            "one byte less was accepted",
            side("flash", (base, target - 1), 100),
        ),
        ("another base", side("flash", (base - 1, target), 100)),
        ("another threshold", side("flash", (base, target), 99)),
        ("the other side", side("ram", (base, target), 100)),
        (
            "a side that is not over",
            format!(
                "{}\n{}",
                side("flash", (base, target), 100),
                side("ram", (0, 9999), 1)
            ),
        ),
    ] {
        let project = Project::new(FLASH_POLICY);
        project.accept(&[&body]);
        let output = project.gate_against_base(&["--json"]);
        assert_eq!(output.status.code(), Some(4), "{label}");
        assert!(
            json(&output)["extensions"].get("acceptance").is_none(),
            "{label}"
        );
        let said = errors(&output);
        assert!(
            said.contains("0 accepted, 1 matching nothing in this run"),
            "{label}: {said}"
        );
    }
}

#[test]
fn both_sides_over_need_an_entry_that_names_both() {
    let [flash, ram] = sides();
    assert!(ram.1 > ram.0, "the fixture pair grows in RAM too: {ram:?}");
    let project =
        Project::new("[diff]\nflash_growth_review_bytes = 0\nram_growth_review_bytes = 0\n");
    let (flash, ram) = (side("flash", flash, 0), side("ram", ram, 0));
    project.accept(&[&flash]);
    code(&project.gate_against_base(&[]), 4);
    // Two entries for one side each are not one acceptance of both.
    project.accept(&[&flash, &ram]);
    code(&project.gate_against_base(&[]), 4);
    project.accept(&[&format!("{flash}\n{ram}")]);
    code(&project.gate_against_base(&[]), 0);
}

#[test]
fn a_block_and_missing_evidence_are_never_accepted() {
    let flash = side("flash", sides()[0], 100);
    let blocked = Project::new(&format!("[memory]\nflash_budget = 16\n{FLASH_POLICY}"));
    blocked.accept(&[&flash]);
    let output = blocked.gate_against_base(&["--json"]);
    code(&output, 5);
    assert_eq!(
        json(&output)["extensions"]["acceptance"]["disposition"],
        "BLOCK"
    );
    let shown = text(&blocked.gate_against_base(&[]));
    assert!(
        shown.contains("[BLOCK]   BLOCK after 1 accepted review. Blocked:"),
        "{shown}"
    );

    let no_baseline = Project::new(FLASH_POLICY);
    let before = no_baseline.gate(&["--json"]);
    no_baseline.accept(&[&flash]);
    let after = no_baseline.gate(&["--json"]);
    code(&before, 4);
    code(&after, 4);
    assert_eq!(text(&before), text(&after));
    assert_eq!(finding(&json(&after))["state"], "UNKNOWN");
}

#[test]
fn another_open_review_keeps_exit_four_and_is_the_only_one_counted() {
    let project = Project::new(&format!(
        "{FLASH_POLICY}[version]\nsource = \"git_tag\"\npattern = \"^v(?P<version>.+)$\"\n"
    ));
    project.accept(&[&side("flash", sides()[0], 100)]);
    let output = project.gate_against_base(&["--json"]);
    code(&output, 4);
    assert_eq!(
        json(&output)["extensions"]["acceptance"]["disposition"],
        "REVIEW"
    );
    let shown = text(&project.gate_against_base(&[]));
    assert!(
        shown.contains("REVIEW after 1 accepted review. Needs a decision: 1 finding(s)"),
        "{shown}"
    );
}

#[test]
fn every_output_names_the_acceptance_and_none_reads_as_a_plain_pass() {
    let project = Project::new(FLASH_POLICY);
    let paths = ["gate.md", "summary.md", "gate.xml"].map(|name| project.path(name));
    project.accept(&[&side("flash", sides()[0], 100)]);
    let output = project.gate_against_base(&[
        "--markdown",
        &paths[0],
        "--summary-md",
        &paths[1],
        "--junit",
        &paths[2],
    ]);
    code(&output, 0);
    let [markdown, summary, junit] =
        paths.map(|path| std::fs::read_to_string(path).expect("the export"));

    let shown = text(&output);
    assert!(
        shown.contains("[PASS]    PASS after 1 accepted review. Clear:"),
        "{shown}"
    );
    assert!(shown.contains("REVIEW (1)"), "{shown}");
    assert!(shown.contains("accepted by A <b>|owner|</b> on 2026-12-15 (declared): UART"));
    assert!(
        shown.contains("\\u{1b}[31m driver") && !shown.contains('\u{1b}'),
        "{shown}"
    );
    assert!(
        !shown.contains("\nNext\n"),
        "nothing is left to accept: {shown}"
    );

    assert!(
        markdown.contains("> **PASS after 1 accepted review** — Clear:"),
        "{markdown}"
    );
    assert!(markdown.contains("### **REVIEW** (1)"), "{markdown}");
    assert!(
        summary.contains("release Gate: **PASS after 1 accepted review**"),
        "{summary}"
    );
    assert!(
        summary.contains("| `diff.growth` | **REVIEW** | **REVIEW** |"),
        "{summary}"
    );
    for block in [&markdown, &summary] {
        assert!(
            block.contains(
                "accepted by A \\<b\\>\\|owner\\|\\</b\\> on 2026-12-15 (declared): UART"
            ),
            "{block}"
        );
        assert!(!block.contains("**PASS** —"), "{block}");
    }

    assert!(
        junit.contains("name=\"firmwaresight.disposition\" value=\"PASS after 1 accepted review\""),
        "{junit}"
    );
    assert!(
        junit.contains("name=\"firmwaresight.verdict\" value=\"REVIEW\""),
        "{junit}"
    );
    assert!(
        junit.contains("<skipped message=\"accepted by A &lt;b&gt;|owner|&lt;/b&gt; on 2026-12-15"),
        "{junit}"
    );
    assert!(!junit.contains("needs review"), "{junit}");
    for written in [&shown, &markdown, &summary, &junit] {
        assert!(!written.contains(['\u{1b}', '\u{202e}']), "{written}");
        assert!(written.contains("driver"), "{written}");
    }

    let said = errors(&output);
    assert!(
        said.contains("1 accepted, 0 matching nothing in this run"),
        "{said}"
    );
    assert!(
        said.contains("Git state is unknown, so the acceptance may not be in Git"),
        "{said}"
    );
    assert!(!said.contains("[[accepted]]"), "{said}");
}

#[test]
fn an_open_growth_review_prints_the_entry_and_completing_it_accepts_exactly_that() {
    let project = Project::new(FLASH_POLICY);
    let printed = |output: &Output| {
        let said = errors(output);
        let start = said
            .find("\nschema_version = 1\n")
            .expect("a whole file to paste");
        let end = said
            .find("\nreason = \"\"\n")
            .expect("the entry's last line");
        said[start..end].to_owned() + "\nreason = \"\"\n"
    };
    let open = project.gate_against_base(&["--json"]);
    code(&open, 4);
    json(&open);
    let entry = printed(&open);

    project.write(FILE, &entry);
    let unfilled = project.gate_against_base(&[]);
    code(&unfilled, 2);
    assert!(
        errors(&unfilled).contains("`by` is empty"),
        "{}",
        errors(&unfilled)
    );

    project.write(
        FILE,
        &entry
            .replace("by = \"\"", "by = \"me\"")
            .replace("date = \"\"", "date = \"2026-12-23\"")
            .replace("reason = \"\"", "reason = \"why\""),
    );
    code(&project.gate_against_base(&[]), 0);

    // A file that is there already gets the entry without a second `schema_version`.
    project.write(FILE, "schema_version = 1\n");
    let said = errors(&project.gate_against_base(&[]));
    assert!(
        said.contains("[[accepted]]") && !said.contains("schema_version"),
        "{said}"
    );
}

#[test]
fn a_file_that_cannot_be_read_in_full_exits_two_before_the_image_is_read() {
    let good = side("flash", sides()[0], 100);
    let project = Project::new(IMAGES);
    let dir = project.path("");
    for bad in [
        "schema_version = 2\n".to_owned(),
        "schema_version = 1\nupto = true\n".to_owned(),
        format!("schema_version = 1\n[[accepted]]\nrule = \"diff.growth\"\n{good}\nby = \"a\"\n"),
        "not toml".to_owned(),
        "x".repeat(70_000),
    ] {
        project.write(FILE, &bad);
        // The artifact does not exist: exit 2, not 3, shows which was read first.
        for args in [
            vec!["gate", "--project", &dir, "--artifact", "no-such.elf"],
            vec![
                "gate",
                "--project",
                &dir,
                "--artifact",
                "no-such.elf",
                "--json",
            ],
            vec!["gate", "--project", &dir, "--images", "--root", "no-such"],
            vec![
                "gate",
                "--project",
                &dir,
                "--images",
                "--root",
                "no-such",
                "--json",
            ],
        ] {
            let output = run(&args);
            code(&output, 2);
            assert!(
                errors(&output).contains("ERR-CONFIG-7010"),
                "{}",
                errors(&output)
            );
            if args.contains(&"--json") {
                let envelope = json(&output).to_string();
                assert!(
                    envelope.contains("Correct `firmwaresight-accepted.toml`"),
                    "{envelope}"
                );
            }
        }
    }
}

const IMAGES: &str = "[diff]\nflash_growth_review_bytes = 100\n\
                      [[images]]\nname = \"locked\"\nelf = \"locked/fw.elf\"\n\
                      [[images]]\nname = \"power\"\nelf = \"power/fw.elf\"\n";

/// Two images of the same bytes, so of the same growth numbers.
fn two_images() -> Project {
    let project = Project::new(IMAGES);
    for (tree, from) in [("new", TARGET), ("old", BASE)] {
        for image in ["locked", "power"] {
            let dir = project.0.join(tree).join(image);
            std::fs::create_dir_all(&dir).expect("an image directory");
            std::fs::copy(repo_root().join(format!("{from}.elf")), dir.join("fw.elf"))
                .expect("a fixture");
        }
    }
    project
}

fn gate_images(project: &Project, extra: &[&str]) -> Output {
    let paths = ["", "new", "old"].map(|name| project.path(name));
    let mut args = vec![
        "gate",
        "--images",
        "--project",
        &paths[0],
        "--root",
        &paths[1],
        "--baseline-root",
        &paths[2],
    ];
    args.extend_from_slice(extra);
    run(&args)
}

#[test]
fn an_entry_accepts_only_the_image_it_names() {
    let project = two_images();
    let open = gate_images(&project, &["--json"]);
    code(&open, 4);
    let said = errors(&open);
    assert!(
        said.contains("image = \"locked\"") && said.contains("image = \"power\""),
        "{said}"
    );
    assert_eq!(said.matches("schema_version = 1").count(), 1, "{said}");

    // An ELF without its MAP may measure differently from the pair with one, so take the printed numbers.
    let flash = said
        .lines()
        .find(|line| line.starts_with("flash = "))
        .expect("the flash numbers")
        .to_owned();
    let named = |image: &str| format!("image = \"{image}\"\n{flash}");
    let dispositions = |output: &Output| -> Vec<String> {
        json(output)["images"]
            .as_array()
            .expect("images")
            .iter()
            .map(|row| {
                let extensions = &row["document"]["extensions"];
                extensions["acceptance"]["disposition"]
                    .as_str()
                    .or(extensions["overall_effective_severity"].as_str())
                    .expect("a word")
                    .to_owned()
            })
            .collect()
    };

    for (bodies, exit, words) in [
        (vec![flash.clone()], 4, ["REVIEW", "REVIEW"]),
        (vec![named("locked")], 4, ["PASS", "REVIEW"]),
        (vec![named("locked"), named("power")], 0, ["PASS", "PASS"]),
    ] {
        project.accept(&bodies.iter().map(String::as_str).collect::<Vec<_>>());
        let output = gate_images(&project, &["--json"]);
        code(&output, exit);
        assert_eq!(dispositions(&output), words, "{bodies:?}");
        let failures = schemas::validate_images(&json(&output));
        assert!(failures.is_empty(), "{failures:?}");
    }

    let paths = ["summary.md", "gate.xml"].map(|name| project.path(name));
    let output = gate_images(&project, &["--summary-md", &paths[0], "--junit", &paths[1]]);
    code(&output, 0);
    let shown = text(&output);
    assert_eq!(
        shown
            .matches("[PASS]    PASS after 1 accepted review.")
            .count(),
        2,
        "{shown}"
    );
    let row = shown
        .lines()
        .find(|line| line.starts_with("  locked "))
        .expect("a row");
    assert!(row.contains("PASS after 1 accepted review Flash "), "{row}");
    let summary = std::fs::read_to_string(&paths[0]).expect("summary");
    assert_eq!(
        summary
            .matches("| **PASS after 1 accepted review** |")
            .count(),
        2,
        "{summary}"
    );
    assert_eq!(summary.matches("· accepted by ").count(), 2, "{summary}");
    let junit = std::fs::read_to_string(&paths[1]).expect("junit");
    assert_eq!(
        junit.matches("<skipped message=\"accepted by ").count(),
        2,
        "{junit}"
    );

    // A single artifact has no image name, so a named entry accepts nothing there.
    let (new, old) = (
        project.path("new/locked/fw.elf"),
        project.path("old/locked/fw.elf"),
    );
    let dir = project.path("");
    let single = |extra: &[&str]| {
        let mut args = vec![
            "gate",
            "--project",
            &dir,
            "--artifact",
            &new,
            "--baseline",
            &old,
        ];
        args.extend_from_slice(extra);
        run(&args)
    };
    code(&single(&[]), 4);
    project.accept(&[&flash]);
    code(&single(&[]), 0);
}

#[test]
fn an_unjudged_image_still_exits_three() {
    let project = two_images();
    let said = errors(&gate_images(&project, &[]));
    let flash = said
        .lines()
        .find(|line| line.starts_with("flash = "))
        .expect("numbers");
    project.accept(&[&format!("image = \"locked\"\n{flash}")]);
    std::fs::remove_file(project.0.join("new/power/fw.elf")).expect("unbuilt");
    code(&gate_images(&project, &[]), 3);
}

#[test]
fn an_empty_file_changes_no_output() {
    let project = Project::new(FLASH_POLICY);
    let names = ["a.md", "b.md", "c.xml"];
    let take = || {
        let paths = names.map(|name| project.path(name));
        let output = project.gate_against_base(&[
            "--markdown",
            &paths[0],
            "--summary-md",
            &paths[1],
            "--junit",
            &paths[2],
        ]);
        code(&output, 4);
        let mut all = vec![text(&output)];
        for path in paths {
            all.push(std::fs::read_to_string(&path).expect("the export"));
            std::fs::remove_file(path).expect("an export this test wrote");
        }
        all
    };
    let without = take();
    project.write(FILE, "schema_version = 1\n");
    assert_eq!(without, take());
}

#[test]
fn a_committed_acceptance_raises_no_doubt_and_an_uncommitted_one_does() {
    let project = Project::new(FLASH_POLICY);
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        let output = command
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .current_dir(&project.0)
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "policy"]);
    project.accept(&[&side("flash", sides()[0], 100)]);
    let tried = project.gate_against_base(&[]);
    code(&tried, 0);
    assert!(errors(&tried).contains("uncommitted changes, so the acceptance may not be in Git"));
    // Committing the entry moves the run id, and the entry still holds: it names no run.
    git(&["add", "."]);
    git(&["commit", "-qm", "accept"]);
    let committed = project.gate_against_base(&[]);
    code(&committed, 0);
    assert!(
        !errors(&committed).contains("may not be in Git"),
        "{}",
        errors(&committed)
    );
}
