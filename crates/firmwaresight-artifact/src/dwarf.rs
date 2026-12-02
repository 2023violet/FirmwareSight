//! DWARF inline records (ADR-0046 P1, P2, P4; slice D11-1).
//!
//! `gimli` is used here and nowhere else, behind the `dwarf` feature. Core receives plain facts
//! ([`InlineEvidence`]): address ranges and names, never a `gimli` type. Every limit below that is
//! exceeded, and every read that fails, makes the evidence unavailable with a reason. It never fails the
//! analysis, and it is never reported as "no inlining".

use firmwaresight_core::domain::inlining::InlineEvidence;

/// The largest `.debug_info` read, after decompression.
pub const MAX_DEBUG_INFO_BYTES: usize = 64 << 20;
/// The most DIEs read across all units.
pub const MAX_DIES: u64 = 4_000_000;
/// The deepest DIE nesting followed.
pub const MAX_DEPTH: isize = 256;
/// The most address ranges read for one DIE.
pub const MAX_RANGES_PER_DIE: usize = 4096;
/// The most `abstract_origin` / `specification` links followed to name one function.
const MAX_ORIGIN_HOPS: usize = 8;

/// Why an image without `.debug_info` cannot be split.
pub const NO_DEBUG_INFO: &str =
    "the image carries no DWARF (.debug_info); build it with -g to split functions by inlining";

/// The inline evidence of an ELF image (ADR-0046 D11-1).
#[cfg(not(feature = "dwarf"))]
#[must_use]
pub fn inline_evidence(_bytes: &[u8]) -> InlineEvidence {
    InlineEvidence::unavailable("this build of FirmwareSight was made without DWARF support")
}

/// The inline evidence of an ELF image (ADR-0046 D11-1).
#[cfg(feature = "dwarf")]
#[must_use]
pub fn inline_evidence(bytes: &[u8]) -> InlineEvidence {
    match reader::read(bytes) {
        Ok(evidence) => evidence,
        Err(reason) => InlineEvidence::unavailable(reason),
    }
}

#[cfg(feature = "dwarf")]
mod reader {
    use std::borrow::Cow;
    use std::collections::HashMap;

    use firmwaresight_core::domain::inlining::{InlineEvidence, InlineRecords, InlineSite};
    use gimli::{AttributeValue, EndianSlice, RunTimeEndian};
    use object::{Object, ObjectSection, SectionKind};

    use super::{
        MAX_DEBUG_INFO_BYTES, MAX_DEPTH, MAX_DIES, MAX_ORIGIN_HOPS, MAX_RANGES_PER_DIE,
        NO_DEBUG_INFO,
    };

    type R<'a> = EndianSlice<'a, RunTimeEndian>;

    fn unreadable(error: gimli::Error) -> String {
        format!("the DWARF could not be read ({error}); functions are not split by inlining")
    }

    /// A DIE reference as a global `.debug_info` offset, so a reference into another unit resolves too: GCC
    /// puts an LTO build's origins in its early-debug units and the code in its partitions.
    fn global_ref(unit: &gimli::Unit<R<'_>>, value: AttributeValue<R<'_>>) -> Option<usize> {
        match value {
            AttributeValue::UnitRef(offset) => {
                offset.to_debug_info_offset(&unit.header).map(|o| o.0)
            }
            AttributeValue::DebugInfoRef(offset) => Some(offset.0),
            _ => None,
        }
    }

    /// A DIE's address ranges that lie in the image's code. The linker leaves the DWARF of a function it
    /// discarded in place, pointing at address 0 (or another tombstone); on a part whose flash starts at 0
    /// that would look like real code, so a range outside every code section is dropped.
    fn ranges<'a>(
        dwarf: &gimli::Dwarf<R<'a>>,
        unit: &gimli::Unit<R<'a>>,
        entry: &gimli::DebuggingInformationEntry<R<'a>>,
        code: &[(u64, u64)],
    ) -> Result<Vec<(u64, u64)>, String> {
        let mut out = Vec::new();
        let mut iter = dwarf.die_ranges(unit, entry).map_err(unreadable)?;
        while let Some(range) = iter.next().map_err(unreadable)? {
            let in_code = code
                .iter()
                .any(|&(lo, hi)| lo <= range.begin && range.end <= hi);
            if range.end > range.begin && in_code {
                if out.len() == MAX_RANGES_PER_DIE {
                    return Err(format!(
                        "a DWARF entry has more than {MAX_RANGES_PER_DIE} address ranges; functions are not split by inlining"
                    ));
                }
                out.push((range.begin & !1, range.end & !1));
            }
        }
        Ok(out)
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Open {
        /// A function with code (`true`) or an abstract or declared one (`false`).
        Subprogram(bool),
        Inline,
        Other,
    }

    pub(super) fn read(bytes: &[u8]) -> Result<InlineEvidence, String> {
        let file = object::File::parse(bytes)
            .map_err(|error| format!("the ELF could not be read for DWARF ({error})"))?;
        let Some(info) = file.section_by_name(".debug_info") else {
            return Ok(InlineEvidence::unavailable(NO_DEBUG_INFO));
        };
        if info.size() > MAX_DEBUG_INFO_BYTES as u64 {
            return Err(format!(
                ".debug_info is larger than {} MiB; functions are not split by inlining",
                MAX_DEBUG_INFO_BYTES >> 20
            ));
        }
        let endian = if file.is_little_endian() {
            RunTimeEndian::Little
        } else {
            RunTimeEndian::Big
        };
        let load = |id: gimli::SectionId| -> Result<Cow<'_, [u8]>, String> {
            match file.section_by_name(id.name()) {
                None => Ok(Cow::Borrowed(&[][..])),
                Some(section) => {
                    let data = section.uncompressed_data().map_err(|error| {
                        format!("{} could not be decompressed ({error})", id.name())
                    })?;
                    if data.len() > MAX_DEBUG_INFO_BYTES {
                        return Err(format!(
                            "{} is larger than {} MiB; functions are not split by inlining",
                            id.name(),
                            MAX_DEBUG_INFO_BYTES >> 20
                        ));
                    }
                    Ok(data)
                }
            }
        };
        let code: Vec<(u64, u64)> = file
            .sections()
            .filter(|section| section.kind() == SectionKind::Text && section.size() > 0)
            .map(|section| {
                (
                    section.address(),
                    section.address().saturating_add(section.size()),
                )
            })
            .collect();
        let sections = gimli::DwarfSections::load(load)?;
        let dwarf = sections.borrow(|section| EndianSlice::new(section, endian));

        // Pass 1: each function's name and the function it takes its name from, by global offset. Only
        // subprograms and inline sites take part, so the maps stay small next to the DIE count.
        let mut names: HashMap<usize, String> = HashMap::new();
        let mut links: HashMap<usize, usize> = HashMap::new();
        let mut dies = 0u64;
        let mut headers = dwarf.units();
        while let Some(header) = headers.next().map_err(unreadable)? {
            let unit = dwarf.unit(header).map_err(unreadable)?;
            let mut entries = unit.entries();
            while let Some(entry) = entries.next_dfs().map_err(unreadable)? {
                dies += 1;
                if dies > MAX_DIES {
                    return Err(format!(
                        "the DWARF holds more than {MAX_DIES} entries; functions are not split by inlining"
                    ));
                }
                if entry.tag() != gimli::DW_TAG_subprogram
                    && entry.tag() != gimli::DW_TAG_inlined_subroutine
                {
                    continue;
                }
                let Some(global) = entry
                    .offset()
                    .to_debug_info_offset(&unit.header)
                    .map(|offset| offset.0)
                else {
                    continue;
                };
                if let Some(value) = entry.attr_value(gimli::DW_AT_name)
                    && let Ok(name) = dwarf.attr_string(&unit, value)
                {
                    names.insert(global, name.to_string_lossy().into_owned());
                }
                for link in [gimli::DW_AT_abstract_origin, gimli::DW_AT_specification] {
                    if let Some(target) = entry
                        .attr_value(link)
                        .and_then(|value| global_ref(&unit, value))
                    {
                        links.insert(global, target);
                        break;
                    }
                }
            }
        }
        let resolve = |mut at: usize| -> Option<String> {
            for _ in 0..=MAX_ORIGIN_HOPS {
                if let Some(name) = names.get(&at) {
                    return Some(name.clone());
                }
                at = *links.get(&at)?;
            }
            None
        };

        // Pass 2: concrete functions and their outermost inline sites.
        let mut records = InlineRecords {
            subprograms: Vec::new(),
            sites: Vec::new(),
            sites_without_code: 0,
            unresolved_origins: 0,
        };
        let mut headers = dwarf.units();
        while let Some(header) = headers.next().map_err(unreadable)? {
            let unit = dwarf.unit(header).map_err(unreadable)?;
            let mut entries = unit.entries();
            let mut open: Vec<(isize, Open)> = Vec::new();
            while let Some(entry) = entries.next_dfs().map_err(unreadable)? {
                let depth = entry.depth();
                if depth > MAX_DEPTH {
                    return Err(format!(
                        "the DWARF nests deeper than {MAX_DEPTH} entries; functions are not split by inlining"
                    ));
                }
                while open.last().is_some_and(|(d, _)| *d >= depth) {
                    open.pop();
                }
                let tag = entry.tag();
                let kind = if tag == gimli::DW_TAG_subprogram {
                    let code = ranges(&dwarf, &unit, entry, &code)?;
                    let concrete = !code.is_empty();
                    records.subprograms.extend(code);
                    Open::Subprogram(concrete)
                } else if tag == gimli::DW_TAG_inlined_subroutine {
                    // The nearest enclosing function or inline site decides: inside a concrete function
                    // this is an outermost site; inside another site it is nested and already counted;
                    // inside an abstract function it describes no code of this image.
                    let enclosing = open
                        .iter()
                        .rev()
                        .map(|(_, kind)| *kind)
                        .find(|kind| *kind != Open::Other);
                    if enclosing == Some(Open::Subprogram(true)) {
                        let code = ranges(&dwarf, &unit, entry, &code)?;
                        let origin = entry
                            .offset()
                            .to_debug_info_offset(&unit.header)
                            .and_then(|offset| resolve(offset.0));
                        match (origin, code.is_empty()) {
                            (_, true) => records.sites_without_code += 1,
                            (None, false) => records.unresolved_origins += 1,
                            (Some(origin), false) => records.sites.push(InlineSite {
                                origin,
                                ranges: code,
                            }),
                        }
                    }
                    Open::Inline
                } else {
                    Open::Other
                };
                open.push((depth, kind));
            }
        }
        records.subprograms.sort_unstable();
        records.sites.sort_by(|a, b| {
            a.ranges
                .cmp(&b.ranges)
                .then_with(|| a.origin.cmp(&b.origin))
        });
        // One function described by two units gives the same site twice.
        records.sites.dedup();
        Ok(InlineEvidence::Available(records))
    }
}
