use super::*;

const ENTRY: &str = "[[accepted]]\nrule = \"diff.growth\"\n\
                     flash = { base = 122760, target = 124008, threshold = 1024 }\n\
                     by = \"Project owner\"\ndate = \"2026-12-15\"\nreason = \"UART P1/P2\"\n";

fn file(body: &str) -> String {
    format!("schema_version = 1\n{body}")
}

fn refusal(text: &str) -> String {
    let error = parse_accepted(text).expect_err(text);
    assert_eq!(error.code(), "ERR-CONFIG-7010", "{error}");
    error.to_string()
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "fwsight-accepted-{label}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).expect("a temporary directory");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_entry_reads_as_written() {
    let entries = parse_accepted(&file(ENTRY)).expect("the ADR's example");
    assert_eq!(
        entries,
        [AcceptedEntry {
            image: None,
            growth: GrowthReview {
                nonvolatile: Some(GrowthNumbers {
                    base: 122_760,
                    target: 124_008,
                    threshold: 1_024
                }),
                runtime_ram: None,
            },
            by: "Project owner".to_owned(),
            date: "2026-12-15".to_owned(),
            reason: "UART P1/P2".to_owned(),
        }]
    );
}

#[test]
fn a_file_with_no_entry_is_valid_and_an_absent_file_is_not_an_error() {
    assert!(
        parse_accepted("schema_version = 1\n")
            .expect("empty")
            .is_empty()
    );
    assert!(
        parse_accepted("schema_version = 1\naccepted = []\n")
            .expect("empty")
            .is_empty()
    );
    let dir = TempDir::new("absent");
    assert!(load_accepted(&dir.0).expect("no file").is_none());
    std::fs::write(dir.0.join(ACCEPTED_FILE_NAME), file(ENTRY)).expect("write");
    assert_eq!(
        load_accepted(&dir.0).expect("read").expect("there").len(),
        1
    );
}

#[test]
fn everything_d6_names_is_refused_and_says_what_is_wrong() {
    let edit = |from: &str, to: &str| {
        assert!(ENTRY.contains(from), "{from}");
        file(&ENTRY.replace(from, to))
    };
    for (text, says) in [
        ("schema_version = ".to_owned(), "not valid TOML"),
        (ENTRY.to_owned(), "`schema_version` is required"),
        (
            format!("schema_version = 2\nnew = 1\n{ENTRY}"),
            "unsupported `schema_version` 2",
        ),
        (
            format!("schema_version = \"1\"\n{ENTRY}"),
            "must be an integer",
        ),
        (
            format!("schema_version = 1\nexpires = 1\n{ENTRY}"),
            "unknown key `expires`",
        ),
        (
            "schema_version = 1\naccepted = 1\n".to_owned(),
            "`[[accepted]]`",
        ),
        (
            "schema_version = 1\naccepted = [1]\n".to_owned(),
            "accepted[0]",
        ),
        (
            edit("by = ", "commit = \"abc\"\nby = "),
            "unknown field `commit`",
        ),
        (
            edit("threshold = 1024", "threshold = 1024, upto = true"),
            "unknown field `upto`",
        ),
        (
            edit("diff.growth", "evidence.unknown_review"),
            "only `diff.growth`",
        ),
        (edit("rule = \"diff.growth\"\n", ""), "missing field `rule`"),
        (edit(", threshold = 1024", ""), "missing field `threshold`"),
        (edit("base = 122760", "base = -1"), "accepted[0]"),
        (edit("base = 122760", "base = \"122760\""), "accepted[0]"),
        (edit("base = 122760", "base = 122760.0"), "accepted[0]"),
        (
            edit("target = 124008", "target = 123784"),
            "does not grow past its threshold",
        ),
        (
            edit("target = 124008", "target = 1"),
            "does not grow past its threshold",
        ),
        (
            edit(
                "flash = { base = 122760, target = 124008, threshold = 1024 }\n",
                "",
            ),
            "name the side that grew",
        ),
        (edit("Project owner", ""), "`by` is empty"),
        (edit("UART P1/P2", " \\t "), "`reason` is empty"),
        (edit("2026-12-15", ""), "YYYY-MM-DD"),
        (edit("2026-12-15", "2026-02-29"), "YYYY-MM-DD"),
        (edit("2026-12-15", "15-12-2026"), "YYYY-MM-DD"),
        (edit("\"2026-12-15\"", "2026-12-15T00:00:00Z"), "YYYY-MM-DD"),
        (
            edit("rule = ", "image = \"\"\nrule = "),
            "`[[images]]` name",
        ),
        (
            edit("rule = ", "image = \"a b\"\nrule = "),
            "`[[images]]` name",
        ),
        (
            file(&format!("{ENTRY}{ENTRY}")),
            "same growth as `accepted[0]`",
        ),
    ] {
        let said = refusal(&text);
        assert!(said.contains(says), "{says:?} not in {said:?}\n{text}");
    }
}

#[test]
fn the_same_numbers_for_two_images_are_two_acceptances() {
    let named = ENTRY.replace("rule = ", "image = \"boot\"\nrule = ");
    assert_eq!(
        parse_accepted(&file(&format!("{ENTRY}{named}")))
            .expect("two")
            .len(),
        2
    );
    assert!(refusal(&file(&format!("{named}{ENTRY}{named}"))).contains("`accepted[2]`"));
}

#[test]
fn the_entry_and_size_limits_hold_at_their_edge() {
    let many = |count: usize| {
        let rows: String = (0..count)
            .map(|index| ENTRY.replace("124008", &(124_008 + index).to_string()))
            .collect();
        file(&rows)
    };
    assert_eq!(
        parse_accepted(&many(MAX_ACCEPTED)).expect("64").len(),
        MAX_ACCEPTED
    );
    assert!(refusal(&many(MAX_ACCEPTED + 1)).contains("65 entries"));

    let dir = TempDir::new("size");
    let path = dir.0.join(ACCEPTED_FILE_NAME);
    let mut text = file(ENTRY);
    text.push('#');
    text.push_str(&"x".repeat(MAX_ACCEPTED_BYTES - text.len()));
    std::fs::write(&path, &text).expect("write");
    assert_eq!(
        load_accepted(&dir.0)
            .expect("at the limit")
            .expect("there")
            .len(),
        1
    );
    text.push('x');
    std::fs::write(&path, &text).expect("write");
    let error = load_accepted(&dir.0).expect_err("over the limit");
    assert!(
        error.to_string().contains("larger than 65536 bytes"),
        "{error}"
    );
}

#[test]
fn a_file_that_is_there_and_cannot_be_read_is_never_taken_as_absent() {
    let dir = TempDir::new("unreadable");
    let path = dir.0.join(ACCEPTED_FILE_NAME);
    std::fs::create_dir(&path).expect("a directory in its place");
    assert!(load_accepted(&dir.0).is_err());
    std::fs::remove_dir(&path).expect("removed");
    std::fs::write(&path, [0xFF, 0xFE, 0x00]).expect("write");
    let error = load_accepted(&dir.0).expect_err("not UTF-8");
    assert!(error.to_string().contains("UTF-8"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_link_to_a_missing_file_is_an_error_and_not_an_absent_file() {
    let dir = TempDir::new("dangling");
    std::os::unix::fs::symlink(dir.0.join("gone"), dir.0.join(ACCEPTED_FILE_NAME)).expect("a link");
    let error = load_accepted(&dir.0).expect_err("dangling");
    assert_eq!(error.code(), "ERR-CONFIG-7009", "{error}");
}

#[test]
fn a_name_or_reason_nobody_could_read_is_empty() {
    for blank in [
        "\\u200b",
        "\\u0001",
        "\\u202e",
        "\\u00a0\\u3000",
        "\\u3164\\uffa0",
        "-",
    ] {
        for (field, key) in [("Project owner", "by"), ("UART P1/P2", "reason")] {
            let said = refusal(&file(&ENTRY.replace(field, blank)));
            assert!(
                said.contains(&format!("`{key}` is empty")),
                "{blank}: {said}"
            );
        }
    }
    for shown in ["项目负责人", "Ж", "7"] {
        parse_accepted(&file(&ENTRY.replace("Project owner", shown))).expect(shown);
    }
}

#[test]
fn a_refusal_quotes_the_file_without_its_control_characters() {
    let hostile = "\\n::error::x\\u001b[31m\\u202e";
    for text in [
        file(&ENTRY.replace("diff.growth", hostile)),
        file(&ENTRY.replace("by = ", &format!("\"{hostile}\" = 1\nby = "))),
        format!("schema_version = 1\n\"{hostile}\" = 1\n"),
        "schema_version = \u{1b}[31m\u{202e}\u{0}\r::error::x\n".to_owned(),
    ] {
        let said = refusal(&text);
        assert!(
            !said.contains(['\u{1b}', '\u{202e}', '\0', '\r']),
            "{said:?}"
        );
        assert!(
            !said.lines().any(|line| line.trim_start().starts_with("::")),
            "{said:?}"
        );
    }
}

#[test]
fn a_date_may_be_written_as_toml_s_own_date() {
    let text = file(&ENTRY.replace("\"2026-12-15\"", "2026-12-15"));
    assert_eq!(parse_accepted(&text).expect("a date")[0].date, "2026-12-15");
}

#[test]
fn a_date_is_a_day_that_exists() {
    for good in ["2024-02-29", "2000-02-29", "2026-12-31", "2026-04-30"] {
        assert!(is_date(good), "{good}");
    }
    for bad in [
        "1900-02-29",
        "2026-04-31",
        "2026-13-01",
        "2026-00-10",
        "2026-01-00",
        "2026-1-01",
        "2026/01/01",
        "2026-01-01 ",
        "２０２６-01-01",
        "2026-01-0a",
    ] {
        assert!(!is_date(bad), "{bad}");
    }
}

#[test]
fn the_entry_to_complete_accepts_nothing_until_it_is_completed() {
    let growth = GrowthReview {
        nonvolatile: Some(GrowthNumbers {
            base: 1,
            target: 100,
            threshold: 9,
        }),
        runtime_ram: Some(GrowthNumbers {
            base: 2,
            target: 300,
            threshold: 0,
        }),
    };
    for image in [None, Some("res-default")] {
        let text = entry_to_complete(image, &growth);
        assert!(refusal(&file(&text)).contains("`by` is empty"));
        let completed = text
            .replace("by = \"\"", "by = \"me\"")
            .replace("date = \"\"", "date = \"2026-12-23\"")
            .replace("reason = \"\"", "reason = \"why\"");
        let entries = parse_accepted(&file(&completed)).expect("completed");
        assert_eq!(entries[0].growth, growth);
        assert_eq!(entries[0].image.as_deref(), image);
    }
}
