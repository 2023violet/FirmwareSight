//! Struct and union layout in the reports (ADR-0046 D11-2): the `diff:2` `layout` object, the text and
//! Markdown sections of `analyze` and `diff`, and the one-type view of `analyze --layout`.
//!
//! A side without DWARF is named with its reason, and no type is compared against it. A padding that cannot
//! be worked out is "unknown", never 0. When neither side of a comparison has DWARF, nothing is added: a
//! report reads exactly as before.

use serde::Serialize;

use firmwaresight_core::domain::inlining::SideState;
use firmwaresight_core::domain::layout::{
    LayoutDiff, Layouts, MemberChange, MemberChangeKind, MemberRecord, TypeChange, TypeLayout,
    TypeSide,
};

use crate::inlining::{InlineSideDto, clip, md_escape, md_name, printable};
use crate::text;

/// How many types the `analyze` section lists.
const ANALYZE_LISTED: usize = 10;

/// One side of a compared type.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeSideDto {
    /// `struct` or `union`.
    pub kind: &'static str,
    /// Bytes; `null` when DWARF gives the size as an expression.
    pub size: Option<u64>,
    /// `null` when the size or any member's place or size is unknown.
    pub padding_bits: Option<u64>,
    pub members: usize,
}

impl TypeSideDto {
    fn from_side(side: &TypeSide) -> Self {
        Self {
            kind: side.kind.keyword(),
            size: side.size,
            padding_bits: side.padding_bits,
            members: side.members,
        }
    }
}

/// One side of a changed member.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberSideDto {
    pub offset_bits: Option<u64>,
    pub size_bits: Option<u64>,
    pub bitfield: bool,
}

impl MemberSideDto {
    fn from_member(member: &MemberRecord) -> Self {
        Self {
            offset_bits: member.offset_bits,
            size_bits: member.size_bits,
            bitfield: member.bitfield,
        }
    }
}

/// One member that differs.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberChangeDto {
    /// `null` for an anonymous member.
    pub name: Option<String>,
    /// `added`, `removed`, `moved`, `resized` or `movedResized`.
    pub change: &'static str,
    pub base: Option<MemberSideDto>,
    pub target: Option<MemberSideDto>,
}

/// One type that differs, or exists on one side only.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeChangeDto {
    pub name: String,
    /// `added`, `removed` or `changed`.
    pub change: &'static str,
    pub size_delta: Option<i64>,
    pub padding_delta_bits: Option<i64>,
    pub base: Option<TypeSideDto>,
    pub target: Option<TypeSideDto>,
    pub members: Vec<MemberChangeDto>,
    pub omitted_members: usize,
}

/// The `layout` object of a `diff:2` document (ADR-0046 D11-2). Additive within major 2: present only when
/// at least one side has DWARF.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutDto {
    /// Where the layout comes from. Always `dwarf`.
    pub source: &'static str,
    pub base: InlineSideDto,
    pub target: InlineSideDto,
    /// Empty unless both sides have DWARF.
    pub types: Vec<TypeChangeDto>,
    pub omitted_types: usize,
    pub unchanged_types: usize,
    /// Names defined in more than one way on either side, not compared.
    pub ambiguous: Vec<String>,
    pub omitted_ambiguous: usize,
}

fn change_word(kind: MemberChangeKind) -> &'static str {
    match kind {
        MemberChangeKind::Added => "added",
        MemberChangeKind::Removed => "removed",
        MemberChangeKind::Moved => "moved",
        MemberChangeKind::Resized => "resized",
        MemberChangeKind::MovedResized => "movedResized",
    }
}

fn type_word(change: &TypeChange) -> &'static str {
    match (&change.base, &change.target) {
        (None, _) => "added",
        (_, None) => "removed",
        _ => "changed",
    }
}

impl LayoutDto {
    /// `None` when neither side has DWARF.
    #[must_use]
    pub fn from_diff(diff: &LayoutDiff) -> Option<Self> {
        diff.any_available().then(|| Self {
            source: "dwarf",
            base: InlineSideDto::from_state(&diff.base),
            target: InlineSideDto::from_state(&diff.target),
            types: diff
                .types
                .iter()
                .map(|change| TypeChangeDto {
                    name: change.name.clone(),
                    change: type_word(change),
                    size_delta: change.size_delta(),
                    padding_delta_bits: change.padding_delta_bits(),
                    base: change.base.as_ref().map(TypeSideDto::from_side),
                    target: change.target.as_ref().map(TypeSideDto::from_side),
                    members: change
                        .members
                        .iter()
                        .map(|member| MemberChangeDto {
                            name: member.name.clone(),
                            change: change_word(member.kind()),
                            base: member.base.as_ref().map(MemberSideDto::from_member),
                            target: member.target.as_ref().map(MemberSideDto::from_member),
                        })
                        .collect(),
                    omitted_members: change.omitted_members,
                })
                .collect(),
            omitted_types: diff.omitted_types,
            unchanged_types: diff.unchanged_types,
            ambiguous: diff.ambiguous.clone(),
            omitted_ambiguous: diff.omitted_ambiguous,
        })
    }
}

/// Bits as a reader counts them: `12 B`, `3 bits`, `1 B 3 bits`.
fn bits(bits: u64) -> String {
    match (bits / 8, bits % 8) {
        (bytes, 0) => format!("{bytes} B"),
        (0, 1) => "1 bit".to_owned(),
        (0, rest) => format!("{rest} bits"),
        (bytes, 1) => format!("{bytes} B 1 bit"),
        (bytes, rest) => format!("{bytes} B {rest} bits"),
    }
}

fn known_bits(value: Option<u64>) -> String {
    value.map_or_else(|| "unknown".to_owned(), bits)
}

/// An offset: `4`, or `4:3` for bit 3 of byte 4.
fn offset(value: Option<u64>) -> String {
    match value {
        None => "?".to_owned(),
        Some(bits) if bits % 8 == 0 => (bits / 8).to_string(),
        Some(bits) => format!("{}:{}", bits / 8, bits % 8),
    }
}

fn signed_bytes(delta: Option<i64>) -> String {
    match delta {
        Some(change) if change > 0 => format!("+{change} B"),
        Some(change) => format!("{change} B"),
        None => "unknown".to_owned(),
    }
}

fn signed_bits(delta: Option<i64>) -> String {
    match delta {
        None => "unknown".to_owned(),
        Some(change) => {
            let sign = if change > 0 {
                "+"
            } else if change < 0 {
                "-"
            } else {
                ""
            };
            format!("{sign}{}", bits(change.unsigned_abs()))
        }
    }
}

fn size_text(size: Option<u64>) -> String {
    size.map_or_else(|| "size unknown".to_owned(), |size| format!("{size} B"))
}

fn side_word(state: &SideState) -> String {
    match state {
        SideState::Available => "available".to_owned(),
        SideState::Unavailable { reason } => format!("not available ({reason})"),
    }
}

fn member_name(name: Option<&str>) -> String {
    name.map_or_else(|| "(anonymous)".to_owned(), printable)
}

fn member_side(member: Option<&MemberRecord>) -> String {
    member.map_or_else(
        || "—".to_owned(),
        |member| {
            format!(
                "{}, {}",
                offset(member.offset_bits),
                known_bits(member.size_bits)
            )
        },
    )
}

fn member_word(change: &MemberChange) -> &'static str {
    match change.kind() {
        MemberChangeKind::Added => "added",
        MemberChangeKind::Removed => "removed",
        MemberChangeKind::Moved => "moved",
        MemberChangeKind::Resized => "resized",
        MemberChangeKind::MovedResized => "moved, resized",
    }
}

fn type_summary(change: &TypeChange) -> (String, String) {
    match (&change.base, &change.target) {
        (None, Some(target)) => (format!("added, {}", size_text(target.size)), String::new()),
        (Some(base), None) => (format!("removed, {}", size_text(base.size)), String::new()),
        _ => (
            signed_bytes(change.size_delta()),
            signed_bits(change.padding_delta_bits()),
        ),
    }
}

fn counts_line(diff: &LayoutDiff) -> String {
    let changed = diff.types.len() + diff.omitted_types;
    let mut line = format!(
        "{changed} type(s) differ, {} unchanged.",
        diff.unchanged_types
    );
    if !diff.ambiguous.is_empty() {
        let more = if diff.omitted_ambiguous > 0 {
            format!(", {} more", diff.omitted_ambiguous)
        } else {
            String::new()
        };
        line.push_str(&format!(
            " Defined in more than one way, not compared: {}{more}.",
            diff.ambiguous
                .iter()
                .map(|name| printable(name))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    line
}

const BOTH_SIDES: &str = "Types are compared only when both sides have DWARF.";
const OFFSET_LEGEND: &str = "Offsets are in bytes; 4:3 is bit 3 of byte 4.";

/// The `diff` text section. Empty when neither side has DWARF.
#[must_use]
pub fn render_diff(diff: &LayoutDiff) -> String {
    if !diff.any_available() {
        return String::new();
    }
    let mut out = text::heading("Layout (DWARF)");
    out.push_str(&text::wrap(
        &format!(
            "base: {} · target: {}",
            side_word(&diff.base),
            side_word(&diff.target)
        ),
        "  ",
        "    ",
    ));
    if diff.base != SideState::Available || diff.target != SideState::Available {
        out.push_str(&format!("  {BOTH_SIDES}\n"));
        return out;
    }
    out.push_str(&text::wrap(&counts_line(diff), "  ", "  "));
    if diff.types.is_empty() {
        return out;
    }
    out.push_str(&format!("  {OFFSET_LEGEND}\n"));
    out.push_str(&format!(
        "  {:<36} {:>16} {:>14}\n",
        "Type", "Size Δ", "Padding Δ"
    ));
    for change in &diff.types {
        let (size, padding) = type_summary(change);
        out.push_str(&format!(
            "  {:<36} {:>16} {:>14}\n",
            clip(&printable(&change.name), 36),
            size,
            padding
        ));
        for member in &change.members {
            out.push_str(&format!(
                "      {:<24} {:<15} {} → {}\n",
                clip(&member_name(member.name.as_deref()), 24),
                member_word(member),
                member_side(member.base.as_ref()),
                member_side(member.target.as_ref())
            ));
        }
        if change.omitted_members > 0 {
            out.push_str(&format!(
                "      {} more changed member(s) not listed\n",
                change.omitted_members
            ));
        }
    }
    if diff.omitted_types > 0 {
        out.push_str(&format!(
            "  {} more changed type(s) not listed\n",
            diff.omitted_types
        ));
    }
    out
}

/// The `diff` Markdown section. Empty when neither side has DWARF.
#[must_use]
pub fn markdown_diff(diff: &LayoutDiff) -> String {
    if !diff.any_available() {
        return String::new();
    }
    let mut out = String::from("\n## Layout (DWARF)\n\n");
    out.push_str(&format!(
        "Base: {}. Target: {}.\n\n",
        md_escape(&side_word(&diff.base)),
        md_escape(&side_word(&diff.target))
    ));
    if diff.base != SideState::Available || diff.target != SideState::Available {
        out.push_str(BOTH_SIDES);
        out.push('\n');
        return out;
    }
    out.push_str(&md_escape(&counts_line(diff)));
    out.push('\n');
    if diff.types.is_empty() {
        return out;
    }
    out.push_str(&format!("\n{OFFSET_LEGEND}\n\n"));
    out.push_str("| Type | Size Δ | Padding Δ | Members (base → target: offset, size) |\n");
    out.push_str("|---|---:|---:|---|\n");
    for change in &diff.types {
        let (size, padding) = type_summary(change);
        let mut members: Vec<String> = change
            .members
            .iter()
            .map(|member| {
                format!(
                    "`{}` {} {} → {}",
                    md_name(&member_name(member.name.as_deref())),
                    member_word(member),
                    member_side(member.base.as_ref()),
                    member_side(member.target.as_ref())
                )
            })
            .collect();
        if change.omitted_members > 0 {
            members.push(format!("{} more", change.omitted_members));
        }
        out.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            md_name(&change.name),
            size,
            padding,
            members.join("; ")
        ));
    }
    if diff.omitted_types > 0 {
        out.push_str(&format!(
            "\n{} more changed type(s) are not listed.\n",
            diff.omitted_types
        ));
    }
    out
}

/// The `analyze` text section. Empty without DWARF; the caller says why on stderr.
#[must_use]
pub fn render_analysis(layouts: &Layouts) -> String {
    let Layouts::Available {
        types, ambiguous, ..
    } = layouts
    else {
        return String::new();
    };
    let mut out = text::heading("Layout (DWARF)");
    let mut first = format!("{} struct and union type(s).", types.len());
    if !ambiguous.is_empty() {
        first.push_str(&format!(
            " {} more name(s) are defined in more than one way and not merged.",
            ambiguous.len()
        ));
    }
    out.push_str(&text::wrap(&first, "  ", "  "));
    let padded: Vec<&TypeLayout> = types
        .iter()
        .filter(|t| t.padding_bits.is_some_and(|bits| bits > 0))
        .collect();
    // Hostile DWARF can claim sizes whose padding overflows a sum: it saturates, never panics.
    let total = padded
        .iter()
        .filter_map(|t| t.padding_bits)
        .fold(0u64, u64::saturating_add);
    let unknown = types.iter().filter(|t| t.padding_bits.is_none()).count();
    let mut second = format!("{} of padding in {} type(s).", bits(total), padded.len());
    if unknown > 0 {
        second.push_str(&format!(
            " The padding of {unknown} type(s) is unknown: a member's place or size could not be read."
        ));
    }
    out.push_str(&text::wrap(&second, "  ", "  "));
    let mut largest = padded;
    largest.sort_by(|a, b| {
        b.padding_bits
            .cmp(&a.padding_bits)
            .then_with(|| a.name.cmp(&b.name))
    });
    if !largest.is_empty() {
        out.push_str("  Most padding:\n");
    }
    for layout in largest.iter().take(ANALYZE_LISTED) {
        out.push_str(&format!(
            "    {:<40} {:>9} {:>14} padding\n",
            clip(&printable(&layout.name), 40),
            size_text(layout.size),
            known_bits(layout.padding_bits)
        ));
    }
    out.push_str("  fwsight analyze <ELF> --layout <NAME> prints one type's members.\n");
    out
}

/// The members of every type under `query`, with padding where it lies (`analyze --layout`).
#[must_use]
pub fn render_types(layouts: &Layouts, query: &str) -> String {
    let mut out = text::heading(&format!("Layout of {}", printable(query)));
    if let Layouts::Unavailable { reason } = layouts {
        out.push_str(&text::wrap(
            &format!("Not available: {reason}."),
            "  ",
            "  ",
        ));
        return out;
    }
    let found = layouts.find(query);
    if found.is_empty() {
        out.push_str(&text::wrap(
            &format!(
                "No struct, union or typedef of one is named {}.",
                printable(query)
            ),
            "  ",
            "  ",
        ));
        return out;
    }
    if found.len() > 1 {
        out.push_str(&text::wrap(
            &format!(
                "{} different definitions share this name; each is shown.",
                found.len()
            ),
            "  ",
            "  ",
        ));
    }
    out.push_str(&format!("  {OFFSET_LEGEND}\n"));
    for layout in found {
        out.push_str(&format!(
            "\n  {} · {} · {} member(s) · padding {} · {} unit(s)\n",
            printable(&layout.name),
            size_text(layout.size),
            layout.members.len(),
            known_bits(layout.padding_bits),
            layout.units
        ));
        out.push_str(&format!(
            "    {:>8} {:>12}  {}\n",
            "Offset", "Size", "Member"
        ));
        let mut holes = layout.holes.iter().peekable();
        for member in &layout.members {
            while let Some(hole) = holes.next_if(|hole| {
                member
                    .offset_bits
                    .is_some_and(|start| hole.offset_bits < start)
            }) {
                out.push_str(&format!(
                    "    {:>8} {:>12}  (padding)\n",
                    offset(Some(hole.offset_bits)),
                    bits(hole.bits)
                ));
            }
            let note = if member.bitfield { "  (bitfield)" } else { "" };
            out.push_str(&format!(
                "    {:>8} {:>12}  {}{note}\n",
                offset(member.offset_bits),
                known_bits(member.size_bits),
                member_name(member.name.as_deref())
            ));
        }
        for hole in holes {
            out.push_str(&format!(
                "    {:>8} {:>12}  (padding)\n",
                offset(Some(hole.offset_bits)),
                bits(hole.bits)
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use firmwaresight_core::domain::layout::{
        Aggregate, LayoutEvidence, LayoutRecords, TypeRecord, compare, layouts,
    };

    fn member(name: &str, offset_bits: u64, size_bits: u64) -> MemberRecord {
        MemberRecord {
            name: Some(name.to_owned()),
            offset_bits: Some(offset_bits),
            size_bits: Some(size_bits),
            bitfield: false,
        }
    }

    fn build(types: Vec<TypeRecord>) -> Layouts {
        layouts(&LayoutEvidence::Available(LayoutRecords { types }))
    }

    fn frame(tag: &str, size: u64, members: Vec<MemberRecord>) -> TypeRecord {
        TypeRecord {
            kind: Aggregate::Struct,
            tag: Some(tag.to_owned()),
            typedef: None,
            size: Some(size),
            members,
        }
    }

    #[test]
    fn bits_read_as_bytes_where_they_can() {
        assert_eq!(bits(96), "12 B");
        assert_eq!(bits(3), "3 bits");
        assert_eq!(bits(1), "1 bit");
        assert_eq!(bits(11), "1 B 3 bits");
        assert_eq!(offset(Some(35)), "4:3");
        assert_eq!(offset(Some(32)), "4");
        assert_eq!(signed_bits(Some(-32)), "-4 B");
    }

    #[test]
    fn the_type_view_shows_padding_where_it_lies() {
        let layouts = build(vec![frame(
            "sensor_frame",
            12,
            vec![
                member("id", 0, 8),
                member("timestamp", 32, 32),
                member("value", 64, 16),
            ],
        )]);
        let view = render_types(&layouts, "sensor_frame");
        let lines: Vec<&str> = view.lines().map(str::trim).collect();
        let at = |needle: &str| {
            lines
                .iter()
                .position(|line| line.ends_with(needle))
                .unwrap_or_else(|| panic!("{needle} in {view}"))
        };
        assert!(at("id") < at("timestamp"));
        assert!(lines[at("id") + 1].contains("(padding)"), "{view}");
        assert!(lines[at("value") + 1].contains("(padding)"), "{view}");
        assert!(view.contains("padding 5 B"), "{view}");
        assert!(render_types(&layouts, "missing").contains("No struct"));
    }

    #[test]
    fn a_side_without_dwarf_compares_nothing_and_says_why() {
        let base = layouts(&LayoutEvidence::unavailable("no .debug_info"));
        let target = build(vec![frame("a", 4, vec![member("v", 0, 32)])]);
        let diff = compare(&base, &target);
        let text = render_diff(&diff);
        assert!(text.contains("no .debug_info"));
        assert!(text.contains(BOTH_SIDES));
        let dto = LayoutDto::from_diff(&diff).expect("one side has DWARF");
        assert!(dto.types.is_empty());
        assert_eq!(dto.base.state, "unavailable");
        let neither = compare(&base, &base);
        assert!(LayoutDto::from_diff(&neither).is_none());
        assert!(render_diff(&neither).is_empty());
        assert!(markdown_diff(&neither).is_empty());
    }

    #[test]
    fn names_from_dwarf_cannot_break_a_table_or_a_terminal() {
        let base = build(vec![frame("x|y", 4, vec![member("evil\u{1b}[2J|", 0, 32)])]);
        let target = build(vec![frame(
            "x|y",
            8,
            vec![member("evil\u{1b}[2J|", 32, 32)],
        )]);
        let diff = compare(&base, &target);
        let markdown = markdown_diff(&diff);
        let row = markdown
            .lines()
            .find(|line| line.contains("x\\|y"))
            .expect("row");
        let borders = row.replace("\\|", "").matches('|').count();
        assert_eq!(borders, 5, "{row}");
        assert!(!markdown.contains('\u{1b}'));
        assert!(!render_diff(&diff).contains('\u{1b}'));
        assert!(!render_types(&target, "x|y").contains('\u{1b}'));
    }
}
