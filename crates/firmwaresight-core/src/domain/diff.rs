//! Deterministic build-to-build diff.
//!
//! `04_TECH/02_DOMAIN_MODEL.md` names `Diff` as a first-class entity with a base snapshot, a
//! target snapshot, totals and per-collection change lists, and states as an invariant that a diff
//! never mutates either snapshots (`:105`). This module is the single owner of those semantics:
//! matching, change kinds, delta arithmetic, comparability, ambiguity and ordering. Storage
//! retrieves persisted facts, and the shell, the report and the UI only project what is decided
//! here (AGENTS.md 3).
//!
//! Two rules shape everything below. Absence is not zero: a row that exists on one side is an
//! addition or a removal, never a change from or to `0` (`DESIGN.md` §5 Diff Row). And weaker
//! evidence never borrows the confidence of stronger evidence: an exact total compared against a
//! partial one yields a partial delta, not an exact one
//! (`04_TECH/23_MEMORY_ACCOUNTING_MODEL.md`).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::domain::identity::Fact;
use crate::domain::section::SectionRole;

/// How a row appears in a diff. Rows that matched and differ in nothing verifiable are counted but
/// never listed, so a change table holds changes.
///
/// These words are diff vocabulary. They are not Gate states and must not be rendered as `PASS`,
/// `REVIEW` or `BLOCK`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ChangeKind {
    Added,
    Changed,
    Removed,
}

impl ChangeKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Changed => "Changed",
            Self::Removed => "Removed",
        }
    }
}

/// How much of a comparison actually rests on numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparability {
    /// Both sides carry an exactly accounted-for number.
    Exact,
    /// At least one side is a floor rather than a complete total.
    Partial,
    /// At least one side has no number, so no delta exists either.
    Unknown,
}

impl Comparability {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Partial => "partial",
            Self::Unknown => "unknown",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::Exact => 0,
            Self::Partial => 1,
            Self::Unknown => 2,
        }
    }
}

/// The persisted state of one memory budget, as `memory_footprints` stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetState {
    Exact,
    Partial,
    Unknown,
}

impl BudgetState {
    /// Reads back the `exact` / `partial` / `unknown` check constraint. Anything else stays
    /// unknown rather than being guessed into a stronger class.
    #[must_use]
    pub fn parse(stored: &str) -> Self {
        match stored {
            "exact" => Self::Exact,
            "partial" => Self::Partial,
            _ => Self::Unknown,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Partial => "partial",
            Self::Unknown => "unknown",
        }
    }

    const fn comparability(self) -> Comparability {
        match self {
            Self::Exact => Comparability::Exact,
            Self::Partial => Comparability::Partial,
            Self::Unknown => Comparability::Unknown,
        }
    }
}

/// One numeric comparison, built so that absent, zero and unknown stay three different things.
///
/// `delta` exists only when both sides carry a number and the difference fits an `i64`. The
/// arithmetic is checked, so a pathological `u64` pair produces no delta instead of a wrap or a
/// panic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByteChange {
    pub base: Option<u64>,
    pub target: Option<u64>,
    pub delta: Option<i64>,
    pub comparability: Comparability,
    pub reason: Option<String>,
}

impl ByteChange {
    /// Compare two quantities of the same kind. `delta = target - base`, so positive means the
    /// target side is bigger.
    #[must_use]
    pub fn between(base: Option<u64>, target: Option<u64>, comparability: Comparability) -> Self {
        let delta = match (base, target) {
            (Some(from), Some(to)) => checked_delta(from, to),
            _ => None,
        };
        Self {
            base,
            target,
            delta,
            comparability,
            reason: change_reason(base, target, delta, comparability),
        }
    }

    /// A row that exists only on the target side. `0 -> n` would claim the base build held a zero
    /// sized thing, and it held nothing at all.
    #[must_use]
    pub fn added(bytes: Option<u64>) -> Self {
        Self {
            base: None,
            target: bytes,
            delta: None,
            comparability: Comparability::Unknown,
            reason: Some(
                "present only in the target build: an addition is not a change from zero"
                    .to_owned(),
            ),
        }
    }

    /// The mirror image of [`ByteChange::added`].
    #[must_use]
    pub fn removed(bytes: Option<u64>) -> Self {
        Self {
            base: bytes,
            target: None,
            delta: None,
            comparability: Comparability::Unknown,
            reason: Some(
                "present only in the base build: a removal is not a change to zero".to_owned(),
            ),
        }
    }

    /// A quantity that exists on both sides but has no number on at least one of them.
    #[must_use]
    pub fn unknown(base: Option<u64>, target: Option<u64>, reason: impl Into<String>) -> Self {
        Self {
            base,
            target,
            delta: None,
            comparability: Comparability::Unknown,
            reason: Some(reason.into()),
        }
    }

    #[must_use]
    pub fn has_delta(&self) -> bool {
        self.delta.is_some()
    }
}

fn checked_delta(base: u64, target: u64) -> Option<i64> {
    i64::try_from(i128::from(target) - i128::from(base)).ok()
}

fn change_reason(
    base: Option<u64>,
    target: Option<u64>,
    delta: Option<i64>,
    comparability: Comparability,
) -> Option<String> {
    if base.is_none() || target.is_none() {
        let missing = if base.is_none() { "base" } else { "target" };
        return Some(format!(
            "no {missing} number is recorded, so no delta exists; that absence is not a zero"
        ));
    }
    if delta.is_none() {
        return Some("the difference does not fit a signed 64-bit count".to_owned());
    }
    match comparability {
        Comparability::Exact => None,
        Comparability::Partial => Some(
            "at least one side is a partially accounted total, so this delta is a floor rather than an exact figure"
                .to_owned(),
        ),
        Comparability::Unknown => Some("at least one side is unknown".to_owned()),
    }
}

/// The persisted identity of the primary artifact behind one side of a comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffArtifact {
    /// File name only: a host path never enters a diff, an export or the UI (AGENTS.md 7).
    pub file_name: String,
    pub sha256: String,
    pub byte_size: u64,
}

/// One budget's persisted total and how completely it is accounted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffBudget {
    pub state: BudgetState,
    pub bytes: Option<u64>,
}

impl DiffBudget {
    #[must_use]
    pub fn unknown_total() -> Self {
        Self {
            state: BudgetState::Unknown,
            bytes: None,
        }
    }
}

/// How strongly one side's memory numbers are evidenced, read back from stored facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideEvidence {
    /// Whether a supported linker MAP is stored as an artifact of this build.
    pub map_backed: bool,
    /// The persisted layout source label, for example `map`.
    pub layout_source: String,
    /// The persisted weakest accounting basis, for example `MapRegionAndElfLoad`.
    pub weakest_basis: Option<String>,
}

/// One side's persisted memory footprint, in the two budgets ADR-0021 keeps separate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffMemory {
    pub nonvolatile: DiffBudget,
    pub runtime_ram: DiffBudget,
    pub excluded_metadata_bytes: u64,
    pub evidence: SideEvidence,
}

/// One side's memory totals as the diff reports them.
///
/// Prompt §14 requires each side to keep its own exact / partial / unknown state: a floor of 100
/// bytes against an exact 100 must not read as exact against exact. A side with no stored footprint
/// row is [`DiffSideMemory::absent`], which is still not the same claim as a row that says zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSideMemory {
    /// False when this build has no stored footprint row at all.
    pub footprint_row_present: bool,
    pub nonvolatile: DiffBudget,
    pub runtime_ram: DiffBudget,
    /// Device metadata excluded from both budgets on this side, absent when there is no row.
    pub excluded_metadata_bytes: Option<u64>,
    pub evidence: SideEvidence,
}

impl DiffSideMemory {
    #[must_use]
    pub fn from_memory(memory: &DiffMemory) -> Self {
        Self {
            footprint_row_present: true,
            nonvolatile: memory.nonvolatile,
            runtime_ram: memory.runtime_ram,
            excluded_metadata_bytes: Some(memory.excluded_metadata_bytes),
            evidence: memory.evidence.clone(),
        }
    }

    /// The side that has no footprint row: unknown totals, and an evidence record that says so.
    #[must_use]
    pub fn absent() -> Self {
        Self {
            footprint_row_present: false,
            nonvolatile: DiffBudget::unknown_total(),
            runtime_ram: DiffBudget::unknown_total(),
            excluded_metadata_bytes: None,
            evidence: SideEvidence {
                map_backed: false,
                layout_source: "absent".to_owned(),
                weakest_basis: None,
            },
        }
    }

    fn side(side: &DiffSnapshotInput) -> Self {
        match &side.memory {
            Some(memory) => Self::from_memory(memory),
            None => Self::absent(),
        }
    }
}

/// One persisted section, with every undetermined field still undetermined.
///
/// `file_offset` has no reason column in storage, so it stays an `Option` rather than a `Fact`:
/// the diff may say the offset is unknown, but must not dress up a reason nobody recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSection {
    /// Row position inside one build. Never an identity across builds.
    pub index: i64,
    pub name: Fact<String>,
    pub role: String,
    pub alloc: bool,
    pub write: bool,
    pub execute: bool,
    pub virtual_address: Fact<u64>,
    pub load_address: Fact<u64>,
    pub file_offset: Option<u64>,
    pub file_size: u64,
    pub memory_size: Fact<u64>,
    pub region: Fact<String>,
}

/// One persisted symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSymbol {
    /// Row position inside one build. Never an identity across builds.
    pub ordinal: i64,
    pub name: Fact<String>,
    /// No reason column exists for addresses either, so an unknown address stays an `Option`.
    pub address: Option<u64>,
    pub size: Fact<u64>,
    pub kind: String,
    pub binding: String,
    pub section_ref: String,
}

/// Everything one side of a comparison needs, and nothing else.
///
/// Deliberately narrower than `BuildSnapshot`: a stored snapshot has to stay comparable after the
/// original ELF and MAP have moved or been deleted, so this input is hydrated from persisted facts
/// and never re-reads a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSnapshotInput {
    pub snapshot_id: String,
    pub artifact: DiffArtifact,
    /// `None` when the build has no persisted footprint row, which is reported as unknown rather
    /// than as zero.
    pub memory: Option<DiffMemory>,
    pub sections: Vec<DiffSection>,
    pub symbols: Vec<DiffSymbol>,
    /// Per-object and per-library usage (ADR-0033). `None` when the build stored no object rows:
    /// no MAP, a MAP without rows, or a build stored before the rows were kept.
    pub attribution: Option<crate::domain::attribution::AttributionSummary>,
    /// Each memory region's section sum, span and gaps (ADR-0043 D5). `None` when the input no longer holds
    /// section intervals: storage keeps per-region totals, not the intervals a span is derived from.
    pub regions: Option<Vec<DiffRegion>>,
}

/// One memory region of one side, with the two figures a reader may compare against the linker (ADR-0043 D5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRegion {
    pub name: String,
    /// `Nonvolatile`, `VolatileRam` or `Unknown`.
    pub kind: String,
    /// The section sum the budgets use; `None` when the region's occupancy is not exact.
    pub used_bytes: Option<u64>,
    /// `None` when the occupancy is not exact or nothing is charged to the region.
    pub span: Option<crate::domain::memory::RegionSpan>,
}

/// Why a side carries no regions, for the reports.
pub const REGIONS_NOT_STORED_REASON: &str =
    "a stored build keeps per-region totals, not the section intervals a span is derived from";

impl DiffSnapshotInput {
    /// Project a freshly analyzed snapshot into a diff input.
    ///
    /// This is the CLI's path: `fwsight diff a.elf b.elf` compares what the parser just produced,
    /// while the desktop compares what storage kept. Both must hand the matcher the same shape and
    /// the same field labels, or the two surfaces would disagree about what changed. Role, kind,
    /// binding and section-reference labels therefore use the same `Debug` text the storage writer
    /// persists, and a footprint is read through the same three budget states.
    #[must_use]
    pub fn from_snapshot(snapshot: &crate::domain::build_snapshot::BuildSnapshot) -> Self {
        // A sealed snapshot carries at least its own artifact; the analyze projection states the same
        // invariant. Naming it here rather than falling back keeps an empty SHA-256 out of the
        // portable document, where it would fail `schemas/diff.schema.json` instead of naming a side.
        let primary = snapshot
            .primary_artifact()
            .expect("a sealed snapshot carries at least its own artifact");
        let map_backed = snapshot
            .artifacts()
            .iter()
            .any(|artifact| artifact.kind == crate::domain::identity::ArtifactKind::Map);

        Self {
            snapshot_id: snapshot.id().as_str().to_owned(),
            artifact: DiffArtifact {
                file_name: display_file_name(&primary.path),
                sha256: primary.sha256.hex().to_owned(),
                byte_size: primary.byte_size,
            },
            memory: snapshot.memory().map(|footprint| DiffMemory {
                nonvolatile: budget_from(&footprint.nonvolatile),
                runtime_ram: budget_from(&footprint.runtime_ram),
                excluded_metadata_bytes: footprint.excluded_metadata_bytes,
                evidence: SideEvidence {
                    map_backed,
                    layout_source: footprint.layout_source.as_label().to_owned(),
                    weakest_basis: footprint.weakest_basis.map(|basis| format!("{basis:?}")),
                },
            }),
            sections: snapshot
                .sections()
                .iter()
                .map(|section| diff_section(section, section.index as i64))
                .collect(),
            symbols: snapshot
                .symbols()
                .iter()
                .enumerate()
                .map(|(ordinal, symbol)| diff_symbol(symbol, ordinal as i64))
                .collect(),
            attribution: snapshot.attribution_summary(),
            // A fresh snapshot always holds its section intervals; without a footprint it simply has no regions.
            regions: Some(snapshot.memory().map_or_else(Vec::new, |footprint| {
                footprint
                    .region_usage
                    .iter()
                    .map(|usage| DiffRegion {
                        name: usage.name.clone(),
                        kind: format!("{:?}", usage.kind),
                        used_bytes: (usage.state == crate::domain::memory::RegionUsageState::Exact)
                            .then_some(usage.used_bytes)
                            .flatten(),
                        span: usage.span(),
                    })
                    .collect()
            })),
        }
    }
}

/// The last component of a stored or supplied path, on either separator.
///
/// A path is an intake fact; a diff, an export and a candidate row are content that must not carry
/// a machine's directory layout (`AGENTS.md` 7). Storage and the CLI share this one rule so the two
/// surfaces cannot disagree about what a build is called.
#[must_use]
pub fn display_file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn budget_from(total: &crate::domain::memory::ByteTotal) -> DiffBudget {
    use crate::domain::memory::ByteTotal;
    let state = match total {
        ByteTotal::Exact { .. } => BudgetState::Exact,
        ByteTotal::Partial { .. } => BudgetState::Partial,
        ByteTotal::Unknown { .. } => BudgetState::Unknown,
    };
    DiffBudget {
        state,
        bytes: if state == BudgetState::Unknown {
            None
        } else {
            total.bytes()
        },
    }
}

fn diff_section(section: &crate::domain::section::Section, index: i64) -> DiffSection {
    DiffSection {
        index,
        name: section.name.clone(),
        role: format!("{:?}", section.role),
        alloc: section.flags.alloc,
        write: section.flags.write,
        execute: section.flags.execute,
        virtual_address: section.virtual_address.clone(),
        load_address: section.load_address.clone(),
        file_offset: section.file_offset.value().copied(),
        file_size: section.file_size,
        memory_size: section.memory_size.clone(),
        region: section.region.clone(),
    }
}

fn diff_symbol(symbol: &crate::domain::symbol::Symbol, ordinal: i64) -> DiffSymbol {
    DiffSymbol {
        // A snapshot keeps symbols in parser order, so this is that order's position: a row
        // position used only for stable output ordering, never as an identity.
        ordinal,
        name: symbol.name.clone(),
        address: symbol.address.value().copied(),
        size: symbol.size.clone(),
        kind: format!("{:?}", symbol.kind),
        binding: format!("{:?}", symbol.binding),
        section_ref: format!("{:?}", symbol.section),
    }
}

/// Whether object or library attribution can be compared, and the delta when it can (ADR-0033 D8).
///
/// Attribution comes from the linker MAP's input-section rows, stored with each build. It is
/// offered only when both builds carry those rows; a build without them is never treated as
/// owning zero bytes per object. Rows are matched by key, and a row present on one side only is
/// Added or Removed, never a change from or to zero, exactly as for sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectAttribution {
    pub available: bool,
    pub reason: String,
    /// Objects whose figures differ or cannot be compared, by key. Unchanged objects are counted.
    pub objects: Vec<ObjectChange>,
    /// The same for libraries (archives).
    pub libraries: Vec<ObjectChange>,
    pub unchanged_objects: usize,
    pub unchanged_libraries: usize,
    /// Library archives whose every unpaired member went into the other build's LTO partitions (ADR-0043 D4):
    /// left out of `libraries`, where they would read as removed or added, and named here.
    pub libraries_in_lto: Vec<String>,
}

/// One object's or library's change between the two builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectChange {
    pub change: ChangeKind,
    pub key: String,
    /// The library an object came from; `None` for an application object and for a library row.
    pub archive: Option<String>,
    pub nonvolatile: ByteChange,
    pub runtime_ram: ByteChange,
    /// True when the name repeats in either build (`main.o`, `main.o#2`), so the row was left
    /// unpaired: the `#N` order follows the link order, and pairing by it could match two unrelated
    /// files. The same rule as an ambiguous section name.
    pub ambiguous: bool,
    /// For the `LTO partitions` row when only one build has partitions: the other build's object keys
    /// compared as one group against it (ADR-0043 D4). Empty otherwise.
    pub folded: Vec<String>,
}

impl ObjectAttribution {
    #[must_use]
    pub fn from_inputs(base: &DiffSnapshotInput, target: &DiffSnapshotInput) -> Self {
        let (Some(from), Some(to)) = (&base.attribution, &target.attribution) else {
            let missing = match (&base.attribution, &target.attribution) {
                (None, None) => "neither build",
                (None, Some(_)) => "the base build",
                _ => "the target build",
            };
            return Self {
                available: false,
                reason: format!(
                    "{missing} stored object rows from a linker MAP, so no object or library delta is claimable; a build without rows is not a build with zero bytes per object"
                ),
                objects: Vec::new(),
                libraries: Vec::new(),
                unchanged_objects: 0,
                unchanged_libraries: 0,
                libraries_in_lto: Vec::new(),
            };
        };
        let (objects, unchanged_objects) = diff_usages(&from.objects, &to.objects);
        let (mut libraries, unchanged_libraries) = diff_usages(&from.libraries, &to.libraries);
        let libraries_in_lto = libraries_inside_partitions(&objects, &mut libraries);
        Self {
            libraries_in_lto,
            available: true,
            reason: "both builds stored object rows from a linker MAP, each charged like its output section; the per-object and per-library rows are listed by the desktop Compare view, and the CLI text report gives their counts and largest changes; this portable document carries neither (ADR-0033 D7)".to_owned(),
            objects,
            libraries,
            unchanged_objects,
            unchanged_libraries,
        }
    }
}

/// The archive of a library-member key (`libapp.a(control.o)` -> `libapp.a`).
fn archive_of(key: &str) -> Option<&str> {
    let open = key.rfind('(')?;
    (open > 0 && key.ends_with(')')).then(|| &key[..open])
}

/// ADR-0043 D4, the library table: an archive that is unpaired on the side without partitions, and whose members
/// were folded into the partition group, is not a removed (or added) library. It is taken out of the table and
/// named. Returns the names, sorted.
fn libraries_inside_partitions(
    objects: &[ObjectChange],
    libraries: &mut Vec<ObjectChange>,
) -> Vec<String> {
    use crate::domain::attribution::LTO_PARTITIONS_KEY;
    let Some(group) = objects
        .iter()
        .find(|row| row.key == LTO_PARTITIONS_KEY && !row.folded.is_empty())
    else {
        return Vec::new();
    };
    let folded: std::collections::BTreeSet<&str> = group
        .folded
        .iter()
        .filter_map(|key| archive_of(key))
        .collect();
    let mut moved = Vec::new();
    libraries.retain(|row| {
        let inside = row.change != ChangeKind::Changed
            && !row.ambiguous
            && folded.contains(row.key.as_str());
        if inside {
            moved.push(row.key.clone());
        }
        !inside
    });
    moved.sort();
    moved
}

fn usage_change(base: Option<u64>, target: Option<u64>, budget: &str) -> ByteChange {
    match (base, target) {
        (Some(_), Some(_)) => ByteChange::between(base, target, Comparability::Exact),
        _ => ByteChange::unknown(
            base,
            target,
            format!("at least one side charges this object's {budget} as unknown"),
        ),
    }
}

/// The name an object key was disambiguated from: `main.o#3` -> `main.o`.
fn key_stem(key: &str) -> &str {
    match key.rsplit_once('#') {
        Some((stem, n))
            if !stem.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) =>
        {
            stem
        }
        _ => key,
    }
}

/// Stems that name more than one object in one build.
fn repeated_stems(
    usages: &[crate::domain::attribution::ObjectUsage],
) -> std::collections::BTreeSet<&str> {
    let mut seen = std::collections::BTreeSet::new();
    let mut repeated = std::collections::BTreeSet::new();
    for usage in usages {
        let stem = key_stem(&usage.key);
        if !seen.insert(stem) {
            repeated.insert(stem);
        }
    }
    repeated
}

fn diff_usages(
    base: &[crate::domain::attribution::ObjectUsage],
    target: &[crate::domain::attribution::ObjectUsage],
) -> (Vec<ObjectChange>, usize) {
    let mut rows = Vec::new();
    let mut unchanged = 0_usize;
    let mut ambiguous_stems = repeated_stems(base);
    ambiguous_stems.extend(repeated_stems(target));
    let ambiguous = |key: &str| ambiguous_stems.contains(key_stem(key));
    // Each side looked up by key once, not by a scan per row; the first of a repeated key wins, as the
    // scan's did.
    let mut by_key: std::collections::BTreeMap<&str, &crate::domain::attribution::ObjectUsage> =
        std::collections::BTreeMap::new();
    for to in target {
        by_key.entry(to.key.as_str()).or_insert(to);
    }
    let base_keys: std::collections::BTreeSet<&str> =
        base.iter().map(|from| from.key.as_str()).collect();
    for from in base {
        if ambiguous(&from.key) {
            rows.push(ObjectChange {
                change: ChangeKind::Removed,
                key: from.key.clone(),
                archive: from.archive.clone(),
                nonvolatile: ByteChange::removed(from.nonvolatile),
                runtime_ram: ByteChange::removed(from.runtime_ram),
                ambiguous: true,
                folded: Vec::new(),
            });
            continue;
        }
        match by_key.get(from.key.as_str()) {
            Some(to) => {
                let nonvolatile = usage_change(from.nonvolatile, to.nonvolatile, "Flash");
                let runtime_ram = usage_change(from.runtime_ram, to.runtime_ram, "RAM");
                if nonvolatile.delta == Some(0) && runtime_ram.delta == Some(0) {
                    unchanged += 1;
                } else {
                    rows.push(ObjectChange {
                        change: ChangeKind::Changed,
                        key: from.key.clone(),
                        archive: to.archive.clone(),
                        nonvolatile,
                        runtime_ram,
                        ambiguous: false,
                        folded: Vec::new(),
                    });
                }
            }
            None => rows.push(ObjectChange {
                change: ChangeKind::Removed,
                key: from.key.clone(),
                archive: from.archive.clone(),
                nonvolatile: ByteChange::removed(from.nonvolatile),
                runtime_ram: ByteChange::removed(from.runtime_ram),
                ambiguous: false,
                folded: Vec::new(),
            }),
        }
    }
    for to in target
        .iter()
        .filter(|to| ambiguous(&to.key) || !base_keys.contains(to.key.as_str()))
    {
        rows.push(ObjectChange {
            change: ChangeKind::Added,
            key: to.key.clone(),
            archive: to.archive.clone(),
            nonvolatile: ByteChange::added(to.nonvolatile),
            runtime_ram: ByteChange::added(to.runtime_ram),
            ambiguous: ambiguous(&to.key),
            folded: Vec::new(),
        });
    }
    fold_into_partitions(&mut rows);
    rows.sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.change.cmp(&b.change)));
    (rows, unchanged)
}

/// ADR-0043 D4: when only one build has an `LTO partitions` row, the other build's unpaired objects are where
/// those bytes came from, as far as the MAP can say. Library members count too: a project that links its own
/// code from a static library (`libapp.a(control.o)`) has that code absorbed into partitions as well. They are
/// compared with the partition row as one group, so the reader sees one Derived delta instead of every source
/// object "removed" and every partition "added". A member LTO left alone (a runtime library's) pairs with
/// itself and is never unpaired, so it is not folded; ambiguous rows keep their own rows.
fn fold_into_partitions(rows: &mut Vec<ObjectChange>) {
    use crate::domain::attribution::LTO_PARTITIONS_KEY;
    let Some(at) = rows
        .iter()
        .position(|row| row.key == LTO_PARTITIONS_KEY && row.change != ChangeKind::Changed)
    else {
        return;
    };
    let partition_side = rows[at].change;
    let other_side = match partition_side {
        ChangeKind::Added => ChangeKind::Removed,
        _ => ChangeKind::Added,
    };
    let foldable = |row: &ObjectChange| {
        row.change == other_side && !row.ambiguous && row.key != LTO_PARTITIONS_KEY
    };
    if !rows.iter().any(foldable) {
        return;
    }
    fn sum(values: impl Iterator<Item = Option<u64>>) -> Option<u64> {
        let mut total = 0_u64;
        for value in values {
            total = total.saturating_add(value?);
        }
        Some(total)
    }
    let group: Vec<&ObjectChange> = rows.iter().filter(|row| foldable(row)).collect();
    let side_value = |row: &ObjectChange, flash: bool| {
        let change = if flash {
            &row.nonvolatile
        } else {
            &row.runtime_ram
        };
        match other_side {
            ChangeKind::Removed => change.base,
            _ => change.target,
        }
    };
    let group_flash = sum(group.iter().map(|row| side_value(row, true)));
    let group_ram = sum(group.iter().map(|row| side_value(row, false)));
    let folded: Vec<String> = group.iter().map(|row| row.key.clone()).collect();
    let partition = &rows[at];
    let (partition_flash, partition_ram) = match partition_side {
        ChangeKind::Added => (partition.nonvolatile.target, partition.runtime_ram.target),
        _ => (partition.nonvolatile.base, partition.runtime_ram.base),
    };
    let (base_flash, target_flash, base_ram, target_ram) = match partition_side {
        ChangeKind::Added => (group_flash, partition_flash, group_ram, partition_ram),
        _ => (partition_flash, group_flash, partition_ram, group_ram),
    };
    let combined = ObjectChange {
        change: ChangeKind::Changed,
        key: LTO_PARTITIONS_KEY.to_owned(),
        archive: None,
        nonvolatile: usage_change(base_flash, target_flash, "Flash"),
        runtime_ram: usage_change(base_ram, target_ram, "RAM"),
        ambiguous: false,
        folded,
    };
    rows.retain(|row| !foldable(row) && row.key != LTO_PARTITIONS_KEY);
    rows.push(combined);
}

/// A section row in the diff, with both sides visible wherever both exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionChange {
    pub change: ChangeKind,
    /// Stable presentation key: the section name when known, otherwise its row position.
    pub key: String,
    /// False when the name itself is unknown, which is why the row could not be matched.
    pub name_known: bool,
    /// True when the row was left unpaired because its name occurs more than once on one or both
    /// sides. Pairing such rows by position would invent a change no evidence supports.
    pub ambiguous: bool,
    pub base: Option<DiffSection>,
    pub target: Option<DiffSection>,
    pub file_size: ByteChange,
    pub memory_size: ByteChange,
    /// Fields that verifiably differ. A field unknown on one side is recorded under
    /// `indeterminate_fields` instead of being claimed as a change.
    pub differing_fields: Vec<String>,
    pub indeterminate_fields: Vec<String>,
}

/// Whether a section row belongs in the rankings of what costs the device, and if not, why not.
///
/// The rule is memory accounting's own (`SectionRole::admitted_to_budget`), applied to each side that
/// exists. A row is `Budget` only when every side it has is admitted; host metadata and unloaded
/// sections are named as such, and anything the evidence cannot settle is `Undecided`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionBudgetAdmission {
    /// Allocated and not host metadata on every side present: memory accounting charges it.
    Budget,
    /// Host metadata on every side present (symbol and string tables, debug, notes, attributes).
    HostMetadata,
    /// Not allocated and not host metadata on every side present (for example `.comment`).
    NotLoaded,
    /// A role word the Core does not recognize, or two sides that answer differently.
    Undecided,
}

impl SectionBudgetAdmission {
    fn of(side: &DiffSection) -> Self {
        match SectionRole::from_name(&side.role) {
            None => Self::Undecided,
            Some(role) if role.is_device_metadata() => Self::HostMetadata,
            Some(role) if role.admitted_to_budget(side.alloc) => Self::Budget,
            Some(_) => Self::NotLoaded,
        }
    }
}

impl SectionChange {
    /// See [`SectionBudgetAdmission`]. A section loaded in one build and not in the other has no single
    /// meaning for its delta, so it is `Undecided` rather than ranked either way.
    #[must_use]
    pub fn budget_admission(&self) -> SectionBudgetAdmission {
        match (&self.base, &self.target) {
            (Some(base), Some(target)) => {
                let (base, target) = (
                    SectionBudgetAdmission::of(base),
                    SectionBudgetAdmission::of(target),
                );
                if base == target {
                    base
                } else {
                    SectionBudgetAdmission::Undecided
                }
            }
            (Some(side), None) | (None, Some(side)) => SectionBudgetAdmission::of(side),
            (None, None) => SectionBudgetAdmission::Undecided,
        }
    }
}

/// What the two section rankings leave out, and why. The rows themselves stay in the full section
/// table; this is the note that says so, so a row missing from a ranking never reads as "it did not
/// happen".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SectionRankingExclusions {
    /// Grown or added host-metadata sections.
    pub host_metadata: usize,
    /// Grown or added sections that are not loaded and are not host metadata.
    pub not_loaded: usize,
    /// Grown or added sections whose admission the evidence cannot settle.
    pub undecided: usize,
    /// Added budget sections left out of the additions because their name repeats (unpaired).
    pub unpaired_additions: usize,
}

impl SectionRankingExclusions {
    #[must_use]
    pub const fn total(&self) -> usize {
        self.host_metadata + self.not_loaded + self.undecided + self.unpaired_additions
    }
}

/// A symbol row in the diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolChange {
    pub change: ChangeKind,
    /// The row's name: the symbol's name, or for a `Renamed` pair the name before `.lto_priv.N`.
    pub name: String,
    pub name_known: bool,
    pub ambiguous: bool,
    pub kind: String,
    /// The target side's binding for a pair, the present side's otherwise.
    pub binding: String,
    /// Each side's row. When fragments were folded (`base_fragments`, `target_fragments`), its size is the
    /// parent's plus the fragments'.
    pub base: Option<DiffSymbol>,
    pub target: Option<DiffSymbol>,
    pub size: ByteChange,
    pub differing_fields: Vec<String>,
    pub indeterminate_fields: Vec<String>,
    /// How the row was paired (ADR-0043 D2, Derived). `Clone` marks an unpaired clone; `None` an ordinary
    /// unpaired row.
    pub pairing: Option<SymbolPairing>,
    pub binding_change: BindingChange,
    /// Each side's own name, where that side is present.
    pub base_name: Option<String>,
    pub target_name: Option<String>,
    /// For a clone, the function it was cloned from.
    pub clone_of: Option<String>,
    /// Fragments (`.part.N`, `.cold`) folded into this row on each side, sorted.
    pub base_fragments: Vec<String>,
    pub target_fragments: Vec<String>,
    /// For a pair made across sides (ADR-0043 A1): the side, or sides, holding fragments but no parent.
    pub parent_absent: ParentAbsent,
}

/// Which side of a fragment pair holds no parent function (ADR-0043 A1). Absence is the fact; that the
/// parent was inlined is not claimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ParentAbsent {
    None,
    Base,
    Target,
    Both,
}

impl SymbolChange {
    /// The distinct fragments folded into this row on either side: one definition for every surface.
    #[must_use]
    pub fn fragment_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .base_fragments
            .iter()
            .chain(&self.target_fragments)
            .map(String::as_str)
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }
}

/// How a symbol row was paired (ADR-0043 D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SymbolPairing {
    /// Same name and kind; the binding may differ (`binding_change`).
    Exact,
    /// Same name once `.lto_priv.N` is removed from either side.
    Renamed,
    /// An unpaired `.isra.N` or `.constprop.N` copy of another function (`clone_of`).
    Clone,
    /// A pair whose size includes fragments folded on one side or both.
    WithFragments,
}

/// A binding that moved between the two builds, as LTO does to symbols it can see whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingChange {
    None,
    /// Global or weak in the base, local in the target.
    Localized,
    /// Local in the base, global or weak in the target.
    Globalized,
}

/// Bookkeeping symbols one side holds and the comparison leaves out (ADR-0043 D1, A2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BookkeepingCounts {
    pub mapping: usize,
    pub file: usize,
    pub section: usize,
    /// Symbols defined in one of the side's debug sections that D1 did not already count (A2): a `-g` LTO
    /// build's unnamed labels and `<file>.c.<hash>` anchors in `.debug_info`.
    pub debug: usize,
}

impl BookkeepingCounts {
    #[must_use]
    pub const fn total(&self) -> usize {
        self.mapping + self.file + self.section + self.debug
    }
}

/// What the symbol comparison covered and how its pairs were made (ADR-0043 D6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SymbolComparison {
    /// Every symbol-table row of each side, bookkeeping included.
    pub raw_total_base: usize,
    pub raw_total_target: usize,
    pub excluded_base: BookkeepingCounts,
    pub excluded_target: BookkeepingCounts,
    /// Pairs by how they were made, identical pairs included.
    pub exact: usize,
    pub renamed: usize,
    /// Unpaired clones.
    pub clone: usize,
    /// Pairs with fragments folded on either side.
    pub with_fragments: usize,
    pub localized: usize,
    pub globalized: usize,
}

/// How many bytes moved between functions, as a fact beside the per-function deltas (ADR-0043 D3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FunctionMovement {
    /// Known sizes of functions present only in the base.
    pub removed_bytes: u64,
    /// Removed functions whose size is unknown, left out of `removed_bytes`.
    pub removed_unknown: usize,
    /// The sum of positive deltas of paired functions.
    pub grown_bytes: u64,
    /// Paired functions whose size delta is unknown, left out of `grown_bytes`.
    pub changed_unknown: usize,
}

/// The two budget deltas, plus what caps their confidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryDiff {
    pub nonvolatile: ByteChange,
    pub runtime_ram: ByteChange,
    /// The weaker side decides: partial against exact is never presented as exact against exact.
    pub comparability: Comparability,
    /// Each side as it was recorded, state included, so the two floors stay visible.
    pub base: DiffSideMemory,
    pub target: DiffSideMemory,
    pub evidence_warning: Option<String>,
}

/// How many rows fell into each change kind, plus what could not be matched.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeCounts {
    pub sections_added: usize,
    pub sections_removed: usize,
    pub sections_changed: usize,
    pub sections_ambiguous: usize,
    pub symbols_added: usize,
    pub symbols_removed: usize,
    pub symbols_changed: usize,
    pub symbols_ambiguous: usize,
}

/// What was found identical. Kept as a count so "nothing changed" stays a measured claim.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnchangedCounts {
    pub sections: usize,
    pub symbols: usize,
}

/// A factual note a reader needs in order to interpret the tables correctly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffWarning {
    pub code: String,
    pub message: String,
}

/// The whole comparison of two persisted snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffResult {
    pub base_snapshot_id: String,
    pub target_snapshot_id: String,
    pub base_artifact: DiffArtifact,
    pub target_artifact: DiffArtifact,
    pub memory: MemoryDiff,
    pub section_changes: Vec<SectionChange>,
    pub symbol_changes: Vec<SymbolChange>,
    pub counts: ChangeCounts,
    pub unchanged: UnchangedCounts,
    pub attribution: ObjectAttribution,
    pub warnings: Vec<DiffWarning>,
    pub symbol_comparison: SymbolComparison,
    /// Each side's LTO evidence (ADR-0043 D3), `None` where the side carries none.
    pub lto_base: Option<crate::domain::lto::LtoEvidence>,
    pub lto_target: Option<crate::domain::lto::LtoEvidence>,
    pub function_movement: FunctionMovement,
    /// Each side's regions as the input carried them (ADR-0043 D5); `None` with
    /// [`REGIONS_NOT_STORED_REASON`].
    pub regions_base: Option<Vec<DiffRegion>>,
    pub regions_target: Option<Vec<DiffRegion>>,
}

impl DiffResult {
    /// Whether either side carries LTO evidence, so per-function deltas include inlining.
    #[must_use]
    pub const fn involves_lto(&self) -> bool {
        self.lto_base.is_some() || self.lto_target.is_some()
    }
}

/// The ways a comparison is refused rather than answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffError {
    /// Both sides name the same snapshot. There is no diff of a build against itself to show, and
    /// answering with empty tables would read as "nothing changed" instead of "nothing compared".
    SameSnapshot { snapshot_id: String },
}

impl DiffError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::SameSnapshot { .. } => "ERR-DIFF-5001",
        }
    }
}

/// The memory half of [`compare`], without its refusal of one snapshot on both sides.
///
/// `compare` refuses the same snapshot twice because a symbol and section comparison of a build with itself
/// is a mistake in a single run. In a multi-image Gate an untouched image (a bootloader, say) is ordinary,
/// and its growth is a fact: the same totals on both sides, with each side's own comparability (ADR-0045
/// D4, D10c-2). The calculation is the one `compare` runs, so the Gate still reads growth from one place.
#[must_use]
pub fn compare_memory(base: &DiffSnapshotInput, target: &DiffSnapshotInput) -> MemoryDiff {
    diff_memory(base, target)
}

/// Compare two persisted snapshots. Both inputs are shared: a diff never mutates a snapshot.
pub fn compare(
    base: &DiffSnapshotInput,
    target: &DiffSnapshotInput,
) -> Result<DiffResult, DiffError> {
    if base.snapshot_id == target.snapshot_id {
        return Err(DiffError::SameSnapshot {
            snapshot_id: base.snapshot_id.clone(),
        });
    }

    let (section_changes, sections_unchanged) = diff_sections(base, target);
    let (symbol_changes, symbols_unchanged, symbol_comparison) = symbol_match::diff_symbols_in(
        &base.symbols,
        &base.sections,
        &target.symbols,
        &target.sections,
    );
    let counts = count_changes(&section_changes, &symbol_changes);
    let lto_base = lto_of(base);
    let lto_target = lto_of(target);

    let memory = diff_memory(base, target);
    let mut warnings = build_warnings(&memory, &counts, &section_changes);
    if lto_base.is_some() || lto_target.is_some() {
        warnings.push(DiffWarning {
            code: "LTO".to_owned(),
            message: "at least one build was linked with link-time optimization, which moves bytes between functions (inlining): a per-function delta is not code growth, and attributing it per function needs DWARF".to_owned(),
        });
    }

    Ok(DiffResult {
        function_movement: function_movement(&symbol_changes),
        regions_base: base.regions.clone(),
        regions_target: target.regions.clone(),
        symbol_comparison,
        lto_base,
        lto_target,
        base_snapshot_id: base.snapshot_id.clone(),
        target_snapshot_id: target.snapshot_id.clone(),
        base_artifact: base.artifact.clone(),
        target_artifact: target.artifact.clone(),
        memory,
        section_changes,
        symbol_changes,
        counts,
        unchanged: UnchangedCounts {
            sections: sections_unchanged,
            symbols: symbols_unchanged,
        },
        attribution: ObjectAttribution::from_inputs(base, target),
        warnings,
    })
}

fn lto_of(side: &DiffSnapshotInput) -> Option<crate::domain::lto::LtoEvidence> {
    crate::domain::lto::LtoEvidence::detect(
        side.symbols
            .iter()
            .filter_map(|symbol| symbol.name.value().map(String::as_str)),
        side.attribution.as_ref(),
    )
}

fn function_movement(rows: &[SymbolChange]) -> FunctionMovement {
    let mut movement = FunctionMovement::default();
    for row in rows.iter().filter(|row| row.kind == "Function") {
        match row.change {
            ChangeKind::Removed => match row.size.base {
                Some(bytes) => {
                    movement.removed_bytes = movement.removed_bytes.saturating_add(bytes)
                }
                None => movement.removed_unknown += 1,
            },
            ChangeKind::Changed => match row.size.delta {
                Some(delta) if delta > 0 => {
                    movement.grown_bytes =
                        movement.grown_bytes.saturating_add(delta.unsigned_abs());
                }
                Some(_) => {}
                None => movement.changed_unknown += 1,
            },
            ChangeKind::Added => {}
        }
    }
    movement
}

fn build_warnings(
    memory: &MemoryDiff,
    counts: &ChangeCounts,
    sections: &[SectionChange],
) -> Vec<DiffWarning> {
    let mut warnings = Vec::new();

    if let Some(message) = &memory.evidence_warning {
        warnings.push(DiffWarning {
            code: "MAP-EVIDENCE".to_owned(),
            message: message.clone(),
        });
    }
    if counts.sections_ambiguous > 0 {
        let names = sections
            .iter()
            .filter(|row| row.ambiguous)
            .map(|row| row.key.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        warnings.push(DiffWarning {
            code: "SECTION-AMBIGUOUS".to_owned(),
            message: format!(
                "{} section row(s) repeat a name on one or both sides and were left unpaired rather than matched by position: {names}",
                counts.sections_ambiguous
            ),
        });
    }
    if counts.symbols_ambiguous > 0 {
        warnings.push(DiffWarning {
            code: "SYMBOL-AMBIGUOUS".to_owned(),
            message: format!(
                "{} symbol row(s) repeat a name, kind and binding combination, or a name before a rename, on one or both sides and were left unpaired; a row position is not an identity",
                counts.symbols_ambiguous
            ),
        });
    }
    if counts.sections_added
        + counts.sections_removed
        + counts.sections_changed
        + counts.symbols_added
        + counts.symbols_removed
        + counts.symbols_changed
        == 0
    {
        warnings.push(DiffWarning {
            code: "NO-CHANGES".to_owned(),
            message: "no section or symbol row differs between these two snapshots".to_owned(),
        });
    }
    warnings
}

fn count_changes(sections: &[SectionChange], symbols: &[SymbolChange]) -> ChangeCounts {
    let mut counts = ChangeCounts::default();
    for row in sections {
        match row.change {
            ChangeKind::Added => counts.sections_added += 1,
            ChangeKind::Removed => counts.sections_removed += 1,
            ChangeKind::Changed => counts.sections_changed += 1,
        }
        if row.ambiguous {
            counts.sections_ambiguous += 1;
        }
    }
    for row in symbols {
        match row.change {
            ChangeKind::Added => counts.symbols_added += 1,
            ChangeKind::Removed => counts.symbols_removed += 1,
            ChangeKind::Changed => counts.symbols_changed += 1,
        }
        if row.ambiguous {
            counts.symbols_ambiguous += 1;
        }
    }
    counts
}

/// A section's matching key. An unnamed section has none, because a match invented from a row
/// position is not a fact.
fn section_key(section: &DiffSection) -> Option<&str> {
    section.name.value().map(String::as_str)
}

fn diff_sections(
    base: &DiffSnapshotInput,
    target: &DiffSnapshotInput,
) -> (Vec<SectionChange>, usize) {
    let base_groups = group_by(&base.sections, section_key);
    let target_groups = group_by(&target.sections, section_key);

    let mut rows = Vec::new();
    let mut unchanged = 0_usize;

    for (name, base_rows) in &base_groups {
        let target_rows = target_groups.get(name).map_or(&[][..], Vec::as_slice);
        match (base_rows.len(), target_rows.len()) {
            (1, 1) => {
                let row = section_pair(&base_rows[0], &target_rows[0]);
                if row.differing_fields.is_empty() && row.indeterminate_fields.is_empty() {
                    unchanged += 1;
                } else {
                    rows.push(row);
                }
            }
            // One name, one row, only on the base side: that is a clean removal (§10), and calling
            // it ambiguous would tell the reader the name repeats when it does not.
            (1, 0) => rows.push(removed_section(&base_rows[0], false)),
            _ => {
                // ADR-0036 A2: a name can repeat because one linker region yields several sections of
                // different kinds (armlink's RW data and ZI parts of `RW_IRAM1`). When the name and the role
                // together are unique on each side, they identify a section as well as a unique name does.
                if let Some(paired) = pair_by_role(base_rows, target_rows) {
                    for row in paired {
                        match row {
                            RolePair::Both(base, target) => {
                                let row = section_pair(base, target);
                                if row.differing_fields.is_empty()
                                    && row.indeterminate_fields.is_empty()
                                {
                                    unchanged += 1;
                                } else {
                                    rows.push(row);
                                }
                            }
                            RolePair::BaseOnly(base) => rows.push(removed_section(base, false)),
                            RolePair::TargetOnly(target) => rows.push(added_section(target, false)),
                        }
                    }
                    continue;
                }
                for section in base_rows {
                    rows.push(removed_section(section, true));
                }
                for section in target_rows {
                    rows.push(added_section(section, true));
                }
            }
        }
    }

    for (name, target_rows) in &target_groups {
        if base_groups.contains_key(name) {
            continue;
        }
        for section in target_rows {
            rows.push(added_section(section, false));
        }
    }

    // Rows with no name cannot be matched at all. They are reported unpaired and marked ambiguous.
    for section in base.sections.iter().filter(|s| section_key(s).is_none()) {
        rows.push(removed_section(section, true));
    }
    for section in target.sections.iter().filter(|s| section_key(s).is_none()) {
        rows.push(added_section(section, true));
    }

    sort_sections(&mut rows);
    (rows, unchanged)
}

fn group_by<T, K>(rows: &[T], key: K) -> BTreeMap<String, Vec<T>>
where
    T: Clone,
    K: Fn(&T) -> Option<&str>,
{
    let mut groups: BTreeMap<String, Vec<T>> = BTreeMap::new();
    for row in rows {
        if let Some(name) = key(row) {
            groups.entry(name.to_owned()).or_default().push(row.clone());
        }
    }
    groups
}

fn section_pair(base: &DiffSection, target: &DiffSection) -> SectionChange {
    let (differing, indeterminate) = compare_section_fields(base, target);
    SectionChange {
        change: ChangeKind::Changed,
        key: base.name.value().cloned().unwrap_or_default(),
        name_known: true,
        ambiguous: false,
        base: Some(base.clone()),
        target: Some(target.clone()),
        file_size: ByteChange::between(
            Some(base.file_size),
            Some(target.file_size),
            Comparability::Exact,
        ),
        memory_size: match (base.memory_size.value(), target.memory_size.value()) {
            (Some(from), Some(to)) => {
                ByteChange::between(Some(*from), Some(*to), Comparability::Exact)
            }
            (from, to) => ByteChange::unknown(
                from.copied(),
                to.copied(),
                "at least one side records no runtime size for this section",
            ),
        },
        differing_fields: differing,
        indeterminate_fields: indeterminate,
    }
}

fn compare_section_fields(base: &DiffSection, target: &DiffSection) -> (Vec<String>, Vec<String>) {
    let mut differing = Vec::new();
    let mut indeterminate = Vec::new();

    if base.role != target.role {
        differing.push("role".to_owned());
    }
    compare_values(
        "virtual_address",
        base.virtual_address.value(),
        target.virtual_address.value(),
        &mut differing,
        &mut indeterminate,
    );
    compare_values(
        "load_address",
        base.load_address.value(),
        target.load_address.value(),
        &mut differing,
        &mut indeterminate,
    );
    compare_values(
        "file_offset",
        base.file_offset,
        target.file_offset,
        &mut differing,
        &mut indeterminate,
    );
    compare_values(
        "region",
        base.region.value(),
        target.region.value(),
        &mut differing,
        &mut indeterminate,
    );
    if base.alloc != target.alloc {
        differing.push("alloc".to_owned());
    }
    if base.write != target.write {
        differing.push("write".to_owned());
    }
    if base.execute != target.execute {
        differing.push("execute".to_owned());
    }
    if base.file_size != target.file_size {
        differing.push("file_size".to_owned());
    }
    compare_values(
        "memory_size",
        base.memory_size.value().copied(),
        target.memory_size.value().copied(),
        &mut differing,
        &mut indeterminate,
    );

    (differing, indeterminate)
}

/// Two optional values of the same field. Differing only when both are known; one side unknown is
/// missing evidence, not a change.
fn compare_values<T: PartialEq + Copy>(
    name: &str,
    base: Option<T>,
    target: Option<T>,
    differing: &mut Vec<String>,
    indeterminate: &mut Vec<String>,
) {
    match (base, target) {
        (Some(from), Some(to)) => {
            if from != to {
                differing.push(name.to_owned());
            }
        }
        (None, None) => {}
        _ => indeterminate.push(name.to_owned()),
    }
}

enum RolePair<'a> {
    Both(&'a DiffSection, &'a DiffSection),
    BaseOnly(&'a DiffSection),
    TargetOnly(&'a DiffSection),
}

/// Pair the rows of one repeated name by role, or `None` when a role repeats on either side: then the
/// evidence still cannot tell the rows apart, and they stay unpaired (ambiguous) as before.
fn pair_by_role<'a>(
    base: &'a [DiffSection],
    target: &'a [DiffSection],
) -> Option<Vec<RolePair<'a>>> {
    let unique = |rows: &'a [DiffSection]| -> Option<BTreeMap<&'a str, &'a DiffSection>> {
        let mut by_role = BTreeMap::new();
        for row in rows {
            if by_role.insert(row.role.as_str(), row).is_some() {
                return None;
            }
        }
        Some(by_role)
    };
    let (base, target) = (unique(base)?, unique(target)?);
    let mut out = Vec::new();
    for (role, base_row) in &base {
        match target.get(role) {
            Some(target_row) => out.push(RolePair::Both(base_row, target_row)),
            None => out.push(RolePair::BaseOnly(base_row)),
        }
    }
    for (role, target_row) in &target {
        if !base.contains_key(role) {
            out.push(RolePair::TargetOnly(target_row));
        }
    }
    Some(out)
}

fn added_section(section: &DiffSection, ambiguous: bool) -> SectionChange {
    unpaired_section(ChangeKind::Added, section, ambiguous)
}

fn removed_section(section: &DiffSection, ambiguous: bool) -> SectionChange {
    unpaired_section(ChangeKind::Removed, section, ambiguous)
}

fn unpaired_section(change: ChangeKind, section: &DiffSection, ambiguous: bool) -> SectionChange {
    let bytes = section.memory_size.value().copied();
    let size = match change {
        ChangeKind::Added => ByteChange::added(Some(section.file_size)),
        ChangeKind::Removed => ByteChange::removed(Some(section.file_size)),
        ChangeKind::Changed => ByteChange::between(None, None, Comparability::Unknown),
    };
    let memory_size = match change {
        ChangeKind::Added => ByteChange::added(bytes),
        ChangeKind::Removed => ByteChange::removed(bytes),
        ChangeKind::Changed => ByteChange::between(None, None, Comparability::Unknown),
    };
    SectionChange {
        change,
        key: section
            .name
            .value()
            .cloned()
            .unwrap_or_else(|| format!("unnamed section {}", section.index)),
        name_known: section.name.is_known(),
        ambiguous,
        file_size: size,
        memory_size,
        base: (change == ChangeKind::Removed).then(|| section.clone()),
        target: (change == ChangeKind::Added).then(|| section.clone()),
        differing_fields: Vec::new(),
        indeterminate_fields: Vec::new(),
    }
}

fn sort_sections(rows: &mut [SectionChange]) {
    // Total order: key, then change kind, then each side's row position. No hashmap iteration
    // order and no tie left to chance, so two runs of the same inputs produce equal output.
    rows.sort_by(|a, b| {
        a.key
            .cmp(&b.key)
            .then_with(|| a.change.cmp(&b.change))
            .then_with(|| row_index(&a.base).cmp(&row_index(&b.base)))
            .then_with(|| row_index(&a.target).cmp(&row_index(&b.target)))
    });
}

fn row_index(section: &Option<DiffSection>) -> i64 {
    section.as_ref().map_or(i64::MIN, |row| row.index)
}

fn diff_memory(base: &DiffSnapshotInput, target: &DiffSnapshotInput) -> MemoryDiff {
    let base_totals = DiffSideMemory::side(base);
    let target_totals = DiffSideMemory::side(target);

    let nonvolatile = budget_change(base_totals.nonvolatile, target_totals.nonvolatile);
    let runtime_ram = budget_change(base_totals.runtime_ram, target_totals.runtime_ram);

    let comparability = weakest_of(nonvolatile.comparability, runtime_ram.comparability);

    MemoryDiff {
        evidence_warning: evidence_warning(&base_totals.evidence, &target_totals.evidence),
        base: base_totals,
        target: target_totals,
        comparability,
        nonvolatile,
        runtime_ram,
    }
}

/// The degradation statement prompt §15 asks for: it names what is missing without ever claiming
/// a comparison is impossible when the numbers are actually there.
fn evidence_warning(base: &SideEvidence, target: &SideEvidence) -> Option<String> {
    if base.map_backed && target.map_backed {
        return None;
    }
    let missing = match (base.map_backed, target.map_backed) {
        (false, false) => "neither build has a stored linker MAP",
        (false, true) => "the base build has no stored linker MAP",
        (true, false) => "the target build has no stored linker MAP",
        (true, true) => "both builds have a stored MAP",
    };
    Some(format!(
        "memory change is based on weaker layout evidence for one or both snapshots: {missing}, so the weaker side is charged from ELF section address and flags rather than from a linker region table"
    ))
}

fn budget_change(base: DiffBudget, target: DiffBudget) -> ByteChange {
    let comparability = weakest_of(base.state.comparability(), target.state.comparability());
    if base.bytes.is_none() || target.bytes.is_none() {
        return ByteChange::unknown(base.bytes, target.bytes, budget_reason(base, target));
    }
    ByteChange::between(base.bytes, target.bytes, comparability)
}

/// The weaker side always decides the comparison: exact against partial is reported as partial,
/// and anything against unknown is unknown.
fn weakest_of(a: Comparability, b: Comparability) -> Comparability {
    if a.rank() >= b.rank() { a } else { b }
}

fn budget_reason(base: DiffBudget, target: DiffBudget) -> String {
    fn describe(budget: DiffBudget) -> String {
        match (budget.bytes, budget.state) {
            (None, _) => "stores no number".to_owned(),
            (Some(_), BudgetState::Unknown) => "is recorded as unknown".to_owned(),
            (Some(_), BudgetState::Partial) => "is a partially accounted total".to_owned(),
            (Some(_), BudgetState::Exact) => "is an exact total".to_owned(),
        }
    }
    format!(
        "the base budget {} and the target budget {}, so no delta is claimed",
        describe(base),
        describe(target)
    )
}

/// One entry in a ranked list: which row, and the number that put it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contributor {
    pub key: String,
    pub change: ChangeKind,
    pub delta: Option<i64>,
    pub bytes: Option<u64>,
}

impl DiffResult {
    /// Largest size growth among sections that cost the device (`SectionBudgetAdmission::Budget`) and
    /// exist on both sides. A row on one side only is not growth from zero; it belongs in
    /// `largest_added_sections`. The size compared is the section's size (`memory_size`): runtime size
    /// for RAM sections, image size for code and constants. It is not a Flash figure; the footprints
    /// answer that. Host metadata and unloaded sections are left out and counted by
    /// `section_ranking_exclusions` (NEXT-CORE-01).
    #[must_use]
    pub fn top_section_growth(&self, limit: usize) -> Vec<Contributor> {
        growth(
            self.budget_sections().filter_map(|row| {
                growth_entry(
                    &row.key,
                    row.change,
                    row.memory_size.delta,
                    row.target
                        .as_ref()
                        .and_then(|s| s.memory_size.value().copied()),
                )
            }),
            limit,
        )
    }

    fn budget_sections(&self) -> impl Iterator<Item = &SectionChange> {
        self.section_changes
            .iter()
            .filter(|row| row.budget_admission() == SectionBudgetAdmission::Budget)
    }

    /// The grown or added section rows the two section rankings leave out, by reason.
    #[must_use]
    pub fn section_ranking_exclusions(&self) -> SectionRankingExclusions {
        let mut out = SectionRankingExclusions::default();
        for row in &self.section_changes {
            let grew =
                row.change == ChangeKind::Changed && row.memory_size.delta.is_some_and(|d| d > 0);
            let added = row.change == ChangeKind::Added;
            if !grew && !added {
                continue;
            }
            match row.budget_admission() {
                SectionBudgetAdmission::Budget => {
                    if added && row.ambiguous {
                        out.unpaired_additions += 1;
                    }
                }
                SectionBudgetAdmission::HostMetadata => out.host_metadata += 1,
                SectionBudgetAdmission::NotLoaded => out.not_loaded += 1,
                SectionBudgetAdmission::Undecided => out.undecided += 1,
            }
        }
        out
    }

    #[must_use]
    pub fn top_symbol_growth(&self, limit: usize) -> Vec<Contributor> {
        growth(
            self.symbol_changes.iter().filter_map(|row| {
                growth_entry(
                    &row.name,
                    row.change,
                    row.size.delta,
                    row.target.as_ref().and_then(|s| s.size.value().copied()),
                )
            }),
            limit,
        )
    }

    /// Objects (`libraries == false`) or libraries whose Flash grew most, among those present on
    /// both sides. Empty when attribution is unavailable.
    #[must_use]
    pub fn top_object_growth(&self, libraries: bool, limit: usize) -> Vec<Contributor> {
        growth(
            self.object_rows(libraries).filter_map(|row| {
                growth_entry(
                    &row.key,
                    row.change,
                    row.nonvolatile.delta,
                    row.nonvolatile.target,
                )
            }),
            limit,
        )
    }

    /// Objects or libraries present only in the target build, by their Flash charge. A row left
    /// unpaired because its name repeats is not an addition the evidence supports, so it is not listed
    /// (final review S3-1); it stays in the full table with its note.
    #[must_use]
    pub fn largest_added_objects(&self, libraries: bool, limit: usize) -> Vec<Contributor> {
        additions(
            self.object_rows(libraries)
                .filter(|row| row.change == ChangeKind::Added && !row.ambiguous)
                .map(|row| Contributor {
                    key: row.key.clone(),
                    change: ChangeKind::Added,
                    delta: None,
                    bytes: row.nonvolatile.target,
                }),
            limit,
        )
    }

    fn object_rows(&self, libraries: bool) -> std::slice::Iter<'_, ObjectChange> {
        if libraries {
            self.attribution.libraries.iter()
        } else {
            self.attribution.objects.iter()
        }
    }

    /// Budget sections present only in the target, by size. A row left unpaired because its name
    /// repeats is not an addition the evidence supports, so it is not listed (as for objects); it
    /// stays in the full table with its note.
    #[must_use]
    pub fn largest_added_sections(&self, limit: usize) -> Vec<Contributor> {
        additions(
            self.budget_sections()
                .filter(|row| row.change == ChangeKind::Added && !row.ambiguous)
                .map(|row| Contributor {
                    key: row.key.clone(),
                    change: ChangeKind::Added,
                    delta: None,
                    bytes: row
                        .target
                        .as_ref()
                        .and_then(|s| s.memory_size.value().copied()),
                }),
            limit,
        )
    }

    /// Symbols present only in the target, by size. A row left unpaired because its key repeats (or its name
    /// before a rename does) is not an addition the evidence supports, so it is not listed, as for sections
    /// and objects; it stays in the full table with its note.
    #[must_use]
    pub fn largest_added_symbols(&self, limit: usize) -> Vec<Contributor> {
        additions(
            self.symbol_changes
                .iter()
                .filter(|row| row.change == ChangeKind::Added && !row.ambiguous)
                .map(|row| Contributor {
                    key: row.name.clone(),
                    change: ChangeKind::Added,
                    delta: None,
                    bytes: row.target.as_ref().and_then(|s| s.size.value().copied()),
                }),
            limit,
        )
    }
}

fn growth_entry(
    key: &str,
    change: ChangeKind,
    delta: Option<i64>,
    bytes: Option<u64>,
) -> Option<Contributor> {
    delta.filter(|delta| *delta > 0).map(|delta| Contributor {
        key: key.to_owned(),
        change,
        delta: Some(delta),
        bytes,
    })
}

fn growth<I>(entries: I, limit: usize) -> Vec<Contributor>
where
    I: Iterator<Item = Contributor>,
{
    let mut ranked: Vec<Contributor> = entries.collect();
    ranked.sort_by(|a, b| b.delta.cmp(&a.delta).then_with(|| a.key.cmp(&b.key)));
    ranked.truncate(limit);
    ranked
}

fn additions<I>(entries: I, limit: usize) -> Vec<Contributor>
where
    I: Iterator<Item = Contributor>,
{
    let mut ranked: Vec<Contributor> = entries.collect();
    ranked.sort_by(|a, b| by_size_desc(a.bytes, b.bytes).then_with(|| a.key.cmp(&b.key)));
    ranked.truncate(limit);
    ranked
}

/// Known sizes first, largest first; a row with no size is never treated as size zero.
fn by_size_desc(a: Option<u64>, b: Option<u64>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

mod symbol_match;

#[cfg(test)]
mod tests;
