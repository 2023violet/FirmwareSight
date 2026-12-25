//! Source files inside LTO partitions (ADR-0049).
//!
//! The linker MAP names partitions, not source files, so ADR-0043 D4 folds them into one row. The artifact
//! layer reads from DWARF which addresses each compile unit's code and variables occupy; this module splits
//! that one row over those units, by origin: a byte belongs to the file it was written in, also where it was
//! inlined into another file's function. The files and the remainder add up to the row by construction,
//! because both are cut from the same MAP rows. A missing input is a reason, never a 0.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::attribution::{
    AttributionSummary, Charge, LTO_PARTITIONS_KEY, ObjectContribution, charged, grouping_key,
    is_lto_partition,
};
use crate::domain::memory::MemoryFootprint;

/// Why a build whose MAP lists no partition has no split.
pub const NO_PARTITIONS: &str = "the linker MAP lists no LTO partition";
/// Why a build without a MAP has no split.
pub const NO_MAP: &str =
    "no linker MAP was given, so the addresses of the LTO partitions are unknown";
/// Why a build whose DWARF describes other code only has no split: linked with `-g`, but compiled without.
pub const NOTHING_NAMED: &str = "no byte of the LTO partitions could be assigned to a source file; \
     a file compiled without -g, and only linked with it, has no DWARF";

/// A compile unit as DWARF names it. Either part may be a path of the machine that built the image, so
/// neither reaches an output: [`split`] normalizes them first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUnit {
    pub name: String,
    pub comp_dir: Option<String>,
}

/// The addresses one function, inline site or variable occupies, and the unit that defines it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SourcePiece {
    pub begin: u64,
    pub end: u64,
    /// 0 for a function or a variable, 1 for code inlined into it, 2 for code inlined into that, and so on.
    /// The highest level at an address says where the byte was written.
    pub level: u32,
    /// Index into [`SourceRecords::units`]; `None` when DWARF names no defining file.
    pub unit: Option<usize>,
}

/// What a build's DWARF says about where its bytes were written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceRecords {
    pub units: Vec<SourceUnit>,
    pub pieces: Vec<SourcePiece>,
}

/// A build's source evidence, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceEvidence {
    Unavailable { reason: String },
    Available(SourceRecords),
}

impl SourceEvidence {
    #[must_use]
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable {
            reason: reason.into(),
        }
    }
}

/// Bytes charged to each budget. `None` is Unknown, as in [`Charge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceBytes {
    pub nonvolatile: Option<u64>,
    pub runtime_ram: Option<u64>,
}

impl SourceBytes {
    pub const ZERO: Self = Self {
        nonvolatile: Some(0),
        runtime_ram: Some(0),
    };

    fn add(&mut self, other: Self) {
        let sum = |a: Option<u64>, b: Option<u64>| a.zip(b).map(|(a, b)| a.saturating_add(b));
        self.nonvolatile = sum(self.nonvolatile, other.nonvolatile);
        self.runtime_ram = sum(self.runtime_ram, other.runtime_ram);
    }
}

/// One source file's share of the partitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Normalized (ADR-0049 D4): never a path of the machine that built the image.
    pub name: String,
    pub bytes: SourceBytes,
}

/// The partitions of one build, split. `files` and `unattributed` add up to `total`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceTable {
    /// Largest Flash first, then RAM, then by name; Unknown after every known figure.
    pub files: Vec<SourceFile>,
    /// Partition bytes no file is named for: padding, string literals, `switch` tables, data the
    /// compiler makes itself (C++ vtables), code without DWARF.
    pub unattributed: SourceBytes,
    /// The `LTO partitions` row of the object table.
    pub total: SourceBytes,
}

/// A build's partitions split by source file, or why they are not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceSplit {
    /// No partition is known, so there is nothing to split; the reason says how that is known.
    NoPartitions {
        reason: String,
    },
    /// The build has partitions and they cannot be split.
    Unavailable {
        reason: String,
    },
    Available(SourceTable),
}

impl SourceSplit {
    #[must_use]
    pub const fn has_partitions(&self) -> bool {
        !matches!(self, Self::NoPartitions { .. })
    }

    /// A build of which only the object summary is left (a stored base): its DWARF facts are gone.
    #[must_use]
    pub fn without_dwarf(attribution: Option<&AttributionSummary>, reason: &str) -> Self {
        match attribution {
            None => Self::NoPartitions {
                reason: NO_MAP.to_owned(),
            },
            Some(summary) if summary.lto_partitions == 0 => Self::NoPartitions {
                reason: NO_PARTITIONS.to_owned(),
            },
            Some(_) => Self::Unavailable {
                reason: reason.to_owned(),
            },
        }
    }
}

/// `bytes` of a row of `size` bytes that costs `charge`: a row is charged whole or not at all, and any other
/// charge says nothing about a part of it.
fn share(charge: Option<u64>, size: u64, bytes: u64) -> Option<u64> {
    match charge {
        Some(0) => Some(0),
        Some(whole) if whole == size => Some(bytes),
        _ => None,
    }
}

fn row_share(charge: Charge, size: u64, bytes: u64) -> SourceBytes {
    SourceBytes {
        nonvolatile: share(charge.nonvolatile, size, bytes),
        runtime_ram: share(charge.runtime_ram, size, bytes),
    }
}

/// Split the partition rows of a build over the files its DWARF names (ADR-0049 D1–D4).
///
/// `rows` are the build's MAP rows, or `None` without a MAP; `footprint` charges them, as in the object table.
#[must_use]
pub fn split(
    evidence: &SourceEvidence,
    rows: Option<&[ObjectContribution]>,
    footprint: Option<&MemoryFootprint>,
) -> SourceSplit {
    let Some(rows) = rows else {
        return SourceSplit::NoPartitions {
            reason: NO_MAP.to_owned(),
        };
    };
    // Not by the grouping key: an early-debug object goes under it too, and with `-flto-partition=none` a
    // build has those and no partition.
    if !rows
        .iter()
        .any(|row| row.archive.is_none() && is_lto_partition(&row.member))
    {
        return SourceSplit::NoPartitions {
            reason: NO_PARTITIONS.to_owned(),
        };
    }
    match evidence {
        SourceEvidence::Unavailable { reason } => SourceSplit::Unavailable {
            reason: reason.clone(),
        },
        SourceEvidence::Available(records) => {
            let table = split_rows(records, &charged(rows, footprint));
            if table.files.is_empty() && table.total != SourceBytes::ZERO {
                return SourceSplit::Unavailable {
                    reason: NOTHING_NAMED.to_owned(),
                };
            }
            SourceSplit::Available(table)
        }
    }
}

/// [`split`] once both inputs are there. A row that shares addresses with another row (an overlay) is not
/// split: DWARF gives addresses, and there they name two places.
fn split_rows(records: &SourceRecords, rows: &[(ObjectContribution, Charge)]) -> SourceTable {
    let paths: Vec<SourcePath> = records.units.iter().map(SourcePath::of).collect();
    let owned = innermost(&records.pieces, &paths);

    // Rows that cost nothing (the partitions' own debug sections) lie at address 0 and are not image bytes.
    let mut costing: Vec<&(ObjectContribution, Charge)> = rows
        .iter()
        .filter(|(row, charge)| {
            row.size > 0 && (charge.nonvolatile, charge.runtime_ram) != (Some(0), Some(0))
        })
        .collect();
    costing.sort_by_key(|(row, _)| (row.address, row.size, row.map_line));

    let mut by_path: BTreeMap<&SourcePath, SourceBytes> = BTreeMap::new();
    let mut unattributed = SourceBytes::ZERO;
    let mut total = SourceBytes::ZERO;
    let mut reached = 0;
    for (index, (row, charge)) in costing.iter().enumerate() {
        let end = row.address.saturating_add(row.size);
        let shared = row.address < reached
            || costing
                .get(index + 1)
                .is_some_and(|(next, _)| next.address < end);
        reached = reached.max(end);
        if grouping_key(row) != LTO_PARTITIONS_KEY {
            continue;
        }
        total.add(row_share(*charge, row.size, row.size));
        let mut named = 0;
        if !shared {
            let first = owned.partition_point(|piece| piece.1 <= row.address);
            for &(begin, stop, path) in owned[first..].iter().take_while(|piece| piece.0 < end) {
                let bytes = stop.min(end) - begin.max(row.address);
                named += bytes;
                by_path
                    .entry(&paths[path])
                    .or_insert(SourceBytes::ZERO)
                    .add(row_share(*charge, row.size, bytes));
            }
        }
        unattributed.add(row_share(*charge, row.size, row.size - named));
    }

    // Only files that hold a partition byte choose the common directory. Equal names are one row.
    let holding: Vec<&SourcePath> = by_path.keys().copied().collect();
    let mut by_name: BTreeMap<String, SourceBytes> = BTreeMap::new();
    for (name, bytes) in normalized(&holding).into_iter().zip(by_path.values()) {
        by_name.entry(name).or_insert(SourceBytes::ZERO).add(*bytes);
    }
    let mut files: Vec<SourceFile> = by_name
        .into_iter()
        .map(|(name, bytes)| SourceFile { name, bytes })
        .collect();
    // Stable, so equal figures keep the name order of the map.
    files.sort_by_key(|file| {
        let descending = |bytes: Option<u64>| (bytes.is_none(), std::cmp::Reverse(bytes));
        (
            descending(file.bytes.nonvolatile),
            descending(file.bytes.runtime_ram),
        )
    });
    SourceTable {
        files,
        unattributed,
        total,
    }
}

/// Cut overlapping pieces into sorted, disjoint `(begin, end, path)` runs, each owned by its innermost piece.
/// Where the innermost piece names no file, there is no run. Two pieces of one level and different files (one
/// function two units describe) go to the one whose path sorts first, so the answer does not depend on the
/// order of the DWARF.
fn innermost(pieces: &[SourcePiece], paths: &[SourcePath]) -> Vec<(u64, u64, usize)> {
    // The order of the paths, so the sweep compares numbers.
    let mut order: Vec<usize> = (0..paths.len()).collect();
    order.sort_by(|a, b| paths[*a].cmp(&paths[*b]).then(a.cmp(b)));
    let mut rank = vec![0; paths.len()];
    for (position, &path) in order.iter().enumerate() {
        rank[path] = position;
    }

    // Smallest first: highest level, then a named file before none, then the path order.
    type Claim = (std::cmp::Reverse<u32>, bool, usize, usize);
    let mut events: Vec<(u64, bool, Claim)> = Vec::with_capacity(pieces.len() * 2);
    for (index, piece) in pieces.iter().enumerate() {
        if piece.end <= piece.begin {
            continue;
        }
        let position = piece.unit.and_then(|unit| rank.get(unit).copied());
        let claim = (
            std::cmp::Reverse(piece.level),
            position.is_none(),
            position.unwrap_or(0),
            index,
        );
        events.push((piece.begin, true, claim));
        events.push((piece.end, false, claim));
    }
    events.sort_unstable();

    let mut open: BTreeSet<Claim> = BTreeSet::new();
    let mut runs: Vec<(u64, u64, usize)> = Vec::new();
    let mut from = 0;
    for (address, opens, claim) in events {
        if address > from
            && let Some(&(_, unnamed, position, _)) = open.first()
            && !unnamed
        {
            let path = order[position];
            match runs.last_mut() {
                Some(last) if last.1 == from && last.2 == path => last.1 = address,
                _ => runs.push((from, address, path)),
            }
        }
        from = address;
        if opens {
            open.insert(claim);
        } else {
            open.remove(&claim);
        }
    }
    runs
}

/// A source path as components, with `.` and `..` resolved by text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SourcePath {
    /// What the path starts from: `None` for a relative path, else `/`, a drive (`C:`) or `//server/share`.
    root: Option<String>,
    parts: Vec<String>,
}

/// How deep below its root a directory must lie to be cut from an absolute path (ADR-0033 D2): below
/// `C:/Users` or `/home` the next component is a person's name, and it must not be the first one kept.
const MIN_COMMON_DEPTH: usize = 2;

/// Directories whose children are named after people, wherever they are mounted: `/mnt/c/Users`, `/var/home`.
const USER_ROOTS: [&str; 3] = ["users", "home", "documents and settings"];
/// How many directories may lie above one. A deeper `home` is taken for a directory of the project.
const MAX_USER_ROOT_DEPTH: usize = 2;

impl SourcePath {
    fn parse(text: &str) -> Self {
        let text = text.replace('\\', "/");
        // The verbatim forms of Windows name the same places: `//?/C:/dir` and `//?/UNC/server/share/dir`.
        let text = match text.strip_prefix("//?/") {
            Some(rest) => match rest.split_at_checked(4) {
                Some((unc, share)) if unc.eq_ignore_ascii_case("UNC/") => format!("//{share}"),
                _ => rest.to_owned(),
            },
            None => text,
        };
        let bytes = text.as_bytes();
        let mut skip = 0;
        let root = if text.starts_with("//") {
            skip = 2;
            let share: Vec<&str> = text.split('/').filter(|part| !part.is_empty()).collect();
            Some(format!("//{}", share[..share.len().min(2)].join("/")))
        } else if text.starts_with('/') {
            Some("/".to_owned())
        } else if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
            skip = 1;
            // One drive, whichever case the tool that wrote the path used.
            Some(text[..2].to_ascii_uppercase())
        } else {
            None
        };
        let mut path = Self {
            root,
            parts: Vec::new(),
        };
        path.push(
            text.split('/')
                .filter(|part| !part.is_empty())
                .skip(skip)
                .map(str::to_owned),
        );
        path
    }

    fn push(&mut self, parts: impl IntoIterator<Item = String>) {
        for part in parts {
            match part.as_str() {
                "" | "." => {}
                ".." => {
                    if self.parts.last().is_some_and(|last| last != "..") {
                        self.parts.pop();
                    } else if self.root.is_none() {
                        self.parts.push(part);
                    }
                }
                _ => self.parts.push(part),
            }
        }
    }

    /// A unit's name, joined with the directory it was compiled in when the name is relative.
    fn of(unit: &SourceUnit) -> Self {
        let name = Self::parse(&unit.name);
        match &unit.comp_dir {
            Some(dir) if name.root.is_none() => {
                let mut path = Self::parse(dir);
                path.push(name.parts);
                path
            }
            _ => name,
        }
    }

    /// Whether the path starts outside the directory the file was compiled in.
    fn leaves_the_build(&self) -> bool {
        self.root.is_some() || self.parts.first().is_some_and(|part| part == "..")
    }

    /// Whether the name left after cutting `common` directories still holds the directory of a user.
    fn shows_user(&self, common: usize) -> bool {
        if !self.leaves_the_build() {
            return false;
        }
        let climbs = self.parts.iter().take_while(|part| *part == "..").count();
        let directory = &self.directory()[climbs.min(self.directory().len())..];
        directory
            .iter()
            .position(|part| {
                USER_ROOTS
                    .iter()
                    .any(|root| part.eq_ignore_ascii_case(root))
            })
            .is_some_and(|at| {
                at <= MAX_USER_ROOT_DEPTH && at + 1 < directory.len() && common <= climbs + at + 1
            })
    }

    fn directory(&self) -> &[String] {
        &self.parts[..self.parts.len().saturating_sub(1)]
    }

    fn file_name(&self) -> String {
        self.parts
            .last()
            .filter(|part| *part != "..")
            .cloned()
            .unwrap_or_else(|| "(unnamed)".to_owned())
    }
}

/// The names of `paths`, in their order (ADR-0049 D4): the longest directory they all share is removed, and
/// what is still absolute, or still climbs out with `..`, is cut to its file name. If one of them would still
/// show a user's directory, all of those are.
fn normalized(paths: &[&SourcePath]) -> Vec<String> {
    let mut common: &[String] = paths.first().map_or(&[], |path| path.directory());
    // On a drive, `C:/Work` and `c:/work` are one directory.
    let drive = |path: &SourcePath| path.root.as_ref().is_some_and(|root| root.ends_with(':'));
    for path in paths {
        let shared = if path.root == paths[0].root {
            common
                .iter()
                .zip(path.directory())
                .take_while(|(a, b)| a == b || (drive(path) && a.eq_ignore_ascii_case(b)))
                .count()
        } else {
            0
        };
        common = &common[..shared];
    }
    let shows_user = paths.iter().any(|path| path.shows_user(common.len()));
    paths
        .iter()
        .map(|path| {
            if (shows_user && path.leaves_the_build())
                || (path.root.is_some() && common.len() < MIN_COMMON_DEPTH)
            {
                return path.file_name();
            }
            let rest = &path.parts[common.len()..];
            // `:` is no part of a source file's name here; a tool that writes it writes a location.
            if rest.is_empty() || rest.iter().any(|part| part == ".." || part.contains(':')) {
                return path.file_name();
            }
            rest.join("/")
        })
        .collect()
}

/// One file of a comparison. A side is `None` when its DWARF names no partition byte for the file, which is
/// not a size of 0 (ADR-0033 D8): the file may be gone, or compiled without `-g` there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceChange {
    pub name: String,
    pub base: Option<SourceBytes>,
    pub target: Option<SourceBytes>,
}

fn change(base: Option<u64>, target: Option<u64>) -> Option<i64> {
    let (base, target) = (base?, target?);
    i64::try_from(i128::from(target) - i128::from(base)).ok()
}

impl SourceChange {
    /// The Flash change; `None` when a side's figure is Unknown. A file that appears or disappears changed
    /// by all of its bytes.
    #[must_use]
    pub fn nonvolatile_delta(&self) -> Option<i64> {
        let side = |side: Option<SourceBytes>| side.unwrap_or(SourceBytes::ZERO).nonvolatile;
        change(side(self.base), side(self.target))
    }

    #[must_use]
    pub fn runtime_ram_delta(&self) -> Option<i64> {
        let side = |side: Option<SourceBytes>| side.unwrap_or(SourceBytes::ZERO).runtime_ram;
        change(side(self.base), side(self.target))
    }

    fn unchanged(&self) -> bool {
        self.nonvolatile_delta() == Some(0) && self.runtime_ram_delta() == Some(0)
    }
}

/// Two builds' partitions compared by source file (ADR-0049 D5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceDiff {
    pub base: SourceSplit,
    pub target: SourceSplit,
    /// Every file whose bytes changed, largest change first. Empty unless both sides are split. With the
    /// change of the remainder they add up to the change of the `LTO partitions` row.
    pub files: Vec<SourceChange>,
    /// Files on both sides with the same bytes.
    pub unchanged_files: usize,
}

impl SourceDiff {
    /// Whether either side has partitions. With neither, a report has nothing to show.
    #[must_use]
    pub const fn any_partitions(&self) -> bool {
        self.base.has_partitions() || self.target.has_partitions()
    }
}

/// Compare two splits by file name.
#[must_use]
pub fn compare(base: SourceSplit, target: SourceSplit) -> SourceDiff {
    let mut files = Vec::new();
    let mut unchanged_files = 0;
    if let (SourceSplit::Available(from), SourceSplit::Available(to)) = (&base, &target) {
        let mut by_name: BTreeMap<&str, (Option<SourceBytes>, Option<SourceBytes>)> =
            BTreeMap::new();
        for file in &from.files {
            by_name.entry(&file.name).or_default().0 = Some(file.bytes);
        }
        for file in &to.files {
            by_name.entry(&file.name).or_default().1 = Some(file.bytes);
        }
        for (name, (base, target)) in by_name {
            let change = SourceChange {
                name: name.to_owned(),
                base,
                target,
            };
            if change.unchanged() {
                unchanged_files += 1;
            } else {
                files.push(change);
            }
        }
        // Stable, so equal changes keep the name order. An Unknown change comes last: its size is not known.
        files.sort_by_key(|file| {
            let sizes = file.nonvolatile_delta().zip(file.runtime_ram_delta());
            (
                sizes.is_none(),
                std::cmp::Reverse(sizes.map(|(flash, ram)| {
                    u128::from(flash.unsigned_abs()) + u128::from(ram.unsigned_abs())
                })),
            )
        });
    }
    SourceDiff {
        base,
        target,
        files,
        unchanged_files,
    }
}

#[cfg(test)]
mod tests;
