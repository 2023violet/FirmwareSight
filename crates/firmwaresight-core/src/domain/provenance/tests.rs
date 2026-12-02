use super::*;

const A: &str = "10858bc0000000000000000000000000000000aa";
const B: &str = "2a2f3b50000000000000000000000000000000bb";

fn record(source: ProvenanceSource, commit: &str) -> ProvenanceRecord {
    ProvenanceRecord {
        source,
        commit: commit.to_owned(),
        dirty: None,
        config: None,
        artifact_predates_head: None,
    }
}

fn build(records: Vec<ProvenanceRecord>) -> BuildProvenance {
    BuildProvenance {
        sha256: "11".repeat(32),
        file_name: "falconfoc-v2-at32f415.elf".to_owned(),
        toolchain_sha256: Some("cc".repeat(32)),
        records,
        embedded_note: None,
        peers: Some(Vec::new()),
        slot: None,
    }
}

fn peer(sha: &str, config: Option<&str>) -> Peer {
    Peer {
        sha256: sha.repeat(32),
        config: config.map(str::to_owned),
        file_name: "falconfoc-v2-at32f415.elf".to_owned(),
        toolchain_sha256: Some("cc".repeat(32)),
    }
}

#[test]
fn commit_ids_must_be_full_lowercase_hex() {
    assert!(is_full_commit_id(A));
    assert!(is_full_commit_id(&"a".repeat(64)));
    assert!(!is_full_commit_id("10858bc"));
    assert!(!is_full_commit_id(&A.to_uppercase()));
    assert!(!is_full_commit_id(&"g".repeat(40)));
    assert!(!is_full_commit_id(&"a".repeat(41)));
}

#[test]
fn config_names_are_short_and_plain() {
    assert!(is_valid_config_name("res-default"));
    assert!(is_valid_config_name("rom_exp.lto"));
    assert!(!is_valid_config_name(""));
    assert!(!is_valid_config_name("a b"));
    assert!(!is_valid_config_name("../x/y"));
    assert!(!is_valid_config_name(&"a".repeat(65)));
}

#[test]
fn a_section_with_every_key_parses() {
    let text = format!("commit={A}\ndirty=1\nconfig=res-default\n\0");
    let parsed = parse_section(text.as_bytes());
    let record = parsed.record().expect("present");
    assert_eq!(record.source, ProvenanceSource::Embedded);
    assert_eq!(record.commit, A);
    assert_eq!(record.dirty, Some(true));
    assert_eq!(record.config.as_deref(), Some("res-default"));
}

#[test]
fn a_section_with_only_a_commit_parses() {
    let parsed = parse_section(format!("commit={A}").as_bytes());
    let record = parsed.record().expect("present");
    assert_eq!((record.dirty, record.config.as_deref()), (None, None));
}

#[test]
fn off_convention_sections_are_malformed_with_a_reason() {
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (b"dirty=0\n".to_vec(), "no `commit=`"),
        (b"commit=10858bc\n".to_vec(), "full 40- or 64-character"),
        (format!("commit={A}\ndirty=yes").into_bytes(), "0 or 1"),
        (
            format!("commit={A}\nbranch=main").into_bytes(),
            "not part of it",
        ),
        (
            format!("commit={A}\ncommit={B}").into_bytes(),
            "appears twice",
        ),
        (
            format!("commit={A}\nconfig=a b").into_bytes(),
            "`config` must be",
        ),
        (format!("commit={A}\njunk").into_bytes(), "has no `=`"),
        (vec![0xff, 0xfe, 0x00], "not UTF-8"),
        (vec![b'x'; 4097], "more than the 4096"),
    ];
    for (bytes, expected) in cases {
        match parse_section(&bytes) {
            EmbeddedProvenance::Malformed(reason) => {
                assert!(reason.contains(expected), "{reason} lacks {expected}");
                assert!(reason.contains(SECTION_NAME));
            }
            other => panic!("expected malformed for {expected}, got {other:?}"),
        }
    }
}

#[test]
fn a_hostile_value_is_clipped_in_the_reason() {
    let text = format!("commit={}", "z".repeat(3000));
    let EmbeddedProvenance::Malformed(reason) = parse_section(text.as_bytes()) else {
        panic!("malformed expected");
    };
    assert!(reason.len() < 300, "{}", reason.len());
}

#[test]
fn embedded_commit_other_than_expected_is_stale() {
    let result = assess(B, &build(vec![record(ProvenanceSource::Embedded, A)]));
    assert_eq!(result.verdict, Verdict::Stale);
    assert_eq!(result.basis, Some(ProvenanceSource::Embedded));
}

#[test]
fn declared_commit_other_than_expected_is_stale() {
    let result = assess(
        B,
        &build(vec![record(ProvenanceSource::DeclaredAtBuild, A)]),
    );
    assert_eq!(result.verdict, Verdict::Stale);
}

#[test]
fn byte_identical_rebuilds_may_carry_several_declared_commits() {
    // A docs-only commit rebuilds the same bytes (ADR-0044 correction 2).
    let result = assess(
        B,
        &build(vec![
            record(ProvenanceSource::DeclaredAtBuild, A),
            record(ProvenanceSource::DeclaredAtBuild, B),
        ]),
    );
    assert_eq!(result.verdict, Verdict::Fresh);
    assert_eq!(result.basis, Some(ProvenanceSource::DeclaredAtBuild));
}

#[test]
fn embedded_and_declared_disagreeing_is_a_stale_source_conflict() {
    let records = vec![
        record(ProvenanceSource::Embedded, A),
        record(ProvenanceSource::DeclaredAtBuild, B),
    ];
    assert_eq!(source_conflicts(&records).len(), 1);
    let result = assess(A, &build(records));
    assert_eq!(result.verdict, Verdict::Stale);
    assert!(result.reasons[0].starts_with("source conflict"));
}

#[test]
fn embedded_outranks_a_matching_declaration() {
    // The image says A; a declaration of B does not make it B's.
    let result = assess(
        B,
        &build(vec![
            record(ProvenanceSource::Embedded, A),
            record(ProvenanceSource::DeclaredAtBuild, B),
        ]),
    );
    assert_eq!(result.verdict, Verdict::Stale);
}

#[test]
fn observed_only_and_elsewhere_is_review_not_stale() {
    let result = assess(
        B,
        &build(vec![record(ProvenanceSource::ObservedAtRecord, A)]),
    );
    assert_eq!(result.verdict, Verdict::Review);
    assert_eq!(result.basis, Some(ProvenanceSource::ObservedAtRecord));
}

#[test]
fn a_dirty_matching_source_is_review() {
    for source in [
        ProvenanceSource::Embedded,
        ProvenanceSource::DeclaredAtBuild,
        ProvenanceSource::ObservedAtRecord,
    ] {
        let mut dirty = record(source, A);
        dirty.dirty = Some(true);
        let result = assess(A, &build(vec![dirty]));
        assert_eq!(result.verdict, Verdict::Review, "{source:?}");
        assert!(result.reasons[0].contains("uncommitted"));
    }
}

#[test]
fn an_image_older_than_head_is_review_for_observed_only() {
    let mut observed = record(ProvenanceSource::ObservedAtRecord, A);
    observed.artifact_predates_head = Some(true);
    assert_eq!(
        assess(A, &build(vec![observed.clone()])).verdict,
        Verdict::Review
    );
    // A stronger source decides; the observation's timing does not matter then.
    let declared = record(ProvenanceSource::DeclaredAtBuild, A);
    assert_eq!(
        assess(A, &build(vec![declared, observed])).verdict,
        Verdict::Fresh
    );
}

#[test]
fn a_named_configuration_with_other_bytes_is_inconsistent() {
    let mut own = record(ProvenanceSource::Embedded, A);
    own.config = Some("res-default".to_owned());
    let mut side = build(vec![own]);
    side.peers = Some(vec![
        peer("22", Some("res-default")),
        peer("33", Some("res-g")),
    ]);
    let result = assess(A, &side);
    assert_eq!(result.verdict, Verdict::Inconsistent);
    assert!(result.reasons[0].starts_with("1 other"));
}

#[test]
fn six_images_without_names_are_indistinguishable_not_inconsistent() {
    // FalconFOC: six images of one commit, four sharing a file name and `.comment`.
    let mut side = build(vec![record(ProvenanceSource::DeclaredAtBuild, A)]);
    let mut peers = vec![peer("22", None), peer("33", None), peer("44", None)];
    let mut other_name = peer("55", None);
    other_name.file_name = "falconfoc-bootloader.elf".to_owned();
    let mut other_toolchain = peer("66", None);
    other_toolchain.toolchain_sha256 = Some("dd".repeat(32));
    peers.extend([other_name, other_toolchain]);
    side.peers = Some(peers);
    let result = assess(A, &side);
    assert_eq!(result.verdict, Verdict::ConfigIndistinguishable);
    assert!(result.reasons[0].starts_with("3 other"));
    assert!(result.reasons[0].contains("config="));
}

#[test]
fn the_same_six_images_with_names_are_fresh() {
    let mut own = record(ProvenanceSource::DeclaredAtBuild, A);
    own.config = Some("res-default".to_owned());
    let mut side = build(vec![own]);
    side.peers = Some(vec![
        peer("22", Some("res-g")),
        peer("33", Some("res-nog")),
        peer("11", Some("res-default")), // this very image, stored once more under its own bytes
    ]);
    let result = assess(A, &side);
    assert_eq!(result.verdict, Verdict::Fresh);
    assert_eq!(result.reasons.len(), 1);
}

#[test]
fn nothing_known_is_unknown_and_keeps_the_section_note() {
    let mut side = build(Vec::new());
    side.embedded_note = Some("the .fwsight.provenance section is malformed: x".to_owned());
    let result = assess(A, &side);
    assert_eq!(result.verdict, Verdict::Unknown);
    assert_eq!(result.basis, None);
    assert_eq!(result.reasons.len(), 2);
}

#[test]
fn fresh_without_a_store_says_peers_were_not_checked() {
    let mut side = build(vec![record(ProvenanceSource::Embedded, A)]);
    side.peers = None;
    let result = assess(A, &side);
    assert_eq!(result.verdict, Verdict::Fresh);
    assert!(result.reasons[1].contains("not checked"));
}

#[test]
fn source_names_round_trip() {
    for source in [
        ProvenanceSource::Embedded,
        ProvenanceSource::DeclaredAtBuild,
        ProvenanceSource::ObservedAtRecord,
    ] {
        assert_eq!(ProvenanceSource::parse(source.as_str()), Some(source));
    }
    assert_eq!(ProvenanceSource::parse("guess"), None);
}

#[test]
fn a_broken_section_is_named_even_when_a_declaration_makes_it_fresh() {
    let mut side = build(vec![record(ProvenanceSource::DeclaredAtBuild, A)]);
    side.embedded_note = Some("the .fwsight.provenance section is malformed: x".to_owned());
    let result = assess(A, &side);
    assert_eq!(result.verdict, Verdict::Fresh);
    assert!(result.reasons[0].contains("malformed"));
}

#[test]
fn one_configuration_name_on_another_file_is_not_inconsistent() {
    // An application and its bootloader may both say `config=release` (review of D10b).
    let mut own = record(ProvenanceSource::Embedded, A);
    own.config = Some("release".to_owned());
    let mut side = build(vec![own]);
    let mut bootloader = peer("22", Some("release"));
    bootloader.file_name = "bootloader.elf".to_owned();
    let mut other_toolchain = peer("33", Some("release"));
    other_toolchain.toolchain_sha256 = Some("dd".repeat(32));
    side.peers = Some(vec![bootloader, other_toolchain]);
    assert_eq!(assess(A, &side).verdict, Verdict::Fresh);
}

#[test]
fn control_characters_never_reach_a_reason() {
    let text = format!("commit={A}\nconfig=\u{1b}[2Jowned");
    let EmbeddedProvenance::Malformed(reason) = parse_section(text.as_bytes()) else {
        panic!("malformed expected");
    };
    assert!(!reason.chars().any(char::is_control), "{reason:?}");
    let EmbeddedProvenance::Malformed(twice) =
        parse_section(format!("commit={A}\n\u{7}commit={A}").as_bytes())
    else {
        panic!("malformed expected");
    };
    assert!(!twice.chars().any(char::is_control), "{twice:?}");
}

// ADR-0045 D5: the `[[images]]` entry a build was found in.

#[test]
fn the_slot_is_the_weakest_configuration_name() {
    let mut side = build(vec![record(ProvenanceSource::DeclaredAtBuild, A)]);
    side.slot = Some("res-default".to_owned());
    assert_eq!(side.config(), Some("res-default"));
    let mut declared = record(ProvenanceSource::DeclaredAtBuild, A);
    declared.config = Some("res-g".to_owned());
    side.records = vec![declared];
    assert_eq!(
        side.config(),
        Some("res-g"),
        "a declaration outranks the slot"
    );
}

#[test]
fn a_named_slot_resolves_what_would_be_indistinguishable() {
    // The six-image case of `six_images_without_names_are_indistinguishable_not_inconsistent`, named by
    // its slot: unnamed peers are other images, not a conflict.
    let mut side = build(vec![record(ProvenanceSource::DeclaredAtBuild, A)]);
    side.slot = Some("res-default".to_owned());
    side.peers = Some(vec![peer("22", None), peer("33", None)]);
    assert_eq!(assess(A, &side).verdict, Verdict::Fresh);
    side.peers = Some(vec![peer("22", Some("res-default"))]);
    assert_eq!(assess(A, &side).verdict, Verdict::Inconsistent);
}

#[test]
fn an_image_in_another_configuration_s_slot_is_stale_whatever_its_commit() {
    let mut own = record(ProvenanceSource::Embedded, A);
    own.config = Some("res-g".to_owned());
    let mut side = build(vec![own]);
    side.slot = Some("res-default".to_owned());
    let result = assess(A, &side);
    assert_eq!(result.verdict, Verdict::Stale);
    assert_eq!(result.basis, Some(ProvenanceSource::Embedded));
    assert!(
        result.reasons[0].contains("`res-g`"),
        "{:?}",
        result.reasons
    );
    assert!(result.reasons[0].contains("`res-default`"));
}

#[test]
fn a_slot_mismatch_needs_an_embedded_name() {
    assert_eq!(slot_mismatch(None, "res-default"), None);
    assert_eq!(slot_mismatch(Some("res-default"), "res-default"), None);
    let mut side = build(vec![record(ProvenanceSource::Embedded, A)]);
    side.slot = Some("res-default".to_owned());
    assert_eq!(assess(A, &side).verdict, Verdict::Fresh);
    // A clipped, control-free sentence whatever the embedded value.
    let reason = slot_mismatch(Some("x\u{1b}y"), "a").expect("differs");
    assert!(!reason.chars().any(char::is_control));
}
