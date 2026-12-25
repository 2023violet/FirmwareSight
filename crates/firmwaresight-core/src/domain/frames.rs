//! Per-function frame size from DWARF call frame information, checked against GCC's `.su` files, and a
//! frame comparison between two builds (ADR-0046 P3, slice D11-3).
//!
//! The artifact layer reads each frame description entry (FDE) of `.debug_frame` and hands Core plain facts:
//! the code range it covers and the largest offset of the canonical frame address (CFA) from the stack
//! pointer, or that the CFA is given as an expression. Core joins them to the function symbols, checks them
//! against `.su` rows where the user gives them, and compares two builds.
//!
//! A frame size is the static frame: what the function's prologue reserves, saved registers included.
//! Frames are per function and never added up: a worst-case stack depth needs the call graph, which is
//! outside FirmwareSight's boundary (ADR-0046 P3). Missing call frame information is a capability, never a
//! 0 (ADR-0046 P2): a function without an FDE has an unknown frame.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::diff::SymbolChange;
use crate::domain::inlining::SideState;
use crate::domain::symbol::{Symbol, SymbolBinding, SymbolKind};

/// The most functions a comparison lists. The rest are counted.
pub const MAX_LISTED_FUNCTIONS: usize = 30;
/// The most `.su` disagreements listed. The rest are counted.
pub const MAX_LISTED_MISMATCHES: usize = 30;

/// What one FDE says about the frame of the code it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FdeFrame {
    /// The largest CFA offset from the stack pointer, in bytes.
    Bytes(u64),
    /// Some row gives the CFA as a DWARF expression, or the FDE has no row: the frame size is unknown.
    Unknown,
}

/// One FDE, with its code range's bit 0 cleared (Thumb).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FdeRecord {
    pub start: u64,
    pub end: u64,
    pub frame: FdeFrame,
    /// The CFA moved from the stack pointer to another register (a frame pointer). The size is what was
    /// reserved before that; GCC sets a frame pointer after its prologue reserves the frame.
    pub frame_pointer: bool,
}

/// What a build's call frame information says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameRecords {
    /// FDEs whose code lies in the image's code sections.
    pub fdes: Vec<FdeRecord>,
    /// FDEs left pointing outside every code section: the linker discarded their function.
    pub outside_code: u64,
    /// FDEs that start at address 0 inside a code section. The linker leaves a discarded function's FDE
    /// there, so none of them is taken for the frame of a function at 0.
    pub at_zero: u64,
}

/// A build's frame evidence, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameEvidence {
    Unavailable { reason: String },
    Available(FrameRecords),
}

impl FrameEvidence {
    #[must_use]
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable {
            reason: reason.into(),
        }
    }
}

/// GCC's qualifier on a `.su` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SuQualifier {
    /// The frame is fixed.
    Static,
    /// The function also grows its frame at run time (`alloca`, a variable-length array).
    Dynamic,
    /// As `Dynamic`, with a bound GCC could prove; the number includes it.
    DynamicBounded,
}

impl SuQualifier {
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Dynamic => "dynamic",
            Self::DynamicBounded => "dynamic,bounded",
        }
    }
}

/// One row of a `.su` file: the function's name and GCC's frame size. The source path GCC writes in front
/// of the name is not kept (ADR-0046 P4).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SuRow {
    pub function: String,
    pub bytes: u64,
    pub qualifier: SuQualifier,
}

/// One function's frame, as far as the call frame information says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    Bytes(u64),
    /// The CFA is given as an expression, or the FDE has no row.
    Unknown,
    /// No FDE starts where the function starts: assembly without CFI, or a library built without it. Also a
    /// function at address 0, where an FDE may be a discarded function's.
    NoFde,
}

impl Frame {
    #[must_use]
    pub const fn bytes(self) -> Option<u64> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            Self::Unknown | Self::NoFde => None,
        }
    }
}

/// The `.su` row joined to a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuEntry {
    pub bytes: u64,
    pub qualifier: SuQualifier,
}

/// One function: every function symbol at one address, under one name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionFrame {
    /// A non-weak name first, then the first by name.
    pub name: String,
    /// The other function symbols at the same address (weak aliases, typically interrupt handlers).
    pub aliases: Vec<String>,
    /// Bit 0 cleared.
    pub address: u64,
    pub frame: Frame,
    pub frame_pointer: bool,
    /// `None` when no `.su` was given, or no single row names this function.
    pub su: Option<SuEntry>,
}

/// A function whose frame and `.su` row disagree. Reported, not resolved (ADR-0046 P3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuMismatch {
    pub name: String,
    pub su: SuEntry,
    pub frame: u64,
}

/// How the `.su` rows met the call frame information.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuCheck {
    pub rows: usize,
    /// Rows joined to a function whose frame is known.
    pub compared: usize,
    pub agree: usize,
    /// Largest difference first, at most [`MAX_LISTED_MISMATCHES`].
    pub mismatches: Vec<SuMismatch>,
    pub omitted_mismatches: usize,
    /// Rows joined to a function whose frame is unknown: they give its only frame size.
    pub su_only: usize,
    /// Rows naming no function symbol of the image: inlined everywhere, removed by the linker, or a C++
    /// name GCC prints differently from the symbol.
    pub not_in_image: usize,
    /// Rows whose name two rows or two functions share (a `static` function in two files): not joined.
    pub ambiguous: usize,
    /// Joined rows GCC marks `dynamic`: the frame grows at run time beyond the static size.
    pub dynamic: usize,
}

/// A build's frames, or why there are none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frames {
    Unavailable {
        reason: String,
    },
    Available {
        /// Every function: largest known frame first, then by name; unknown frames last.
        functions: Vec<FunctionFrame>,
        /// FDEs that start at no function symbol: code without a symbol, or a symbol without a type.
        unmatched_fdes: u64,
        /// FDEs outside every code section: the linker discarded their function.
        outside_code: u64,
        /// FDEs at address 0 inside a code section, not used: see [`FrameRecords::at_zero`].
        at_zero: u64,
        /// `None` when no `.su` was given.
        su: Option<SuCheck>,
    },
}

impl Frames {
    #[must_use]
    pub fn state(&self) -> SideState {
        match self {
            Self::Unavailable { reason } => SideState::Unavailable {
                reason: reason.clone(),
            },
            Self::Available { .. } => SideState::Available,
        }
    }

    /// How many functions have a known frame, and how many in all. `None` when unavailable.
    #[must_use]
    pub fn known(&self) -> Option<(usize, usize)> {
        match self {
            Self::Unavailable { .. } => None,
            Self::Available { functions, .. } => Some((
                functions
                    .iter()
                    .filter(|f| f.frame.bytes().is_some())
                    .count(),
                functions.len(),
            )),
        }
    }
}

/// Join one build's FDEs to its function symbols, and check them against `.su` rows when `su` is given.
#[must_use]
pub fn frames(evidence: &FrameEvidence, symbols: &[Symbol], su: Option<&[SuRow]>) -> Frames {
    let records = match evidence {
        FrameEvidence::Unavailable { reason } => {
            return Frames::Unavailable {
                reason: reason.clone(),
            };
        }
        FrameEvidence::Available(records) => records,
    };
    // Every function symbol, grouped by address: aliases share one frame.
    let mut by_address: BTreeMap<u64, Vec<(bool, String)>> = BTreeMap::new();
    for symbol in symbols {
        if symbol.kind != SymbolKind::Function {
            continue;
        }
        let (Some(name), Some(address)) = (symbol.name.value(), symbol.address.value()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        by_address
            .entry(address & !1)
            .or_default()
            .push((symbol.binding == SymbolBinding::Weak, name.clone()));
    }
    // An FDE per start address; a second FDE at one start (two units describing one function) is the same
    // code, so the larger frame stands and an expression wins over a number.
    let mut fdes: BTreeMap<u64, FdeRecord> = BTreeMap::new();
    for fde in &records.fdes {
        fdes.entry(fde.start)
            .and_modify(|held| *held = wider(*held, *fde))
            .or_insert(*fde);
    }
    let unmatched_fdes = fdes
        .keys()
        .filter(|start| !by_address.contains_key(start))
        .count() as u64;
    let mut functions: Vec<FunctionFrame> = by_address
        .into_iter()
        .map(|(address, mut names)| {
            // One name held by a weak and a strong symbol at one address is one name, the strong one.
            names.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
            names.dedup_by(|later, kept| later.1 == kept.1);
            names.sort();
            let (_, name) = names.remove(0);
            let fde = fdes.get(&address);
            FunctionFrame {
                name,
                aliases: names.into_iter().map(|(_, name)| name).collect(),
                address,
                frame: match fde.map(|fde| fde.frame) {
                    Some(FdeFrame::Bytes(bytes)) => Frame::Bytes(bytes),
                    Some(FdeFrame::Unknown) => Frame::Unknown,
                    None => Frame::NoFde,
                },
                frame_pointer: fde.is_some_and(|fde| fde.frame_pointer),
                su: None,
            }
        })
        .collect();
    let su = su.map(|rows| check(&mut functions, rows));
    functions.sort_by(|a, b| {
        b.frame
            .bytes()
            .cmp(&a.frame.bytes())
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.address.cmp(&b.address))
    });
    Frames::Available {
        functions,
        unmatched_fdes,
        outside_code: records.outside_code,
        at_zero: records.at_zero,
        su,
    }
}

fn wider(a: FdeRecord, b: FdeRecord) -> FdeRecord {
    let frame = match (a.frame, b.frame) {
        (FdeFrame::Bytes(x), FdeFrame::Bytes(y)) => FdeFrame::Bytes(x.max(y)),
        _ => FdeFrame::Unknown,
    };
    FdeRecord {
        start: a.start,
        end: a.end.max(b.end),
        frame,
        frame_pointer: a.frame_pointer || b.frame_pointer,
    }
}

/// Join `.su` rows to functions by name, and set each joined function's `su`.
fn check(functions: &mut [FunctionFrame], rows: &[SuRow]) -> SuCheck {
    // A name held by two functions at two addresses names neither.
    let mut holders: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, function) in functions.iter().enumerate() {
        for name in std::iter::once(&function.name).chain(&function.aliases) {
            holders.entry(name.as_str()).or_default().push(index);
        }
    }
    let mut row_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows {
        *row_counts.entry(row.function.as_str()).or_default() += 1;
    }
    let mut joined: Vec<(usize, SuEntry)> = Vec::new();
    let (mut not_in_image, mut ambiguous) = (0, 0);
    for row in rows {
        match holders.get(row.function.as_str()) {
            None => not_in_image += 1,
            Some(held) if held.len() > 1 || row_counts[row.function.as_str()] > 1 => ambiguous += 1,
            Some(held) => joined.push((
                held[0],
                SuEntry {
                    bytes: row.bytes,
                    qualifier: row.qualifier,
                },
            )),
        }
    }
    // Two names of one function (an alias and its target) each with a row: the function is ambiguous too.
    let mut per_function: BTreeMap<usize, Vec<SuEntry>> = BTreeMap::new();
    for (index, entry) in joined {
        per_function.entry(index).or_default().push(entry);
    }
    let (mut compared, mut agree, mut su_only, mut dynamic) = (0, 0, 0, 0);
    let mut mismatches = Vec::new();
    for (index, entries) in per_function {
        if entries.len() > 1 {
            ambiguous += entries.len();
            continue;
        }
        let entry = entries[0];
        let function = &mut functions[index];
        function.su = Some(entry);
        if entry.qualifier != SuQualifier::Static {
            dynamic += 1;
        }
        match function.frame.bytes() {
            None => su_only += 1,
            Some(frame) => {
                compared += 1;
                if frame == entry.bytes {
                    agree += 1;
                } else {
                    mismatches.push(SuMismatch {
                        name: function.name.clone(),
                        su: entry,
                        frame,
                    });
                }
            }
        }
    }
    mismatches.sort_by(|a, b| {
        b.frame
            .abs_diff(b.su.bytes)
            .cmp(&a.frame.abs_diff(a.su.bytes))
            .then_with(|| a.name.cmp(&b.name))
    });
    let omitted_mismatches = mismatches.len().saturating_sub(MAX_LISTED_MISMATCHES);
    mismatches.truncate(MAX_LISTED_MISMATCHES);
    SuCheck {
        rows: rows.len(),
        compared,
        agree,
        mismatches,
        omitted_mismatches,
        su_only,
        not_in_image,
        ambiguous,
        dynamic,
    }
}

/// One function whose frame differs between two builds, or that exists in one only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameChange {
    /// The target's name, or the base's for a removed function.
    pub name: String,
    /// The base's name when it differs (an LTO rename Core paired, ADR-0043).
    pub base_name: Option<String>,
    /// `None`: the function is absent on that side.
    pub base: Option<u64>,
    pub target: Option<u64>,
}

impl FrameChange {
    /// `None` for an added or removed function.
    #[must_use]
    pub fn delta(&self) -> Option<i64> {
        match (self.base, self.target) {
            (Some(base), Some(target)) => Some(signed(target) - signed(base)),
            _ => None,
        }
    }

    fn magnitude(&self) -> u64 {
        match (self.base, self.target) {
            (Some(base), Some(target)) => base.abs_diff(target),
            (Some(bytes), None) | (None, Some(bytes)) => bytes,
            (None, None) => 0,
        }
    }
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Two builds' frames compared function by function (ADR-0046 P3, D11-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameDiff {
    pub base: SideState,
    pub target: SideState,
    /// Empty unless both sides are available. Largest change first, at most [`MAX_LISTED_FUNCTIONS`].
    pub functions: Vec<FrameChange>,
    pub omitted_functions: usize,
    pub unchanged_functions: usize,
    /// Functions whose frame is unknown on a side, or whose name two functions share: not compared.
    pub not_compared: usize,
}

impl FrameDiff {
    #[must_use]
    pub fn any_available(&self) -> bool {
        self.base == SideState::Available || self.target == SideState::Available
    }
}

/// A function's place on one side of a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Slot<'a> {
    Absent,
    /// A name two functions share: which one is meant is not known.
    Shared(&'a str),
    /// The function's index in its side's list.
    Function(usize),
}

/// A side's functions by every name they carry. `None` for a name two functions share.
fn name_index(functions: &[FunctionFrame]) -> BTreeMap<&str, Option<usize>> {
    let mut index: BTreeMap<&str, Option<usize>> = BTreeMap::new();
    for (at, function) in functions.iter().enumerate() {
        for name in std::iter::once(&function.name).chain(&function.aliases) {
            index
                .entry(name.as_str())
                .and_modify(|held| *held = None)
                .or_insert(Some(at));
        }
    }
    index
}

fn slot<'a>(index: &BTreeMap<&'a str, Option<usize>>, name: Option<&'a str>) -> Slot<'a> {
    match name.and_then(|name| index.get(name).map(|held| (name, *held))) {
        None => Slot::Absent,
        Some((name, None)) => Slot::Shared(name),
        Some((_, Some(at))) => Slot::Function(at),
    }
}

/// Compare two builds' frames. Functions are matched by name, any of their names (an alias), and by Core's
/// pairing for a function LTO renamed (`foo` ↔ `foo.lto_priv.0`, ADR-0043). A fragment (`foo.part.0`) is a
/// function with a frame of its own, matched by its own name; frames are never summed. Each function is
/// counted once, however many names it carries. With either side unavailable nothing is compared.
#[must_use]
pub fn compare(base: &Frames, target: &Frames, changes: &[SymbolChange]) -> FrameDiff {
    let empty = |functions: Vec<FrameChange>, unchanged, not_compared| FrameDiff {
        base: base.state(),
        target: target.state(),
        functions,
        omitted_functions: 0,
        unchanged_functions: unchanged,
        not_compared,
    };
    let (
        Frames::Available {
            functions: base_functions,
            ..
        },
        Frames::Available {
            functions: target_functions,
            ..
        },
    ) = (base, target)
    else {
        return empty(Vec::new(), 0, 0);
    };
    let (base_index, target_index) = (name_index(base_functions), name_index(target_functions));
    // Renamed pairs first; their names take no part in matching by name.
    let mut names: Vec<(Option<&str>, Option<&str>)> = Vec::new();
    let mut renamed: (BTreeSet<&str>, BTreeSet<&str>) = (BTreeSet::new(), BTreeSet::new());
    for change in changes {
        if change.kind != "Function" || change.ambiguous {
            continue;
        }
        if let (Some(b), Some(t)) = (&change.base_name, &change.target_name)
            && b != t
            && base_index.contains_key(b.as_str())
            && target_index.contains_key(t.as_str())
            && !target_index.contains_key(b.as_str())
            && !base_index.contains_key(t.as_str())
        {
            renamed.0.insert(b.as_str());
            renamed.1.insert(t.as_str());
            names.push((Some(b.as_str()), Some(t.as_str())));
        }
    }
    let by_name: BTreeSet<&str> = base_index
        .keys()
        .chain(target_index.keys())
        .copied()
        .filter(|name| !renamed.0.contains(name) && !renamed.1.contains(name))
        .collect();
    names.extend(by_name.into_iter().map(|name| (Some(name), Some(name))));
    let slots: BTreeSet<(Slot<'_>, Slot<'_>)> = names
        .into_iter()
        .map(|(b, t)| (slot(&base_index, b), slot(&target_index, t)))
        .filter(|pair| *pair != (Slot::Absent, Slot::Absent))
        .collect();
    // A function present on both sides under one name is not also "removed" under an alias the other side
    // does not carry.
    let both: Vec<(Slot<'_>, Slot<'_>)> = slots
        .iter()
        .copied()
        .filter(|(b, t)| *b != Slot::Absent && *t != Slot::Absent)
        .collect();
    let base_paired: BTreeSet<Slot<'_>> = both.iter().map(|pair| pair.0).collect();
    let target_paired: BTreeSet<Slot<'_>> = both.iter().map(|pair| pair.1).collect();
    // A function whose names meet two functions on the other side (its aliases split) is not one pair.
    // Counted once up front: counting per pair made a large comparison quadratic (5 s at 50,000 functions).
    let mut meets: (BTreeMap<Slot<'_>, usize>, BTreeMap<Slot<'_>, usize>) = Default::default();
    for (b, t) in &both {
        *meets.0.entry(*b).or_default() += 1;
        *meets.1.entry(*t).or_default() += 1;
    }
    let split = |slot: Slot<'_>, of_base: bool| {
        matches!(slot, Slot::Function(_))
            && (if of_base { &meets.0 } else { &meets.1 })
                .get(&slot)
                .copied()
                .unwrap_or(0)
                > 1
    };
    let frame = |functions: &[FunctionFrame], at: usize| functions[at].frame.bytes();
    let mut functions = Vec::new();
    let (mut unchanged, mut not_compared) = (0, 0);
    for (b, t) in slots {
        if (t == Slot::Absent && base_paired.contains(&b))
            || (b == Slot::Absent && target_paired.contains(&t))
        {
            continue;
        }
        if split(b, true) || split(t, false) {
            not_compared += 1;
            continue;
        }
        let (base_frame, target_frame) = match (b, t) {
            (Slot::Shared(_), _) | (_, Slot::Shared(_)) => {
                not_compared += 1;
                continue;
            }
            (b, t) => (
                match b {
                    Slot::Function(at) => Some(frame(base_functions, at)),
                    _ => None,
                },
                match t {
                    Slot::Function(at) => Some(frame(target_functions, at)),
                    _ => None,
                },
            ),
        };
        // Some(None): the function is there and its frame is unknown.
        if matches!(base_frame, Some(None)) || matches!(target_frame, Some(None)) {
            not_compared += 1;
            continue;
        }
        let (base_frame, target_frame) = (base_frame.flatten(), target_frame.flatten());
        if base_frame.is_some() && base_frame == target_frame {
            unchanged += 1;
            continue;
        }
        let name_of = |functions: &[FunctionFrame], slot: Slot<'_>| match slot {
            Slot::Function(at) => Some(functions[at].name.clone()),
            Slot::Absent | Slot::Shared(_) => None,
        };
        let (base_name, target_name) = (name_of(base_functions, b), name_of(target_functions, t));
        functions.push(FrameChange {
            name: target_name
                .clone()
                .or_else(|| base_name.clone())
                .unwrap_or_default(),
            base_name: base_name.filter(|name| target_name.as_ref().is_some_and(|t| t != name)),
            base: base_frame,
            target: target_frame,
        });
    }
    functions.sort_by(|a, b| {
        b.magnitude()
            .cmp(&a.magnitude())
            .then_with(|| a.name.cmp(&b.name))
    });
    let omitted = functions.len().saturating_sub(MAX_LISTED_FUNCTIONS);
    functions.truncate(MAX_LISTED_FUNCTIONS);
    FrameDiff {
        omitted_functions: omitted,
        ..empty(functions, unchanged, not_compared)
    }
}

#[cfg(test)]
mod tests;
