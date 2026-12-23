//! RAM a linker script sets aside (ADR-0048): an output section that costs RAM and holds no object's bytes,
//! such as the heap-and-stack check most GNU ld scripts for small devices end with.
//!
//! The section's name is never read. What decides is that nothing was placed in it: no object row, no symbol
//! of an object and, when the MAP itself is at hand, the linker's own `*fill*` rows over the whole section. The figure is a part of the runtime RAM total, never taken out
//! of it, and says nothing about how much heap or stack the program uses.

use std::collections::BTreeSet;

use super::artifact::ParserId;
use super::memory::MemoryContribution;
use super::symbol::is_mapping_symbol_name;

/// A range of runtime addresses: its start and its length.
pub type Range = (u64, u64);

/// One section the script reserved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservedSection {
    /// The section's name, or its locator when the name is unknown.
    pub name: String,
    pub bytes: u64,
}

/// What one build says about RAM its linker script reserved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptReserve {
    /// Nothing can be said, and why. Not the same as finding none.
    Unknown { reason: String },
    /// A GNU ld MAP was read and no section qualifies. Never "0 bytes reserved": space a script adds inside a
    /// section that also holds variables is not told apart (ADR-0048 D2).
    NoneFound,
    /// In section order; never empty.
    Reserved { sections: Vec<ReservedSection> },
}

impl ScriptReserve {
    fn unknown(reason: &str) -> Self {
        Self::Unknown {
            reason: reason.to_owned(),
        }
    }

    /// The reserved total, only when there is one.
    #[must_use]
    pub fn bytes(&self) -> Option<u64> {
        match self {
            Self::Reserved { sections } => Some(
                sections
                    .iter()
                    .fold(0, |total, section| section.bytes.saturating_add(total)),
            ),
            Self::Unknown { .. } | Self::NoneFound => None,
        }
    }
}

/// One object row of the MAP.
#[derive(Debug, Clone, Copy)]
pub struct ObjectRow<'a> {
    pub output_section: Option<&'a str>,
    pub range: Range,
}

/// What the symbols say about where objects placed something.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SymbolMarks {
    /// The section a symbol belongs to, when it names one, and the bytes it marks.
    marks: Vec<(Option<usize>, Range)>,
    /// Whether the build has any mapping symbol (`$d`, `$t`, `$x`). Without one, local symbols were stripped or
    /// the assembler writes none, and the absence of a mark proves nothing.
    has_mapping_symbols: bool,
}

impl SymbolMarks {
    /// Add one symbol. It marks its own bytes, or one byte for a mapping symbol, which the assembler writes at
    /// the start of every input section with contents, even when nothing in it has a size. A label without a
    /// size marks nothing: the linker script's own symbols look the same.
    pub fn add(
        &mut self,
        name: Option<&str>,
        section: Option<usize>,
        address: Option<u64>,
        size: Option<u64>,
    ) {
        let mapping = name.is_some_and(is_mapping_symbol_name);
        self.has_mapping_symbols |= mapping;
        let bytes = size.unwrap_or(0).max(u64::from(mapping));
        if let (Some(address), 1..) = (address, bytes) {
            self.marks.push((section, (address, bytes)));
        }
    }

    fn lies_in(&self, section: usize, span: Range) -> bool {
        self.marks.iter().any(|&(index, range)| match index {
            Some(index) => index == section,
            None => overlap(span, range) > 0,
        })
    }
}

/// One build's evidence.
#[derive(Debug, Clone, Copy)]
pub struct ReserveEvidence<'a> {
    /// The parser that read the MAP; `None` without a MAP.
    pub map_parser: Option<&'a str>,
    /// What the footprint charges each allocated section.
    pub contributions: &'a [MemoryContribution],
    pub object_rows: &'a [ObjectRow<'a>],
    pub symbols: &'a SymbolMarks,
    /// The MAP's `*fill*` rows, the linker's own statement that nothing is there. `None` for a stored build,
    /// which does not keep them. A build stored by v0.10.0 or earlier has no row for an input section whose name
    /// lacks a leading dot (`noinit`), and no adapter reads a name with a blank, so a missing object row alone
    /// proves nothing.
    pub fill: Option<&'a [Range]>,
}

/// How many bytes of `section` the `range` covers.
fn overlap(section: Range, range: Range) -> u64 {
    let end = |(start, size): Range| start.saturating_add(size);
    end(section)
        .min(end(range))
        .saturating_sub(section.0.max(range.0))
}

/// Find the RAM sections the linker script reserved (ADR-0048 D1).
#[must_use]
pub fn find(evidence: &ReserveEvidence<'_>) -> ScriptReserve {
    match evidence.map_parser {
        None => return ScriptReserve::unknown("no linker MAP"),
        Some(parser) if parser != ParserId::gnu_ld_map().0 => {
            return ScriptReserve::unknown("the MAP is not from GNU ld");
        }
        Some(_) => {}
    }
    if evidence.object_rows.is_empty() {
        return ScriptReserve::unknown("no object rows of the MAP are available");
    }
    if evidence.fill.is_none() && !evidence.symbols.has_mapping_symbols {
        return ScriptReserve::unknown("the stored build has no mapping symbols to confirm it");
    }

    // A row under a section that is not allocated (debug information, comments) has an address counted from 0,
    // which is not a runtime address: with RAM at 0 it would look like an object's bytes there.
    let allocated: BTreeSet<&str> = evidence
        .contributions
        .iter()
        .filter_map(|c| c.section_name.value().map(String::as_str))
        .collect();
    let rows: Vec<Range> = evidence
        .object_rows
        .iter()
        .filter(|row| {
            row.output_section
                .is_none_or(|name| allocated.contains(name))
        })
        .map(|row| row.range)
        .collect();

    let mut sections = Vec::new();
    let mut undecided = None;
    for contribution in evidence.contributions {
        if contribution.nonvolatile_bytes.value() != Some(&0) {
            continue;
        }
        let (Some(&bytes), Some(span)) = (
            contribution.runtime_ram_bytes.value(),
            contribution.runtime_span,
        ) else {
            undecided = Some("a section's RAM charge is unknown");
            continue;
        };
        if bytes == 0 || evidence.symbols.lies_in(contribution.section_index, span) {
            continue;
        }
        // Rows and fill are told apart by address only. Two sections at one address (an overlay, `.tbss`) share
        // them, so neither can be judged.
        if evidence.contributions.iter().any(|other| {
            other.section_index != contribution.section_index
                && other
                    .runtime_span
                    .is_some_and(|other| overlap(span, other) > 0)
        }) {
            undecided = Some("two sections share an address");
            continue;
        }
        let filled = evidence.fill.is_none_or(|fill| {
            fill.iter()
                .fold(0_u64, |sum, row| sum.saturating_add(overlap(span, *row)))
                >= span.1
        });
        if filled && rows.iter().all(|row| overlap(span, *row) == 0) {
            sections.push(ReservedSection {
                name: contribution
                    .section_name
                    .value()
                    .unwrap_or(&contribution.section_locator)
                    .clone(),
                bytes,
            });
        }
    }
    if !sections.is_empty() {
        ScriptReserve::Reserved { sections }
    } else if let Some(reason) = undecided {
        ScriptReserve::unknown(reason)
    } else {
        ScriptReserve::NoneFound
    }
}

/// Both sides of a comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptReserveDiff {
    pub base: ScriptReserve,
    pub target: ScriptReserve,
}

impl ScriptReserveDiff {
    /// Whether there is anything to report: at least one side has a reserved section.
    #[must_use]
    pub fn any_reserved(&self) -> bool {
        self.base.bytes().is_some() || self.target.bytes().is_some()
    }

    /// `target - base`, only when both sides have a reserved section: neither "none found" nor "unknown" is a
    /// zero to subtract.
    #[must_use]
    pub fn delta(&self) -> Option<i64> {
        let (base, target) = (self.base.bytes()?, self.target.bytes()?);
        i64::try_from(i128::from(target) - i128::from(base)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::identity::Fact;
    use crate::domain::memory::MemoryEvidenceBasis;

    const BSS: Range = (0x2000_0000, 0x100);
    const TAIL: Range = (0x2000_0100, 0x404);
    const GNU: Option<&str> = Some("map-adapter/gnu_ld");

    fn section(index: usize, name: &str, span: Range, nonvolatile: u64) -> MemoryContribution {
        MemoryContribution {
            section_index: index,
            section_locator: format!("elf.section_header[{index}]"),
            section_name: Fact::known(name.to_owned()),
            nonvolatile_bytes: Fact::known(nonvolatile),
            runtime_ram_bytes: Fact::known(span.1),
            basis: MemoryEvidenceBasis::MapRegionAndElfLoad,
            rule: "test",
            runtime_span: Some(span),
        }
    }

    fn row(output: &str, range: Range) -> ObjectRow<'_> {
        ObjectRow {
            output_section: Some(output),
            range,
        }
    }

    /// `.bss` with one object and one variable, and `name` after it.
    fn image(name: &str) -> Vec<MemoryContribution> {
        vec![section(1, ".bss", BSS, 0), section(2, name, TAIL, 0)]
    }

    fn symbols(extra: &[(&str, usize, u64, u64)]) -> SymbolMarks {
        let mut marks = SymbolMarks::default();
        for &(name, section, address, size) in [("$d", 1, BSS.0, 0), ("counter", 1, BSS.0, 4)]
            .iter()
            .chain(extra)
        {
            marks.add(Some(name), Some(section), Some(address), Some(size));
        }
        marks
    }

    fn judge(
        sections: &[MemoryContribution],
        rows: &[ObjectRow<'_>],
        symbols: &SymbolMarks,
        fill: Option<&[Range]>,
    ) -> ScriptReserve {
        find(&ReserveEvidence {
            map_parser: GNU,
            contributions: sections,
            object_rows: rows,
            symbols,
            fill,
        })
    }

    fn unknown(found: &ScriptReserve) -> bool {
        matches!(found, ScriptReserve::Unknown { .. })
    }

    #[test]
    fn a_section_the_linker_only_filled_is_reserved_whatever_its_name() {
        // Alignment first, then the script's own `. = . + size`, as GNU ld prints them.
        let fill = [(0x2000_0100, 4), (0x2000_0104, 0x400)];
        for name in ["._user_heap_stack", "anything"] {
            for fill in [Some(fill.as_slice()), None] {
                assert_eq!(
                    judge(&image(name), &[row(".bss", BSS)], &symbols(&[]), fill),
                    ScriptReserve::Reserved {
                        sections: vec![ReservedSection {
                            name: name.to_owned(),
                            bytes: 0x404
                        }]
                    }
                );
            }
        }
    }

    #[test]
    fn one_object_row_makes_it_an_objects_bytes() {
        let name = "._user_heap_stack";
        let rows = [row(".bss", BSS), row(name, (0x2000_0200, 1))];
        assert_eq!(
            judge(&image(name), &rows, &symbols(&[]), Some(&[TAIL])),
            ScriptReserve::NoneFound,
            "the name must not decide"
        );
    }

    #[test]
    fn a_section_whose_rows_the_adapter_could_not_read_is_not_reserved() {
        // An input section named `noinit` may have no row, but the linker filled nothing there either, and its
        // variable or, for assembly without a size, its mapping symbol says whose it is.
        let rows = [row(".bss", BSS)];
        for fill in [&[][..], &[(0x2000_0100, 4)][..]] {
            assert_eq!(
                judge(&image("x"), &rows, &symbols(&[]), Some(fill)),
                ScriptReserve::NoneFound
            );
        }
        for symbol in [("crash_log", 2, TAIL.0, 64), ("$d", 2, TAIL.0, 0)] {
            for fill in [None, Some([TAIL].as_slice())] {
                assert_eq!(
                    judge(&image("x"), &rows, &symbols(&[symbol]), fill),
                    ScriptReserve::NoneFound,
                    "{symbol:?}"
                );
            }
        }
        // The script's own symbols have no size and decide nothing.
        assert!(
            judge(
                &image("x"),
                &rows,
                &symbols(&[("_end", 2, TAIL.0, 0)]),
                None
            )
            .bytes()
            .is_some()
        );
    }

    #[test]
    fn two_sections_at_one_address_are_left_open() {
        // `.boot_vars` holds an undotted C array; the fill rows are those of `.heap`, at the same address.
        let sections = [
            section(1, ".bss", BSS, 0),
            section(2, ".boot_vars", (TAIL.0, 64), 0),
            section(3, ".heap", TAIL, 0),
        ];
        let rows = [row(".bss", BSS)];
        assert!(unknown(&judge(
            &sections,
            &rows,
            &symbols(&[]),
            Some(&[TAIL])
        )));
    }

    #[test]
    fn a_row_of_a_section_that_is_not_allocated_has_no_runtime_address() {
        // RAM at 0: `.debug_info` rows are counted from 0 too.
        let sections = [
            section(1, ".bss", (0x400, 4), 0),
            section(2, "tail", (0, 0x400), 0),
        ];
        let rows = [row(".bss", (0x400, 4)), row(".debug_info", (0, 0x900))];
        let mut marks = symbols(&[]);
        marks.add(Some("$d"), Some(9), Some(0x10), Some(0));
        for fill in [None, Some([(0, 0x400)].as_slice())] {
            assert_eq!(judge(&sections, &rows, &marks, fill).bytes(), Some(0x400));
        }
    }

    #[test]
    fn a_stored_build_without_mapping_symbols_is_unknown() {
        // `-Wl,-x` drops `$d` and the symbol of a `static` array alike.
        let mut stripped = SymbolMarks::default();
        stripped.add(Some("main"), Some(7), Some(0x0800_0000), Some(8));
        let rows = [row(".bss", BSS)];
        assert!(unknown(&judge(&image("x"), &rows, &stripped, None)));
        assert!(
            judge(&image("x"), &rows, &stripped, Some(&[TAIL]))
                .bytes()
                .is_some(),
            "the fill rows of a MAP at hand still show it"
        );
    }

    #[test]
    fn a_section_stored_in_flash_is_not_a_reservation() {
        let sections = [section(2, ".data", TAIL, 0x404)];
        assert_eq!(
            judge(&sections, &[row(".bss", BSS)], &symbols(&[]), Some(&[TAIL])),
            ScriptReserve::NoneFound
        );
    }

    #[test]
    fn without_a_gnu_map_or_its_rows_nothing_is_claimed() {
        let (sections, marks) = (image("tail"), symbols(&[]));
        for (map_parser, object_rows) in [
            (None, vec![row(".bss", BSS)]),
            (Some("map-adapter/armlink"), vec![row(".bss", BSS)]),
            (Some("map-adapter/iar_ilink"), vec![row(".bss", BSS)]),
            // A build stored before object rows were kept has a GNU MAP and none of its rows.
            (GNU, Vec::new()),
        ] {
            let found = find(&ReserveEvidence {
                map_parser,
                contributions: &sections,
                object_rows: &object_rows,
                symbols: &marks,
                fill: Some(&[TAIL]),
            });
            assert!(unknown(&found), "{map_parser:?}: {found:?}");
        }
    }

    #[test]
    fn an_unknown_ram_charge_is_not_none_found() {
        let mut odd = section(2, "tail", TAIL, 0);
        odd.runtime_ram_bytes = Fact::unknown("outside every region");
        assert!(unknown(&judge(
            &[odd],
            &[row(".bss", BSS)],
            &symbols(&[]),
            Some(&[TAIL])
        )));
    }

    #[test]
    fn a_change_needs_a_figure_on_both_sides() {
        let reserved = |bytes| ScriptReserve::Reserved {
            sections: vec![ReservedSection {
                name: "tail".to_owned(),
                bytes,
            }],
        };
        let pair = |base, target| ScriptReserveDiff { base, target };
        assert_eq!(pair(reserved(0x400), reserved(0x200)).delta(), Some(-0x200));
        for side in [ScriptReserve::NoneFound, ScriptReserve::unknown("no MAP")] {
            let diff = pair(side.clone(), reserved(0x400));
            assert_eq!(diff.delta(), None);
            assert!(diff.any_reserved());
            assert!(!pair(side.clone(), side).any_reserved());
        }
    }

    #[test]
    fn a_range_at_the_end_of_the_address_space_does_not_overflow() {
        let end = (u64::MAX - 1, 0x10);
        assert_eq!(overlap(end, end), 1);
        assert_eq!(overlap(BSS, TAIL), 0, "neighbours do not overlap");
    }
}
