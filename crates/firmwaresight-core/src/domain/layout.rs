//! Struct and union layout from DWARF, and a layout comparison between two builds (ADR-0046 P3, slice
//! D11-2).
//!
//! The artifact layer reads every struct and union definition and hands Core plain facts: a name, a size and
//! each member's bit offset and bit size, or `None` where DWARF does not say. Core names each type, merges
//! the copies that units repeat, finds padding, and compares two builds. Missing DWARF is a capability,
//! never a 0 (ADR-0046 P2): a side without it has no layout, and a member whose place or size is unknown makes
//! its type's padding unknown, never 0.

use std::collections::BTreeMap;

use crate::domain::inlining::SideState;

/// The most types a comparison lists. The rest are counted, so a list cut short says so.
pub const MAX_LISTED_TYPES: usize = 30;
/// The most changed members listed per type.
pub const MAX_LISTED_MEMBERS: usize = 16;
/// The most ambiguous names a comparison lists.
pub const MAX_LISTED_AMBIGUOUS: usize = 20;

/// A struct or a union.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aggregate {
    Struct,
    Union,
}

impl Aggregate {
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Struct => "struct",
            Self::Union => "union",
        }
    }
}

/// One member as DWARF describes it. Offsets and sizes are in bits, so a bitfield is as exact as any other
/// member. `None` is unknown: a location DWARF gives as an expression, a type whose size cannot be followed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MemberRecord {
    /// `None` for an anonymous member (C11's unnamed struct or union inside another).
    pub name: Option<String>,
    pub offset_bits: Option<u64>,
    pub size_bits: Option<u64>,
    pub bitfield: bool,
}

/// One struct or union definition as one unit's DWARF describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeRecord {
    pub kind: Aggregate,
    /// The tag: `foo` in `struct foo`. `None` for an anonymous type.
    pub tag: Option<String>,
    /// For an anonymous type, the first typedef that names it: `foo_t` in `typedef struct { … } foo_t;`.
    pub typedef: Option<String>,
    /// `DW_AT_byte_size`. `None` when DWARF gives it as an expression.
    pub size: Option<u64>,
    /// In declaration order.
    pub members: Vec<MemberRecord>,
}

/// What a build's DWARF says about its types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutRecords {
    /// Every definition, as many times as units repeat it.
    pub types: Vec<TypeRecord>,
}

/// A build's layout evidence, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutEvidence {
    Unavailable { reason: String },
    Available(LayoutRecords),
}

impl LayoutEvidence {
    #[must_use]
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable {
            reason: reason.into(),
        }
    }
}

/// Bits inside a type that no member occupies: between two members, or after the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hole {
    pub offset_bits: u64,
    pub bits: u64,
}

/// One named type, merged across the units that describe it the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeLayout {
    /// `struct foo`, `union bar`, or the typedef that names an anonymous type.
    pub name: String,
    pub kind: Aggregate,
    pub size: Option<u64>,
    /// By offset; members with an unknown offset last, in declaration order.
    pub members: Vec<MemberRecord>,
    /// `None` when the size or any member's place or size is unknown.
    pub padding_bits: Option<u64>,
    /// Empty when `padding_bits` is `None`.
    pub holes: Vec<Hole>,
    /// How many units describe this type.
    pub units: u64,
}

impl TypeLayout {
    /// Bytes, when the padding is a whole number of them.
    #[must_use]
    pub fn padding_bytes(&self) -> Option<u64> {
        self.padding_bits
            .filter(|bits| bits % 8 == 0)
            .map(|bits| bits / 8)
    }
}

/// A name that units define in more than one way, typically a `static` type in two `.c` files. It is not
/// merged and not compared: which definition a reader means is not known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbiguousType {
    pub name: String,
    /// Each distinct definition, in the order of their names' sort.
    pub definitions: Vec<TypeLayout>,
}

/// A build's types, or why there are none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layouts {
    Unavailable {
        reason: String,
    },
    Available {
        /// By name.
        types: Vec<TypeLayout>,
        /// By name.
        ambiguous: Vec<AmbiguousType>,
        /// Anonymous types no typedef names: nested in another type, which already counts their bits.
        unnamed: u64,
    },
}

impl Layouts {
    /// Every layout under `query`: its full name (`struct foo`, `foo_t`) or a tag alone (`foo`).
    #[must_use]
    pub fn find(&self, query: &str) -> Vec<&TypeLayout> {
        let Self::Available {
            types, ambiguous, ..
        } = self
        else {
            return Vec::new();
        };
        let matches = |layout: &TypeLayout| {
            layout.name == query
                || layout
                    .name
                    .strip_prefix(layout.kind.keyword())
                    .and_then(|rest| rest.strip_prefix(' '))
                    == Some(query)
        };
        types
            .iter()
            .chain(ambiguous.iter().flat_map(|a| a.definitions.iter()))
            .filter(|layout| matches(layout))
            .collect()
    }
}

/// The name a report shows: the tag with its keyword, or the typedef. `None` for a type with neither.
fn display_name(record: &TypeRecord) -> Option<String> {
    match (&record.tag, &record.typedef) {
        (Some(tag), _) => Some(format!("{} {tag}", record.kind.keyword())),
        (None, Some(typedef)) => Some(typedef.clone()),
        (None, None) => None,
    }
}

/// The padding of a type and where it lies. `None` when anything it depends on is unknown, or when a member
/// reaches past the type's end, which DWARF should never say.
fn padding(size: Option<u64>, members: &[MemberRecord]) -> Option<(u64, Vec<Hole>)> {
    let total = size?.checked_mul(8)?;
    let mut spans: Vec<(u64, u64)> = Vec::with_capacity(members.len());
    for member in members {
        let begin = member.offset_bits?;
        let end = begin.checked_add(member.size_bits?)?;
        if end > total {
            return None;
        }
        if end > begin {
            spans.push((begin, end));
        }
    }
    spans.sort_unstable();
    let mut holes = Vec::new();
    let mut reached = 0u64;
    for (begin, end) in spans {
        if begin > reached {
            holes.push(Hole {
                offset_bits: reached,
                bits: begin - reached,
            });
        }
        reached = reached.max(end);
    }
    if total > reached {
        holes.push(Hole {
            offset_bits: reached,
            bits: total - reached,
        });
    }
    Some((holes.iter().map(|hole| hole.bits).sum(), holes))
}

fn layout(name: String, record: &TypeRecord, units: u64) -> TypeLayout {
    let mut members = record.members.clone();
    // A stable sort: members at one offset (a union's, bitfields sharing nothing) keep declaration order,
    // and members whose offset is unknown go last.
    members.sort_by_key(|member| (member.offset_bits.is_none(), member.offset_bits));
    let (padding_bits, holes) = match padding(record.size, &record.members) {
        Some((bits, holes)) => (Some(bits), holes),
        None => (None, Vec::new()),
    };
    TypeLayout {
        name,
        kind: record.kind,
        size: record.size,
        members,
        padding_bits,
        holes,
        units,
    }
}

/// Name every type, merge the copies units repeat, and find padding (ADR-0046 P3, D11-2).
///
/// Two definitions of one name are the same when their kind, size and members (name, offset, size) are.
/// A name with two different definitions is ambiguous: it is reported, not merged.
#[must_use]
pub fn layouts(evidence: &LayoutEvidence) -> Layouts {
    let records = match evidence {
        LayoutEvidence::Unavailable { reason } => {
            return Layouts::Unavailable {
                reason: reason.clone(),
            };
        }
        LayoutEvidence::Available(records) => records,
    };
    let mut unnamed = 0;
    // name -> distinct definitions, each with the number of units that give it.
    let mut by_name: BTreeMap<String, Vec<(&TypeRecord, u64)>> = BTreeMap::new();
    for record in &records.types {
        let Some(name) = display_name(record) else {
            unnamed += 1;
            continue;
        };
        let definitions = by_name.entry(name).or_default();
        let same = |seen: &&mut (&TypeRecord, u64)| {
            seen.0.kind == record.kind
                && seen.0.size == record.size
                && seen.0.members == record.members
        };
        match definitions.iter_mut().find(same) {
            Some(seen) => seen.1 += 1,
            None => definitions.push((record, 1)),
        }
    }
    let mut types = Vec::new();
    let mut ambiguous = Vec::new();
    for (name, definitions) in by_name {
        if let [(record, units)] = definitions.as_slice() {
            types.push(layout(name, record, *units));
        } else {
            let mut definitions: Vec<TypeLayout> = definitions
                .iter()
                .map(|(record, units)| layout(name.clone(), record, *units))
                .collect();
            definitions.sort_by(|a, b| {
                a.size
                    .cmp(&b.size)
                    .then_with(|| a.members.cmp(&b.members))
                    .then_with(|| a.kind.cmp(&b.kind))
            });
            ambiguous.push(AmbiguousType { name, definitions });
        }
    }
    Layouts::Available {
        types,
        ambiguous,
        unnamed,
    }
}

/// One side of a compared type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeSide {
    pub kind: Aggregate,
    pub size: Option<u64>,
    pub padding_bits: Option<u64>,
    pub members: usize,
}

/// One member that differs between two builds. `None` on the side that lacks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberChange {
    pub name: Option<String>,
    pub base: Option<MemberRecord>,
    pub target: Option<MemberRecord>,
}

impl MemberChange {
    /// Added, removed, moved, resized, or both moved and resized.
    #[must_use]
    pub fn kind(&self) -> MemberChangeKind {
        match (&self.base, &self.target) {
            (None, _) => MemberChangeKind::Added,
            (_, None) => MemberChangeKind::Removed,
            (Some(base), Some(target)) => {
                let moved = base.offset_bits != target.offset_bits;
                let resized = base.size_bits != target.size_bits;
                match (moved, resized) {
                    (true, true) => MemberChangeKind::MovedResized,
                    (true, false) => MemberChangeKind::Moved,
                    _ => MemberChangeKind::Resized,
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberChangeKind {
    Added,
    Removed,
    Moved,
    Resized,
    MovedResized,
}

/// One type that differs between two builds, or exists in one only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeChange {
    pub name: String,
    pub base: Option<TypeSide>,
    pub target: Option<TypeSide>,
    /// By offset, at most [`MAX_LISTED_MEMBERS`]. Empty for a type on one side only.
    pub members: Vec<MemberChange>,
    pub omitted_members: usize,
}

impl TypeChange {
    /// The size change, when both sides have the type and both sizes are known.
    #[must_use]
    pub fn size_delta(&self) -> Option<i64> {
        let (base, target) = (self.base.as_ref()?, self.target.as_ref()?);
        signed_delta(base.size?, target.size?)
    }

    /// The padding change in bits, when both are known.
    #[must_use]
    pub fn padding_delta_bits(&self) -> Option<i64> {
        let (base, target) = (self.base.as_ref()?, self.target.as_ref()?);
        signed_delta(base.padding_bits?, target.padding_bits?)
    }
}

fn signed_delta(base: u64, target: u64) -> Option<i64> {
    i64::try_from(target)
        .ok()?
        .checked_sub(i64::try_from(base).ok()?)
}

/// Two builds' types compared (ADR-0046 P3, D11-2). Types are matched by name alone: a declaring file is a
/// path, and paths do not leave the machine (P4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutDiff {
    pub base: SideState,
    pub target: SideState,
    /// Largest size change first, at most [`MAX_LISTED_TYPES`]. Empty unless both sides have DWARF.
    pub types: Vec<TypeChange>,
    pub omitted_types: usize,
    /// Types on both sides with the same layout.
    pub unchanged_types: usize,
    /// Names ambiguous on either side, not compared, at most [`MAX_LISTED_AMBIGUOUS`].
    pub ambiguous: Vec<String>,
    pub omitted_ambiguous: usize,
}

impl LayoutDiff {
    /// Whether either side has DWARF. With neither, a report has nothing to show.
    #[must_use]
    pub fn any_available(&self) -> bool {
        self.base == SideState::Available || self.target == SideState::Available
    }
}

fn side_state(layouts: &Layouts) -> SideState {
    match layouts {
        Layouts::Available { .. } => SideState::Available,
        Layouts::Unavailable { reason } => SideState::Unavailable {
            reason: reason.clone(),
        },
    }
}

fn side(layout: &TypeLayout) -> TypeSide {
    TypeSide {
        kind: layout.kind,
        size: layout.size,
        padding_bits: layout.padding_bits,
        members: layout.members.len(),
    }
}

/// A member's key for matching across builds: its name, or for an anonymous member its place among the
/// anonymous members.
fn member_keys(members: &[MemberRecord]) -> BTreeMap<(Option<&str>, usize), &MemberRecord> {
    let mut anonymous = 0;
    members
        .iter()
        .map(|member| match &member.name {
            Some(name) => ((Some(name.as_str()), 0), member),
            None => {
                anonymous += 1;
                ((None, anonymous), member)
            }
        })
        .collect()
}

fn member_changes(base: &TypeLayout, target: &TypeLayout) -> Vec<MemberChange> {
    let (base_keys, target_keys) = (member_keys(&base.members), member_keys(&target.members));
    let mut changes: Vec<MemberChange> = Vec::new();
    for (key, member) in &base_keys {
        match target_keys.get(key) {
            None => changes.push(MemberChange {
                name: member.name.clone(),
                base: Some((*member).clone()),
                target: None,
            }),
            Some(other)
                if other.offset_bits != member.offset_bits
                    || other.size_bits != member.size_bits =>
            {
                changes.push(MemberChange {
                    name: member.name.clone(),
                    base: Some((*member).clone()),
                    target: Some((*other).clone()),
                });
            }
            Some(_) => {}
        }
    }
    for (key, member) in &target_keys {
        if !base_keys.contains_key(key) {
            changes.push(MemberChange {
                name: member.name.clone(),
                base: None,
                target: Some((*member).clone()),
            });
        }
    }
    // By where the member is now, or was for one that is gone.
    changes.sort_by(|a, b| {
        let at = |change: &MemberChange| {
            let member = change.target.as_ref().or(change.base.as_ref());
            (
                member.and_then(|m| m.offset_bits).is_none(),
                member.and_then(|m| m.offset_bits),
                change.name.clone(),
            )
        };
        at(a).cmp(&at(b))
    });
    changes
}

fn magnitude(change: &TypeChange) -> (u64, u64) {
    let size = match (&change.base, &change.target) {
        (Some(_), Some(_)) => change.size_delta().map_or(0, i64::unsigned_abs),
        (Some(only), None) | (None, Some(only)) => only.size.unwrap_or(0),
        (None, None) => 0,
    };
    let padding = change.padding_delta_bits().map_or(0, i64::unsigned_abs);
    (size, padding)
}

/// Compare two builds' types: added, removed and changed types, and within a changed type its added,
/// removed, moved and resized members. Unless both sides have DWARF, no type is listed: a type "added" next
/// to a side that cannot be read would be a guess.
#[must_use]
pub fn compare(base: &Layouts, target: &Layouts) -> LayoutDiff {
    let mut diff = LayoutDiff {
        base: side_state(base),
        target: side_state(target),
        types: Vec::new(),
        omitted_types: 0,
        unchanged_types: 0,
        ambiguous: Vec::new(),
        omitted_ambiguous: 0,
    };
    let (
        Layouts::Available {
            types: base_types,
            ambiguous: base_ambiguous,
            ..
        },
        Layouts::Available {
            types: target_types,
            ambiguous: target_ambiguous,
            ..
        },
    ) = (base, target)
    else {
        return diff;
    };
    let ambiguous: std::collections::BTreeSet<&str> = base_ambiguous
        .iter()
        .chain(target_ambiguous)
        .map(|a| a.name.as_str())
        .collect();
    let index = |types: &'_ [TypeLayout]| -> BTreeMap<String, TypeLayout> {
        types
            .iter()
            .filter(|t| !ambiguous.contains(t.name.as_str()))
            .map(|t| (t.name.clone(), t.clone()))
            .collect()
    };
    let (base_index, target_index) = (index(base_types), index(target_types));
    let mut changes = Vec::new();
    for (name, base_layout) in &base_index {
        match target_index.get(name) {
            None => changes.push(TypeChange {
                name: name.clone(),
                base: Some(side(base_layout)),
                target: None,
                members: Vec::new(),
                omitted_members: 0,
            }),
            // Changed when the kind or size differs or a member was added, removed, moved or resized.
            // Members merely declared in another order at one offset are not a change.
            Some(target_layout)
                if base_layout.kind != target_layout.kind
                    || base_layout.size != target_layout.size
                    || !member_changes(base_layout, target_layout).is_empty() =>
            {
                let mut members = member_changes(base_layout, target_layout);
                let omitted_members = members.len().saturating_sub(MAX_LISTED_MEMBERS);
                members.truncate(MAX_LISTED_MEMBERS);
                changes.push(TypeChange {
                    name: name.clone(),
                    base: Some(side(base_layout)),
                    target: Some(side(target_layout)),
                    members,
                    omitted_members,
                });
            }
            Some(_) => diff.unchanged_types += 1,
        }
    }
    for (name, target_layout) in &target_index {
        if !base_index.contains_key(name) {
            changes.push(TypeChange {
                name: name.clone(),
                base: None,
                target: Some(side(target_layout)),
                members: Vec::new(),
                omitted_members: 0,
            });
        }
    }
    changes.sort_by(|a, b| {
        magnitude(b)
            .cmp(&magnitude(a))
            .then_with(|| a.name.cmp(&b.name))
    });
    diff.omitted_types = changes.len().saturating_sub(MAX_LISTED_TYPES);
    changes.truncate(MAX_LISTED_TYPES);
    diff.types = changes;
    let names: Vec<String> = ambiguous.into_iter().map(str::to_owned).collect();
    diff.omitted_ambiguous = names.len().saturating_sub(MAX_LISTED_AMBIGUOUS);
    diff.ambiguous = names.into_iter().take(MAX_LISTED_AMBIGUOUS).collect();
    diff
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, offset_bits: u64, size_bits: u64) -> MemberRecord {
        MemberRecord {
            name: Some(name.to_owned()),
            offset_bits: Some(offset_bits),
            size_bits: Some(size_bits),
            bitfield: false,
        }
    }

    fn record(tag: &str, size: u64, members: Vec<MemberRecord>) -> TypeRecord {
        TypeRecord {
            kind: Aggregate::Struct,
            tag: Some(tag.to_owned()),
            typedef: None,
            size: Some(size),
            members,
        }
    }

    fn available(types: Vec<TypeRecord>) -> Layouts {
        layouts(&LayoutEvidence::Available(LayoutRecords { types }))
    }

    fn only(layouts: &Layouts) -> &TypeLayout {
        let Layouts::Available { types, .. } = layouts else {
            panic!("available");
        };
        assert_eq!(types.len(), 1, "{types:?}");
        &types[0]
    }

    // struct { uint8_t id; uint32_t timestamp; uint16_t value; }: 3 B after id, 2 B at the end.
    fn sensor_frame() -> TypeRecord {
        record(
            "sensor_frame",
            12,
            vec![
                member("id", 0, 8),
                member("timestamp", 32, 32),
                member("value", 64, 16),
            ],
        )
    }

    #[test]
    fn padding_is_found_between_members_and_after_the_last() {
        let layouts = available(vec![sensor_frame()]);
        let layout = only(&layouts);
        assert_eq!(layout.name, "struct sensor_frame");
        assert_eq!(layout.padding_bits, Some(40));
        assert_eq!(layout.padding_bytes(), Some(5));
        assert_eq!(
            layout.holes,
            vec![
                Hole {
                    offset_bits: 8,
                    bits: 24
                },
                Hole {
                    offset_bits: 80,
                    bits: 16
                }
            ]
        );
    }

    #[test]
    fn bitfields_are_exact_to_the_bit() {
        let bit = |name: &str, offset, size| MemberRecord {
            bitfield: true,
            ..member(name, offset, size)
        };
        let layouts = available(vec![record(
            "ctrl",
            4,
            vec![
                bit("enable", 0, 1),
                bit("mode", 1, 3),
                bit("reserved", 4, 20),
            ],
        )]);
        let layout = only(&layouts);
        assert_eq!(layout.padding_bits, Some(8));
        assert_eq!(layout.padding_bytes(), Some(1));
        let odd = available(vec![record("odd", 1, vec![bit("a", 0, 3)])]);
        assert_eq!(only(&odd).padding_bits, Some(5));
        assert_eq!(
            only(&odd).padding_bytes(),
            None,
            "5 bits are not whole bytes"
        );
    }

    #[test]
    fn a_member_whose_place_is_unknown_makes_padding_unknown_not_zero() {
        let mut frame = sensor_frame();
        frame.members[1].offset_bits = None;
        let layouts = available(vec![frame]);
        let layout = only(&layouts);
        assert_eq!(layout.padding_bits, None);
        assert!(layout.holes.is_empty());
        assert_eq!(
            layout.members.last().and_then(|m| m.name.as_deref()),
            Some("timestamp"),
            "an unplaced member is listed last"
        );
        let mut sized = sensor_frame();
        sized.size = None;
        assert_eq!(only(&available(vec![sized])).padding_bits, None);
    }

    #[test]
    fn a_member_past_the_end_is_not_a_negative_padding() {
        let layouts = available(vec![record("bad", 2, vec![member("x", 0, 32)])]);
        assert_eq!(only(&layouts).padding_bits, None);
    }

    #[test]
    fn a_union_pads_after_its_largest_member() {
        let mut word = record(
            "word",
            8,
            vec![member("u", 0, 32), member("b", 0, 24), member("h", 0, 16)],
        );
        word.kind = Aggregate::Union;
        let layouts = available(vec![word]);
        let layout = only(&layouts);
        assert_eq!(layout.name, "union word");
        assert_eq!(layout.padding_bits, Some(32));
        let names: Vec<_> = layout
            .members
            .iter()
            .map(|m| m.name.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(
            names,
            ["u", "b", "h"],
            "same offset keeps declaration order"
        );
    }

    #[test]
    fn copies_merge_and_different_definitions_are_ambiguous() {
        let state_a = record("state", 8, vec![member("a", 0, 32), member("b", 32, 8)]);
        let state_b = record("state", 2, vec![member("x", 0, 8), member("y", 8, 8)]);
        let layouts = available(vec![sensor_frame(), sensor_frame(), state_a, state_b]);
        let Layouts::Available {
            types, ambiguous, ..
        } = &layouts
        else {
            panic!("available");
        };
        assert_eq!(types.len(), 1);
        assert_eq!(types[0].units, 2);
        assert_eq!(ambiguous.len(), 1);
        assert_eq!(ambiguous[0].name, "struct state");
        assert_eq!(ambiguous[0].definitions.len(), 2);
        assert_eq!(layouts.find("state").len(), 2);
        assert_eq!(layouts.find("struct sensor_frame").len(), 1);
        assert_eq!(layouts.find("sensor_frame").len(), 1);
    }

    #[test]
    fn an_anonymous_type_takes_its_typedef_name_and_a_nested_one_is_counted() {
        let mut named = record("ignored", 4, vec![member("v", 0, 32)]);
        named.tag = None;
        named.typedef = Some("ctrl_reg_t".to_owned());
        let mut nested = named.clone();
        nested.typedef = None;
        let layouts = available(vec![named, nested]);
        let Layouts::Available { types, unnamed, .. } = &layouts else {
            panic!("available");
        };
        assert_eq!(types[0].name, "ctrl_reg_t");
        assert_eq!(*unnamed, 1);
        assert_eq!(layouts.find("ctrl_reg_t").len(), 1);
    }

    #[test]
    fn no_dwarf_is_unavailable_with_its_reason() {
        let layouts = layouts(&LayoutEvidence::unavailable("no .debug_info"));
        assert_eq!(
            layouts,
            Layouts::Unavailable {
                reason: "no .debug_info".to_owned()
            }
        );
        assert!(layouts.find("anything").is_empty());
    }

    #[test]
    fn a_reordered_struct_lists_its_moved_members_and_smaller_padding() {
        let base = available(vec![
            sensor_frame(),
            record("legacy", 4, vec![member("x", 0, 32)]),
        ]);
        let target = available(vec![
            record(
                "sensor_frame",
                8,
                vec![
                    member("timestamp", 0, 32),
                    member("value", 32, 16),
                    member("id", 48, 8),
                ],
            ),
            record("log_entry", 16, vec![member("t", 0, 128)]),
        ]);
        let diff = compare(&base, &target);
        assert_eq!(diff.base, SideState::Available);
        let names: Vec<_> = diff.types.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            ["struct log_entry", "struct sensor_frame", "struct legacy"],
            "by size change (16 B added, then 4 B each), then by padding change"
        );
        let frame = &diff.types[1];
        assert_eq!(frame.size_delta(), Some(-4));
        assert_eq!(frame.padding_delta_bits(), Some(-32));
        let kinds: Vec<_> = frame.members.iter().map(MemberChange::kind).collect();
        assert_eq!(kinds, [MemberChangeKind::Moved; 3]);
        assert!(diff.types[0].base.is_none() && diff.types[0].members.is_empty());
        assert!(diff.types[2].target.is_none());
    }

    #[test]
    fn added_removed_and_resized_members_are_told_apart() {
        let base = available(vec![record(
            "calib",
            68,
            vec![
                member("k", 0, 512),
                member("trim", 512, 8),
                member("old", 520, 8),
            ],
        )]);
        let target = available(vec![record(
            "calib",
            88,
            vec![
                member("k", 0, 640),
                member("trim", 640, 8),
                member("new", 648, 8),
            ],
        )]);
        let diff = compare(&base, &target);
        let kinds: Vec<_> = diff.types[0]
            .members
            .iter()
            .map(|m| (m.name.clone().unwrap_or_default(), m.kind()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("k".to_owned(), MemberChangeKind::Resized),
                ("old".to_owned(), MemberChangeKind::Removed),
                ("trim".to_owned(), MemberChangeKind::Moved),
                ("new".to_owned(), MemberChangeKind::Added),
            ]
        );
        assert_eq!(diff.types[0].size_delta(), Some(20));
    }

    #[test]
    fn an_unchanged_type_is_counted_and_an_ambiguous_one_is_not_compared() {
        let state = |size| record("state", size, vec![member("a", 0, 8)]);
        let base = available(vec![sensor_frame(), state(1), state(2)]);
        let target = available(vec![sensor_frame(), state(4)]);
        let diff = compare(&base, &target);
        assert!(diff.types.is_empty(), "{:?}", diff.types);
        assert_eq!(diff.unchanged_types, 1);
        assert_eq!(diff.ambiguous, ["struct state"]);
    }

    #[test]
    fn a_side_without_dwarf_lists_no_type() {
        let base = layouts(&LayoutEvidence::unavailable("no .debug_info"));
        let target = available(vec![sensor_frame()]);
        let diff = compare(&base, &target);
        assert!(diff.any_available());
        assert!(diff.types.is_empty());
        assert_eq!(diff.unchanged_types, 0);
        assert!(matches!(diff.base, SideState::Unavailable { .. }));
    }

    #[test]
    fn a_long_list_is_cut_and_counted() {
        let many = |extra: u64| {
            available(
                (0..(MAX_LISTED_TYPES as u64 + 5))
                    .map(|i| record(&format!("t{i:02}"), 4 + extra, vec![member("v", 0, 8)]))
                    .collect(),
            )
        };
        let diff = compare(&many(0), &many(4));
        assert_eq!(diff.types.len(), MAX_LISTED_TYPES);
        assert_eq!(diff.omitted_types, 5);
    }

    #[test]
    fn members_declared_in_another_order_at_one_offset_are_not_a_change() {
        let union = |members| {
            let mut word = record("word", 4, members);
            word.kind = Aggregate::Union;
            available(vec![word])
        };
        let base = union(vec![member("u", 0, 32), member("h", 0, 16)]);
        let target = union(vec![member("h", 0, 16), member("u", 0, 32)]);
        let diff = compare(&base, &target);
        assert!(diff.types.is_empty(), "{:?}", diff.types);
        assert_eq!(diff.unchanged_types, 1);
    }

    #[test]
    fn anonymous_members_match_by_their_place_among_anonymous_members() {
        let anon = |offset, size| MemberRecord {
            name: None,
            offset_bits: Some(offset),
            size_bits: Some(size),
            bitfield: false,
        };
        let base = available(vec![record("r", 8, vec![anon(0, 32), anon(32, 32)])]);
        let target = available(vec![record("r", 8, vec![anon(0, 32), anon(32, 16)])]);
        let diff = compare(&base, &target);
        assert_eq!(diff.types[0].members.len(), 1);
        assert_eq!(diff.types[0].members[0].kind(), MemberChangeKind::Resized);
    }
}
