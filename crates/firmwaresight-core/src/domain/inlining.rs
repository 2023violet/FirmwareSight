//! Inline attribution from DWARF (ADR-0046 P3, slice D11-1).
//!
//! The artifact layer reads `DW_TAG_inlined_subroutine` records and hands Core plain facts: address ranges
//! and names. Core splits each function symbol's bytes into its own code and the code inlined into it, and
//! splits a comparison's per-function change the same way. Missing DWARF is a capability, never a 0
//! (ADR-0046 P2): a side without it has no split at all, and a function no DWARF covers is unattributed,
//! not "all its own code".

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::diff::{DiffResult, SymbolChange};
use crate::domain::symbol::{Symbol, SymbolKind};

/// The most functions a comparison lists. The rest are counted, so a list cut short says so.
pub const MAX_LISTED_FUNCTIONS: usize = 20;
/// The most inlined functions listed per function.
pub const MAX_LISTED_ORIGINS: usize = 8;

/// One outermost inline site that left code: the function inlined and the addresses its code occupies.
/// Nested sites are part of their outermost site's bytes, so bytes are never counted twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSite {
    pub origin: String,
    /// Half-open `[begin, end)` ranges, with the Thumb bit cleared.
    pub ranges: Vec<(u64, u64)>,
}

/// What a build's DWARF says about inlining.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineRecords {
    /// The address ranges of every concrete function DWARF describes. A function symbol whose start lies
    /// in none of them is unattributed.
    pub subprograms: Vec<(u64, u64)>,
    pub sites: Vec<InlineSite>,
    /// Inline records with no address range: calls inlined away to nothing. They are not 0-byte sites.
    pub sites_without_code: u64,
    /// Inline records whose origin could not be named. Their bytes are attributed to no function.
    pub unresolved_origins: u64,
}

/// A build's inline evidence, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineEvidence {
    Unavailable { reason: String },
    Available(InlineRecords),
}

impl InlineEvidence {
    #[must_use]
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable {
            reason: reason.into(),
        }
    }
}

/// The bytes of one inlined function inside one function symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginBytes {
    pub origin: String,
    pub bytes: u64,
    pub sites: u64,
}

/// One function symbol's bytes, split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionSplit {
    pub name: String,
    pub address: u64,
    pub size: u64,
    /// The bytes not inside an inline site.
    pub own: u64,
    pub inlined: u64,
    /// Largest first, then by name.
    pub origins: Vec<OriginBytes>,
}

/// A build's function symbols split by DWARF, or why they cannot be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineAttribution {
    Unavailable {
        reason: String,
    },
    Available {
        /// Every function symbol DWARF covers, by address.
        functions: Vec<FunctionSplit>,
        /// Function symbols whose start no DWARF function covers, and their bytes.
        unattributed_functions: u64,
        unattributed_bytes: u64,
        /// Every function symbol's bytes, covered or not.
        function_bytes: u64,
        sites_without_code: u64,
        unresolved_origins: u64,
        /// Names held by more than one function symbol, covered or not, sorted. A comparison row with such
        /// a name is not split: which symbol it is is not known.
        shared_names: Vec<String>,
    },
}

impl InlineAttribution {
    #[must_use]
    pub const fn is_available(&self) -> bool {
        matches!(self, Self::Available { .. })
    }

    /// The bytes inlined into covered functions, or `None` when there is no DWARF.
    #[must_use]
    pub fn inlined_bytes(&self) -> Option<u64> {
        match self {
            Self::Unavailable { .. } => None,
            Self::Available { functions, .. } => Some(functions.iter().map(|f| f.inlined).sum()),
        }
    }
}

fn overlap(a: (u64, u64), b: (u64, u64)) -> u64 {
    a.1.min(b.1).saturating_sub(a.0.max(b.0))
}

/// One origin's clipped code inside one symbol, and the sites it came from.
type OriginParts = (Vec<(u64, u64)>, BTreeSet<usize>);

/// The total length of a set of half-open intervals, each byte counted once.
fn union_length(mut intervals: Vec<(u64, u64)>) -> u64 {
    intervals.sort_unstable();
    let mut total = 0;
    let mut current: Option<(u64, u64)> = None;
    for (begin, end) in intervals {
        match current {
            Some((lo, hi)) if begin <= hi => current = Some((lo, hi.max(end))),
            Some((lo, hi)) => {
                total += hi - lo;
                current = Some((begin, end));
            }
            None => current = Some((begin, end)),
        }
    }
    total + current.map_or(0, |(lo, hi)| hi - lo)
}

/// Overlapping intervals merged, sorted by start: a function described twice is one range.
fn merged(intervals: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut sorted = intervals.to_vec();
    sorted.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(sorted.len());
    for (begin, end) in sorted {
        match out.last_mut() {
            Some(last) if begin <= last.1 => last.1 = last.1.max(end),
            _ => out.push((begin, end)),
        }
    }
    out
}

/// Split every function symbol of a build (ADR-0046 P3, D11-1).
///
/// A symbol is covered when its start lies in a DWARF function's range. Its inlined bytes are the parts of
/// outermost inline sites inside the symbol's own extent, so a site split between a function and its
/// `.part`/`.cold` fragment counts in each where its code is. Every byte is counted once: a site described
/// twice (by two units, say) does not double it.
#[must_use]
pub fn attribute(evidence: &InlineEvidence, symbols: &[Symbol]) -> InlineAttribution {
    let records = match evidence {
        InlineEvidence::Unavailable { reason } => {
            return InlineAttribution::Unavailable {
                reason: reason.clone(),
            };
        }
        InlineEvidence::Available(records) => records,
    };
    let subprograms = merged(&records.subprograms);
    // Every site range with its site, by start. A range that starts more than `longest` bytes before a
    // symbol cannot reach it, so each symbol looks at a window, not at every site.
    let mut ranges: Vec<(u64, u64, usize)> = records
        .sites
        .iter()
        .enumerate()
        .flat_map(|(index, site)| site.ranges.iter().map(move |&(b, e)| (b, e, index)))
        .filter(|(begin, end, _)| end > begin)
        .collect();
    ranges.sort_unstable();
    let longest = ranges.iter().map(|(b, e, _)| e - b).max().unwrap_or(0);

    let mut functions = Vec::new();
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut unattributed_functions, mut unattributed_bytes, mut function_bytes) = (0, 0, 0);
    for symbol in symbols {
        if symbol.kind != SymbolKind::Function {
            continue;
        }
        let (Some(name), Some(address), Some(size)) = (
            symbol.name.value(),
            symbol.address.value(),
            symbol.size.value(),
        ) else {
            continue;
        };
        if *size == 0 {
            continue;
        }
        *names.entry(name.as_str()).or_default() += 1;
        let start = address & !1;
        let extent = (start, start.saturating_add(*size));
        function_bytes += size;
        let at = subprograms.partition_point(|&(begin, _)| begin <= start);
        let covered = at > 0 && start < subprograms[at - 1].1;
        if !covered {
            unattributed_functions += 1;
            unattributed_bytes += size;
            continue;
        }
        let first = ranges.partition_point(|&(begin, _, _)| begin.saturating_add(longest) <= start);
        let mut inside: Vec<(u64, u64)> = Vec::new();
        let mut by_origin: BTreeMap<&str, OriginParts> = BTreeMap::new();
        for &(begin, end, index) in ranges[first..].iter().take_while(|(b, _, _)| *b < extent.1) {
            if overlap((begin, end), extent) == 0 {
                continue;
            }
            let clipped = (begin.max(extent.0), end.min(extent.1));
            inside.push(clipped);
            let entry = by_origin
                .entry(records.sites[index].origin.as_str())
                .or_default();
            entry.0.push(clipped);
            entry.1.insert(index);
        }
        let mut origins: Vec<OriginBytes> = by_origin
            .into_iter()
            .map(|(origin, (intervals, sites))| OriginBytes {
                origin: origin.to_owned(),
                bytes: union_length(intervals),
                sites: sites.len() as u64,
            })
            .collect();
        origins.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.origin.cmp(&b.origin)));
        let inlined = union_length(inside);
        functions.push(FunctionSplit {
            name: name.clone(),
            address: start,
            size: *size,
            own: size - inlined,
            inlined,
            origins,
        });
    }
    functions.sort_by(|a, b| a.address.cmp(&b.address).then_with(|| a.name.cmp(&b.name)));
    let shared_names = names
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(name, _)| name.to_owned())
        .collect();
    InlineAttribution::Available {
        functions,
        unattributed_functions,
        unattributed_bytes,
        function_bytes,
        sites_without_code: records.sites_without_code,
        unresolved_origins: records.unresolved_origins,
        shared_names,
    }
}

/// One side of a compared function, split. `None` in a [`FunctionInlineChange`] means the side has no
/// DWARF, the function is absent there, or DWARF does not cover it: unknown, never 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideSplit {
    pub size: u64,
    pub own: u64,
    pub inlined: u64,
}

/// One inlined function's bytes on each side of a compared function. `None` where the side is not split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginChange {
    pub origin: String,
    pub base: Option<u64>,
    pub target: Option<u64>,
}

/// One changed function, split on each side that can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionInlineChange {
    pub name: String,
    /// The comparison's own size change for this row, known from the symbol table even where a side is
    /// not split. `None` where the comparison does not know it.
    pub size_delta: Option<i64>,
    pub base: Option<SideSplit>,
    pub target: Option<SideSplit>,
    /// Largest change first, at most [`MAX_LISTED_ORIGINS`].
    pub origins: Vec<OriginChange>,
    /// Origins left out of `origins`.
    pub omitted_origins: usize,
}

/// Whether one side of a comparison can be split, and why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideState {
    Available,
    Unavailable { reason: String },
}

/// A comparison's per-function changes split into own code and inlined code (ADR-0046 P3, D11-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineDiff {
    pub base: SideState,
    pub target: SideState,
    /// Largest inlined change first, at most [`MAX_LISTED_FUNCTIONS`].
    pub functions: Vec<FunctionInlineChange>,
    /// Changed functions with a split on some side that were left out of `functions`.
    pub omitted_functions: usize,
}

impl InlineDiff {
    /// Whether either side has DWARF. With neither, a report has nothing to show.
    #[must_use]
    pub fn any_available(&self) -> bool {
        self.base == SideState::Available || self.target == SideState::Available
    }
}

fn state(attribution: &InlineAttribution) -> SideState {
    match attribution {
        InlineAttribution::Available { .. } => SideState::Available,
        InlineAttribution::Unavailable { reason } => SideState::Unavailable {
            reason: reason.clone(),
        },
    }
}

/// One side's covered functions by name, built once per comparison. `None` when the side has no DWARF.
struct NameIndex<'a> {
    by_name: BTreeMap<&'a str, &'a FunctionSplit>,
    /// Names no row can be split by: held by more than one function symbol.
    shared: &'a [String],
}

fn name_index(attribution: &InlineAttribution) -> Option<NameIndex<'_>> {
    let InlineAttribution::Available {
        functions,
        shared_names,
        ..
    } = attribution
    else {
        return None;
    };
    Some(NameIndex {
        by_name: functions.iter().map(|f| (f.name.as_str(), f)).collect(),
        shared: shared_names,
    })
}

/// One side of a comparison row, split: the row's own name plus its folded fragments. `None` when the row
/// is absent on this side, any of its symbols is not covered, or a name is shared by two symbols.
fn side_split(
    index: Option<&NameIndex<'_>>,
    name: Option<&String>,
    fragments: &[String],
) -> Option<(SideSplit, BTreeMap<String, u64>)> {
    let index = index?;
    let name = name?;
    let mut split = SideSplit {
        size: 0,
        own: 0,
        inlined: 0,
    };
    let mut origins: BTreeMap<String, u64> = BTreeMap::new();
    for part in std::iter::once(name).chain(fragments) {
        if index.shared.binary_search(part).is_ok() {
            return None;
        }
        let function = index.by_name.get(part.as_str())?;
        split.size += function.size;
        split.own += function.own;
        split.inlined += function.inlined;
        for origin in &function.origins {
            *origins.entry(origin.origin.clone()).or_default() += origin.bytes;
        }
    }
    Some((split, origins))
}

fn magnitude(change: &FunctionInlineChange) -> (u64, u64) {
    let inlined = |side: &Option<SideSplit>| side.as_ref().map_or(0, |s| s.inlined);
    let size = |side: &Option<SideSplit>| side.as_ref().map_or(0, |s| s.size);
    (
        inlined(&change.base).abs_diff(inlined(&change.target)),
        size(&change.base).abs_diff(size(&change.target)),
    )
}

/// Split a comparison's changed functions (ADR-0046 P3, D11-1). Rows are taken from Core's own pairing, so a
/// renamed or fragment-folded function is split as the one row the comparison shows. Ambiguous rows are
/// left out: which symbol they are is not known.
#[must_use]
pub fn compare(
    base: &InlineAttribution,
    target: &InlineAttribution,
    result: &DiffResult,
) -> InlineDiff {
    compare_changes(base, target, &result.symbol_changes)
}

/// [`compare`] over a comparison's symbol rows.
#[must_use]
pub fn compare_changes(
    base: &InlineAttribution,
    target: &InlineAttribution,
    changes: &[SymbolChange],
) -> InlineDiff {
    let (base_index, target_index) = (name_index(base), name_index(target));
    let mut functions: Vec<FunctionInlineChange> = changes
        .iter()
        .filter(|change| change.kind == "Function" && !change.ambiguous)
        .filter_map(|change| row(base_index.as_ref(), target_index.as_ref(), change))
        .collect();
    functions.sort_by(|a, b| {
        magnitude(b)
            .cmp(&magnitude(a))
            .then_with(|| a.name.cmp(&b.name))
    });
    let omitted_functions = functions.len().saturating_sub(MAX_LISTED_FUNCTIONS);
    functions.truncate(MAX_LISTED_FUNCTIONS);
    InlineDiff {
        base: state(base),
        target: state(target),
        functions,
        omitted_functions,
    }
}

fn row(
    base: Option<&NameIndex<'_>>,
    target: Option<&NameIndex<'_>>,
    change: &SymbolChange,
) -> Option<FunctionInlineChange> {
    let base_side = side_split(base, change.base_name.as_ref(), &change.base_fragments);
    let target_side = side_split(
        target,
        change.target_name.as_ref(),
        &change.target_fragments,
    );
    let has_inlined = |side: &Option<(SideSplit, BTreeMap<String, u64>)>| {
        side.as_ref().is_some_and(|(split, _)| split.inlined > 0)
    };
    if !has_inlined(&base_side) && !has_inlined(&target_side) {
        return None;
    }
    let mut names: Vec<&String> = base_side
        .iter()
        .chain(target_side.iter())
        .flat_map(|(_, origins)| origins.keys())
        .collect();
    names.sort_unstable();
    names.dedup();
    // A side that is split and lacks an origin holds 0 bytes of it: DWARF covers the function and records
    // no such site. A side that is not split is unknown.
    let bytes = |side: &Option<(SideSplit, BTreeMap<String, u64>)>, name: &str| {
        side.as_ref()
            .map(|(_, origins)| origins.get(name).copied().unwrap_or(0))
    };
    let mut origins: Vec<OriginChange> = names
        .into_iter()
        .map(|name| OriginChange {
            origin: name.clone(),
            base: bytes(&base_side, name),
            target: bytes(&target_side, name),
        })
        .collect();
    origins.sort_by(|a, b| {
        let delta = |o: &OriginChange| o.base.unwrap_or(0).abs_diff(o.target.unwrap_or(0));
        delta(b)
            .cmp(&delta(a))
            .then_with(|| a.origin.cmp(&b.origin))
    });
    let omitted_origins = origins.len().saturating_sub(MAX_LISTED_ORIGINS);
    origins.truncate(MAX_LISTED_ORIGINS);
    Some(FunctionInlineChange {
        name: change.name.clone(),
        size_delta: change.size.delta,
        base: base_side.map(|(split, _)| split),
        target: target_side.map(|(split, _)| split),
        origins,
        omitted_origins,
    })
}

#[cfg(test)]
mod tests;
