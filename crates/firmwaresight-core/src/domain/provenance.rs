//! Build provenance and baseline freshness (ADR-0044).
//!
//! Three sources say which commit a build came from, each with its own evidence class:
//! - `embedded` (Observed): the `.fwsight.provenance` section of the ELF itself;
//! - `declared-at-build` (Declared): the build script's `--commit`;
//! - `observed-at-record` (Derived): the workspace HEAD when the build was recorded.
//!
//! This module parses the section, checks commit ids and configuration names, and decides the freshness
//! verdict of one build against the commit a caller expects. It reads no file, no Git and no store: the
//! callers hand it what they observed.

/// The ELF section a build may carry its own provenance in.
pub const SECTION_NAME: &str = ".fwsight.provenance";

/// The largest section that is read. Three short `key=value` lines fit many times over; anything larger is
/// not this convention.
pub const MAX_SECTION_BYTES: u64 = 4096;

/// The longest configuration name.
pub const MAX_CONFIG_NAME_LEN: usize = 64;

/// A full Git object id: 40 (SHA-1) or 64 (SHA-256) lowercase hex characters. A prefix is refused, because
/// whether a prefix is unique depends on a repository the tool cannot see.
#[must_use]
pub fn is_full_commit_id(value: &str) -> bool {
    (value.len() == 40 || value.len() == 64)
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A configuration name: 1 to 64 characters of `A-Z a-z 0-9 . _ -`.
#[must_use]
pub fn is_valid_config_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_CONFIG_NAME_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Where a provenance record came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProvenanceSource {
    /// Written in the ELF and read back (Observed).
    Embedded,
    /// Stated by the build script at build time (Declared).
    DeclaredAtBuild,
    /// The workspace HEAD when the build was recorded (Derived).
    ObservedAtRecord,
}

impl ProvenanceSource {
    /// The stored and printed name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Embedded => "embedded",
            Self::DeclaredAtBuild => "declared-at-build",
            Self::ObservedAtRecord => "observed-at-record",
        }
    }

    /// The inverse of [`Self::as_str`].
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "embedded" => Some(Self::Embedded),
            "declared-at-build" => Some(Self::DeclaredAtBuild),
            "observed-at-record" => Some(Self::ObservedAtRecord),
            _ => None,
        }
    }
}

/// One source's statement about one build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenanceRecord {
    pub source: ProvenanceSource,
    /// Always a full commit id ([`is_full_commit_id`]).
    pub commit: String,
    /// `None` when the source did not say.
    pub dirty: Option<bool>,
    /// `None` when the source did not say. Always a valid name ([`is_valid_config_name`]).
    pub config: Option<String>,
    /// Observed records only: whether the image's modification time was earlier than the HEAD commit's.
    pub artifact_predates_head: Option<bool>,
}

/// What the `.fwsight.provenance` section of one ELF holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbeddedProvenance {
    /// The ELF has no such section.
    Absent,
    /// The section is present but does not follow the convention; the reason says how.
    Malformed(String),
    /// The section's record, with source [`ProvenanceSource::Embedded`].
    Present(ProvenanceRecord),
}

impl EmbeddedProvenance {
    /// The record, when there is one.
    #[must_use]
    pub fn record(&self) -> Option<&ProvenanceRecord> {
        match self {
            Self::Present(record) => Some(record),
            _ => None,
        }
    }
}

/// Parse a `.fwsight.provenance` section's bytes. Bounded and total: anything off-convention is
/// [`EmbeddedProvenance::Malformed`] with the reason, never a panic.
#[must_use]
pub fn parse_section(bytes: &[u8]) -> EmbeddedProvenance {
    if bytes.len() as u64 > MAX_SECTION_BYTES {
        return malformed(format!(
            "it holds {} bytes, more than the {MAX_SECTION_BYTES} this convention allows",
            bytes.len()
        ));
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return malformed("it is not UTF-8 text".to_owned());
    };

    let mut commit: Option<&str> = None;
    let mut dirty: Option<bool> = None;
    let mut config: Option<&str> = None;
    // A trailing NUL is what `echo … > file` plus some linkers leave; it ends the text.
    for raw in text.trim_end_matches('\0').lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return malformed(format!("the line `{}` has no `=`", clip(line)));
        };
        let (key, value) = (key.trim(), value.trim());
        let slot_taken = match key {
            "commit" => commit.replace(value).is_some(),
            "config" => config.replace(value).is_some(),
            "dirty" => {
                let parsed = match value {
                    "0" => false,
                    "1" => true,
                    other => {
                        return malformed(format!("`dirty` must be 0 or 1, not `{}`", clip(other)));
                    }
                };
                dirty.replace(parsed).is_some()
            }
            other => return malformed(format!("the key `{}` is not part of it", clip(other))),
        };
        if slot_taken {
            return malformed(format!("the key `{}` appears twice", clip(key)));
        }
    }

    let Some(commit) = commit else {
        return malformed("it has no `commit=` line".to_owned());
    };
    if !is_full_commit_id(commit) {
        return malformed(format!(
            "`commit` must be a full 40- or 64-character lowercase hex id, not `{}`",
            clip(commit)
        ));
    }
    if let Some(name) = config
        && !is_valid_config_name(name)
    {
        return malformed(format!(
            "`config` must be 1 to {MAX_CONFIG_NAME_LEN} characters of letters, digits, `.`, `_` or `-`, not `{}`",
            clip(name)
        ));
    }

    EmbeddedProvenance::Present(ProvenanceRecord {
        source: ProvenanceSource::Embedded,
        commit: commit.to_owned(),
        dirty,
        config: config.map(str::to_owned),
        artifact_predates_head: None,
    })
}

fn malformed(why: String) -> EmbeddedProvenance {
    EmbeddedProvenance::Malformed(format!("the {SECTION_NAME} section is malformed: {why}"))
}

/// A value quoted in a reason, cut so a hostile section cannot fill a terminal, and with every control
/// character replaced so it cannot drive one (review of D10b).
fn clip(value: &str) -> String {
    const MAX: usize = 48;
    let mut out: String = value
        .chars()
        .take(MAX)
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect();
    if value.chars().count() > MAX {
        out.push('…');
    }
    out
}

/// Another stored image of the expected commit (ADR-0044 D3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub sha256: String,
    pub config: Option<String>,
    pub file_name: String,
    pub toolchain_sha256: Option<String>,
}

/// Everything known about one build when its freshness is assessed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildProvenance {
    /// The image's bytes, so a peer with the same bytes is not counted against it.
    pub sha256: String,
    pub file_name: String,
    pub toolchain_sha256: Option<String>,
    /// Every record: the image's own and the store's.
    pub records: Vec<ProvenanceRecord>,
    /// Why the image's own section could not be read, when it could not.
    pub embedded_note: Option<String>,
    /// The other stored images of the expected commit; `None` when no store was consulted.
    pub peers: Option<Vec<Peer>>,
    /// The `[[images]]` entry this build was found in, in an `--images` run (ADR-0045 D5): the weakest
    /// configuration-name source, and the name an embedded `config=` must agree with.
    pub slot: Option<String>,
}

/// Why an image found in the `[[images]]` entry `slot` is another configuration, when its embedded
/// `config=` names one (ADR-0045 D5). `None` when they agree or the image names none.
#[must_use]
pub fn slot_mismatch(embedded_config: Option<&str>, slot: &str) -> Option<String> {
    let own = embedded_config?;
    (own != slot).then(|| {
        format!(
            "the image says it is configuration `{}`, but it was found where image `{}` belongs",
            clip(own),
            clip(slot)
        )
    })
}

impl BuildProvenance {
    /// The configuration name, strongest source first: embedded, then declared, then the `[[images]]`
    /// entry the build was found in (ADR-0044 D3 as amended by ADR-0045 D5).
    #[must_use]
    pub fn config(&self) -> Option<&str> {
        [
            ProvenanceSource::Embedded,
            ProvenanceSource::DeclaredAtBuild,
        ]
        .into_iter()
        .find_map(|source| {
            self.records
                .iter()
                .filter(|record| record.source == source)
                .find_map(|record| record.config.as_deref())
        })
        .or(self.slot.as_deref())
    }

    /// The ADR-0045 D5 mismatch between the embedded configuration and the slot, if any.
    #[must_use]
    pub fn slot_mismatch(&self) -> Option<String> {
        let slot = self.slot.as_deref()?;
        let embedded = self
            .of(ProvenanceSource::Embedded)
            .find_map(|record| record.config.as_deref());
        slot_mismatch(embedded, slot)
    }

    fn of(&self, source: ProvenanceSource) -> impl Iterator<Item = &ProvenanceRecord> {
        self.records
            .iter()
            .filter(move |record| record.source == source)
    }
}

/// The freshness verdict of one build (ADR-0044 D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Fresh,
    Stale,
    Review,
    Inconsistent,
    ConfigIndistinguishable,
    Unknown,
}

impl Verdict {
    /// The printed and serialized name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Stale => "stale",
            Self::Review => "review",
            Self::Inconsistent => "inconsistent",
            Self::ConfigIndistinguishable => "configIndistinguishable",
            Self::Unknown => "unknown",
        }
    }
}

/// A verdict, the source it rests on, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Freshness {
    pub expected: String,
    pub verdict: Verdict,
    /// The strongest source the verdict rests on; `None` when there is none.
    pub basis: Option<ProvenanceSource>,
    pub reasons: Vec<String>,
}

/// Commits from the embedded record that the declared records contradict (ADR-0044 D5 row 3). Each is one
/// sentence; empty when the two agree or either is missing.
#[must_use]
pub fn source_conflicts(records: &[ProvenanceRecord]) -> Vec<String> {
    let Some(embedded) = records
        .iter()
        .find(|record| record.source == ProvenanceSource::Embedded)
    else {
        return Vec::new();
    };
    records
        .iter()
        .filter(|record| {
            record.source == ProvenanceSource::DeclaredAtBuild && record.commit != embedded.commit
        })
        .map(|declared| {
            format!(
                "source conflict: the image says commit {}, but commit {} was declared for the same bytes",
                embedded.commit, declared.commit
            )
        })
        .collect()
}

/// Assess one build against the commit the caller expects (ADR-0044 D5). The table's rows are checked in
/// order and the first that applies decides. When the image's own section could not be read, that comes
/// first among the reasons whatever the verdict, so a FRESH resting on a declaration still says the image's
/// section was broken (review of D10b).
#[must_use]
pub fn assess(expected: &str, build: &BuildProvenance) -> Freshness {
    let mut freshness = decide(expected, build);
    if let Some(note) = &build.embedded_note {
        freshness.reasons.insert(0, note.clone());
    }
    freshness
}

fn decide(expected: &str, build: &BuildProvenance) -> Freshness {
    let verdict =
        |verdict: Verdict, basis: Option<ProvenanceSource>, reasons: Vec<String>| Freshness {
            expected: expected.to_owned(),
            verdict,
            basis,
            reasons,
        };

    // ADR-0045 D5: bytes that say they are another configuration than the slot they were found in are not
    // the build the caller expects, whatever their commit.
    if let Some(mismatch) = build.slot_mismatch() {
        return verdict(
            Verdict::Stale,
            Some(ProvenanceSource::Embedded),
            vec![mismatch],
        );
    }

    let embedded: Vec<&ProvenanceRecord> = build.of(ProvenanceSource::Embedded).collect();
    let declared: Vec<&ProvenanceRecord> = build.of(ProvenanceSource::DeclaredAtBuild).collect();
    let observed: Vec<&ProvenanceRecord> = build.of(ProvenanceSource::ObservedAtRecord).collect();

    // Rows 1-4: which commit the build came from, strongest source first.
    let (basis, matching): (ProvenanceSource, Vec<&ProvenanceRecord>) = if let Some(own) =
        embedded.first()
    {
        if own.commit != expected {
            return verdict(
                Verdict::Stale,
                Some(ProvenanceSource::Embedded),
                vec![format!(
                    "the image says it was built from commit {}, not {expected}",
                    own.commit
                )],
            );
        }
        let conflicts = source_conflicts(&build.records);
        if !conflicts.is_empty() {
            return verdict(Verdict::Stale, Some(ProvenanceSource::Embedded), conflicts);
        }
        (ProvenanceSource::Embedded, vec![*own])
    } else if !declared.is_empty() {
        let matching: Vec<&ProvenanceRecord> = declared
            .iter()
            .copied()
            .filter(|record| record.commit == expected)
            .collect();
        if matching.is_empty() {
            return verdict(
                Verdict::Stale,
                Some(ProvenanceSource::DeclaredAtBuild),
                vec![format!(
                    "the build was declared at {}, not {expected}",
                    commit_list(&declared)
                )],
            );
        }
        (ProvenanceSource::DeclaredAtBuild, matching)
    } else if !observed.is_empty() {
        let matching: Vec<&ProvenanceRecord> = observed
            .iter()
            .copied()
            .filter(|record| record.commit == expected)
            .collect();
        if matching.is_empty() {
            return verdict(
                Verdict::Review,
                Some(ProvenanceSource::ObservedAtRecord),
                vec![format!(
                    "when the build was recorded the workspace was at {}, not {expected}; which commit it was built from is not proven",
                    commit_list(&observed)
                )],
            );
        }
        (ProvenanceSource::ObservedAtRecord, matching)
    } else {
        return verdict(
            Verdict::Unknown,
            None,
            vec![format!(
                "which commit this build came from cannot be proven: the image carries no readable {SECTION_NAME} section and no commit was recorded for it"
            )],
        );
    };

    // Rows 5-6: the matching source says the tree was not clean.
    if matching.iter().any(|record| record.dirty == Some(true)) {
        let reason = if basis == ProvenanceSource::ObservedAtRecord {
            format!(
                "the workspace had uncommitted changes when the build was recorded, so it may not be commit {expected}'s content"
            )
        } else {
            format!(
                "the image was built with uncommitted changes, so it is not commit {expected}'s content"
            )
        };
        return verdict(Verdict::Review, Some(basis), vec![reason]);
    }
    if basis == ProvenanceSource::ObservedAtRecord
        && matching
            .iter()
            .any(|record| record.artifact_predates_head == Some(true))
    {
        return verdict(
            Verdict::Review,
            Some(basis),
            vec![format!(
                "the image is older than commit {expected}, so the commit seen when it was recorded may not be the one it was built from"
            )],
        );
    }

    // Rows 7-8: other stored images of the same commit.
    let mut reasons = Vec::new();
    match &build.peers {
        None => reasons.push(
            "no store was consulted, so other images of this commit were not checked".to_owned(),
        ),
        Some(peers) => {
            let others = peers.iter().filter(|peer| peer.sha256 != build.sha256);
            if let Some(config) = build.config() {
                // The whole configuration key (D3): two images of one configuration name but another file or
                // toolchain (an application and its bootloader, say) are different images, not a conflict.
                let differing = others
                    .filter(|peer| {
                        peer.config.as_deref() == Some(config)
                            && peer.file_name == build.file_name
                            && peer.toolchain_sha256 == build.toolchain_sha256
                    })
                    .count();
                if differing > 0 {
                    return verdict(
                        Verdict::Inconsistent,
                        Some(basis),
                        vec![format!(
                            "{differing} other stored image(s) of commit {expected} with configuration `{config}` have different bytes"
                        )],
                    );
                }
            } else {
                let differing = others
                    .filter(|peer| {
                        peer.file_name == build.file_name
                            && peer.toolchain_sha256 == build.toolchain_sha256
                    })
                    .count();
                if differing > 0 {
                    return verdict(
                        Verdict::ConfigIndistinguishable,
                        Some(basis),
                        vec![format!(
                            "{differing} other stored image(s) of commit {expected} share this file name and toolchain but have different bytes, so which configuration this one is cannot be told; write `config=` into the image's {SECTION_NAME} section, or record it with --config"
                        )],
                    );
                }
            }
        }
    }

    reasons.insert(
        0,
        format!("commit {expected} matches, on {} evidence", basis.as_str()),
    );
    verdict(Verdict::Fresh, Some(basis), reasons)
}

fn commit_list(records: &[&ProvenanceRecord]) -> String {
    let mut commits: Vec<&str> = records
        .iter()
        .map(|record| record.commit.as_str())
        .collect();
    commits.sort_unstable();
    commits.dedup();
    commits.join(", ")
}

#[cfg(test)]
mod tests;
