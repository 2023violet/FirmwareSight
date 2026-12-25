//! DWARF evidence: inline records (ADR-0046 P1, P2, P4; slice D11-1), struct and union layout (D11-2),
//! per-function frame sizes from `.debug_frame` (D11-3), and the source file each address was written in
//! (ADR-0049), which is read only for a build whose MAP lists LTO partitions.
//!
//! `gimli` is used here and nowhere else, behind the `dwarf` feature. Core receives plain facts
//! ([`InlineEvidence`], [`LayoutEvidence`], [`FrameEvidence`]): address ranges, names, offsets and sizes,
//! never a `gimli` type. Every limit below that is exceeded, and every read that fails, makes the evidence
//! unavailable with a reason. It never fails the analysis, and it is never reported as "no inlining", "no
//! padding" or "no frame". The facts come from one parse of the ELF, and each fails on its own: a limit the
//! inline pass hits leaves the layout and the frames readable, and so on. Frames need only `.debug_frame`,
//! which a library built without `-g` may carry for its own code, so they do not wait for `.debug_info`.

use firmwaresight_core::domain::frames::FrameEvidence;
use firmwaresight_core::domain::inlining::InlineEvidence;
use firmwaresight_core::domain::layout::LayoutEvidence;
use firmwaresight_core::domain::sources::SourceEvidence;

/// The largest `.debug_info` read, after decompression.
pub const MAX_DEBUG_INFO_BYTES: usize = 64 << 20;
/// The most DIEs read across all units.
pub const MAX_DIES: u64 = 4_000_000;
/// The deepest DIE nesting followed.
pub const MAX_DEPTH: isize = 256;
/// The most address ranges read for one DIE.
pub const MAX_RANGES_PER_DIE: usize = 4096;
/// The most `abstract_origin` / `specification` links followed to name one function.
pub const MAX_ORIGIN_HOPS: usize = 8;
/// The most typedef, qualifier and array links followed to size one member. Past it the size is unknown.
pub const MAX_TYPE_HOPS: usize = 32;
/// The most frame description entries read from `.debug_frame`.
pub const MAX_FDES: usize = 1_000_000;
/// The most call frame rows read for one FDE.
pub const MAX_ROWS_PER_FDE: usize = 65_536;
/// The most call frame entry bytes run across all FDEs. Each FDE runs its CIE's initial instructions again,
/// so a large CIE shared by many FDEs would otherwise cost far more than the section's size.
pub const MAX_CFI_WORK_BYTES: usize = 256 << 20;

/// Why an image without `.debug_info` cannot be split.
pub const NO_DEBUG_INFO: &str =
    "the image carries no DWARF (.debug_info); build it with -g to split functions by inlining";
/// Why an image without `.debug_info` has no layout.
pub const NO_DEBUG_INFO_LAYOUT: &str =
    "the image carries no DWARF (.debug_info); build it with -g to see struct and union layout";
/// Why an image without `.debug_frame` has no frame sizes.
pub const NO_DEBUG_FRAME: &str = "the image carries no call frame information (.debug_frame); build it with -g to see frame sizes";
/// Why the LTO partitions of an image without `.debug_info` are not split.
pub const NO_DEBUG_INFO_SOURCES: &str = "the image carries no DWARF (.debug_info); build it with -g to split LTO partitions by source file";
/// What a build of FirmwareSight without the `dwarf` feature says.
pub const NOT_BUILT_IN: &str = "this build of FirmwareSight was made without DWARF support";

/// The DWARF facts of one image, read from one parse of the ELF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwarfEvidence {
    pub inlining: InlineEvidence,
    pub layout: LayoutEvidence,
    pub frames: FrameEvidence,
}

/// The DWARF evidence of an ELF image (ADR-0046 D11-1, D11-2, D11-3).
#[cfg(not(feature = "dwarf"))]
#[must_use]
pub fn evidence(_bytes: &[u8]) -> DwarfEvidence {
    DwarfEvidence {
        inlining: InlineEvidence::unavailable(NOT_BUILT_IN),
        layout: LayoutEvidence::unavailable(NOT_BUILT_IN),
        frames: FrameEvidence::unavailable(NOT_BUILT_IN),
    }
}

/// The DWARF evidence of an ELF image (ADR-0046 D11-1, D11-2, D11-3).
#[cfg(feature = "dwarf")]
#[must_use]
pub fn evidence(bytes: &[u8]) -> DwarfEvidence {
    reader::read(bytes)
}

/// The source file each address of an ELF image was written in (ADR-0049). Read on its own, after the MAP says
/// that the build has LTO partitions: no other build pays for it.
#[cfg(feature = "dwarf")]
#[must_use]
pub fn source_evidence(bytes: &[u8]) -> SourceEvidence {
    reader::read_sources(bytes)
}

/// The source file each address of an ELF image was written in (ADR-0049).
#[cfg(not(feature = "dwarf"))]
#[must_use]
pub fn source_evidence(_bytes: &[u8]) -> SourceEvidence {
    SourceEvidence::unavailable(NOT_BUILT_IN)
}

/// The inline evidence of an ELF image (ADR-0046 D11-1).
#[must_use]
pub fn inline_evidence(bytes: &[u8]) -> InlineEvidence {
    evidence(bytes).inlining
}

/// The struct and union layout evidence of an ELF image (ADR-0046 D11-2).
#[must_use]
pub fn layout_evidence(bytes: &[u8]) -> LayoutEvidence {
    evidence(bytes).layout
}

/// The frame evidence of an ELF image (ADR-0046 D11-3).
#[must_use]
pub fn frame_evidence(bytes: &[u8]) -> FrameEvidence {
    evidence(bytes).frames
}

#[cfg(feature = "dwarf")]
mod reader {
    use std::borrow::Cow;
    use std::collections::HashMap;

    use firmwaresight_core::domain::inlining::{InlineEvidence, InlineRecords, InlineSite};
    use firmwaresight_core::domain::layout::{
        Aggregate, LayoutEvidence, LayoutRecords, MemberRecord, TypeRecord,
    };
    use firmwaresight_core::domain::sources::SourceEvidence;
    use gimli::{AttributeValue, EndianSlice, RunTimeEndian};
    use object::{Object, ObjectSection, SectionKind};

    use firmwaresight_core::domain::frames::FrameEvidence;

    use super::{
        DwarfEvidence, MAX_DEBUG_INFO_BYTES, MAX_DEPTH, MAX_DIES, MAX_ORIGIN_HOPS,
        MAX_RANGES_PER_DIE, MAX_TYPE_HOPS, NO_DEBUG_INFO, NO_DEBUG_INFO_LAYOUT,
        NO_DEBUG_INFO_SOURCES,
    };

    mod sources;

    type R<'a> = EndianSlice<'a, RunTimeEndian>;

    /// What each fact says when it cannot be had.
    const INLINE: &str = "functions are not split by inlining";
    const LAYOUT: &str = "struct and union layout is not available";

    fn unreadable(error: gimli::Error) -> String {
        format!("the DWARF could not be read ({error}); {INLINE}")
    }

    fn layout_unreadable(error: gimli::Error) -> String {
        format!("the DWARF could not be read ({error}); {LAYOUT}")
    }

    /// Why the sections could not be loaded, worded for each fact.
    enum LoadError {
        NoDebugInfo,
        Elf(String),
        Decompress(&'static str, String),
        TooLarge(&'static str),
    }

    impl LoadError {
        fn reason(&self, consequence: &str, no_debug_info: &str) -> String {
            match self {
                Self::NoDebugInfo => no_debug_info.to_owned(),
                Self::Elf(error) => format!("the ELF could not be read for DWARF ({error})"),
                Self::Decompress(name, error) => {
                    format!("{name} could not be decompressed ({error})")
                }
                Self::TooLarge(name) => format!(
                    "{name} is larger than {} MiB; {consequence}",
                    MAX_DEBUG_INFO_BYTES >> 20
                ),
            }
        }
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
    /// discarded in place, pointing at address 0 (or another tombstone), so a range outside every code
    /// section is dropped. Where code starts at 0, [`function_ranges`] drops the rest.
    fn ranges<'a>(
        dwarf: &gimli::Dwarf<R<'a>>,
        unit: &gimli::Unit<R<'a>>,
        entry: &gimli::DebuggingInformationEntry<R<'a>>,
        code: &[(u64, u64)],
        consequence: &str,
    ) -> Result<Vec<(u64, u64)>, String> {
        let unreadable =
            |error: gimli::Error| format!("the DWARF could not be read ({error}); {consequence}");
        let mut out = Vec::new();
        let mut iter = dwarf.die_ranges(unit, entry).map_err(unreadable)?;
        while let Some(range) = iter.next().map_err(unreadable)? {
            let in_code = code
                .iter()
                .any(|&(lo, hi)| lo <= range.begin && range.end <= hi);
            if range.end > range.begin && in_code {
                if out.len() == MAX_RANGES_PER_DIE {
                    return Err(format!(
                        "a DWARF entry has more than {MAX_RANGES_PER_DIE} address ranges; {consequence}"
                    ));
                }
                out.push((range.begin & !1, range.end & !1));
            }
        }
        Ok(out)
    }

    /// A function's address ranges, or none when the linker discarded it.
    ///
    /// The linker leaves the DWARF of a function it discarded in place, moved to address 0. On a part whose
    /// memory starts there it would claim the vector table and live code, so a function with a range that
    /// begins at 0 has no code. Its inline sites have to go with it: DWARF 5 states them relative to that 0,
    /// so they do not start at 0 themselves.
    fn function_ranges<'a>(
        dwarf: &gimli::Dwarf<R<'a>>,
        unit: &gimli::Unit<R<'a>>,
        entry: &gimli::DebuggingInformationEntry<R<'a>>,
        code: &[(u64, u64)],
        consequence: &str,
    ) -> Result<Vec<(u64, u64)>, String> {
        let mut out = ranges(dwarf, unit, entry, code, consequence)?;
        if out.iter().any(|(begin, _)| *begin == 0) {
            out.clear();
        }
        Ok(out)
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Open {
        /// A function with code (`true`), or an abstract, declared or discarded one (`false`).
        Subprogram(bool),
        Inline,
        Other,
    }

    fn endian(file: &object::File<'_>) -> RunTimeEndian {
        if file.is_little_endian() {
            RunTimeEndian::Little
        } else {
            RunTimeEndian::Big
        }
    }

    /// The image's code sections, as address ranges.
    fn code(file: &object::File<'_>) -> Vec<(u64, u64)> {
        file.sections()
            .filter(|section| section.kind() == SectionKind::Text && section.size() > 0)
            .map(|section| {
                (
                    section.address(),
                    section.address().saturating_add(section.size()),
                )
            })
            .collect()
    }

    /// The image's DWARF sections, decompressed where they are compressed.
    fn load<'a>(file: &object::File<'a>) -> Result<gimli::DwarfSections<Cow<'a, [u8]>>, LoadError> {
        let info = file
            .section_by_name(".debug_info")
            .ok_or(LoadError::NoDebugInfo)?;
        if info.size() > MAX_DEBUG_INFO_BYTES as u64 {
            return Err(LoadError::TooLarge(".debug_info"));
        }
        gimli::DwarfSections::load(|id| match file.section_by_name(id.name()) {
            None => Ok(Cow::Borrowed(&[][..])),
            Some(section) => {
                let data = section
                    .uncompressed_data()
                    .map_err(|error| LoadError::Decompress(id.name(), error.to_string()))?;
                if data.len() > MAX_DEBUG_INFO_BYTES {
                    return Err(LoadError::TooLarge(id.name()));
                }
                Ok(data)
            }
        })
    }

    pub(super) fn read_sources(bytes: &[u8]) -> SourceEvidence {
        let read = || {
            let file = object::File::parse(bytes).map_err(|error| {
                LoadError::Elf(error.to_string()).reason(sources::SOURCES, NO_DEBUG_INFO_SOURCES)
            })?;
            let sections = load(&file)
                .map_err(|error| error.reason(sources::SOURCES, NO_DEBUG_INFO_SOURCES))?;
            let dwarf = sections.borrow(|section| EndianSlice::new(section, endian(&file)));
            sources::records(&dwarf, &file, &code(&file))
        };
        read().map_or_else(SourceEvidence::unavailable, SourceEvidence::Available)
    }

    pub(super) fn read(bytes: &[u8]) -> DwarfEvidence {
        let file = match object::File::parse(bytes) {
            Ok(file) => file,
            Err(error) => {
                let error = LoadError::Elf(error.to_string());
                return DwarfEvidence {
                    inlining: InlineEvidence::unavailable(error.reason(INLINE, NO_DEBUG_INFO)),
                    layout: LayoutEvidence::unavailable(error.reason(LAYOUT, NO_DEBUG_INFO_LAYOUT)),
                    frames: FrameEvidence::unavailable(error.reason(cfi::FRAMES, NO_DEBUG_INFO)),
                };
            }
        };
        let endian = endian(&file);
        let code = code(&file);
        let frames = cfi::evidence(&file, endian, &code);
        let failed = |error: LoadError| DwarfEvidence {
            inlining: InlineEvidence::unavailable(error.reason(INLINE, NO_DEBUG_INFO)),
            layout: LayoutEvidence::unavailable(error.reason(LAYOUT, NO_DEBUG_INFO_LAYOUT)),
            frames: frames.clone(),
        };
        let sections = match load(&file) {
            Ok(sections) => sections,
            Err(error) => return failed(error),
        };
        let dwarf = sections.borrow(|section| EndianSlice::new(section, endian));
        DwarfEvidence {
            frames,
            inlining: match inline_records(&dwarf, &code) {
                Ok(records) => InlineEvidence::Available(records),
                Err(reason) => InlineEvidence::unavailable(reason),
            },
            layout: match layout::records(&dwarf, file.is_little_endian()) {
                Ok(records) => LayoutEvidence::Available(records),
                Err(reason) => LayoutEvidence::unavailable(reason),
            },
        }
    }

    fn inline_records(
        dwarf: &gimli::Dwarf<R<'_>>,
        code: &[(u64, u64)],
    ) -> Result<InlineRecords, String> {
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
                    let code = function_ranges(dwarf, &unit, entry, code, INLINE)?;
                    let concrete = !code.is_empty();
                    records.subprograms.extend(code);
                    Open::Subprogram(concrete)
                } else if tag == gimli::DW_TAG_inlined_subroutine {
                    // The nearest enclosing function or inline site decides: inside a concrete function
                    // this is an outermost site; inside another site it is nested and already counted;
                    // inside an abstract or discarded function it describes no code of this image.
                    let enclosing = open
                        .iter()
                        .rev()
                        .map(|(_, kind)| *kind)
                        .find(|kind| *kind != Open::Other);
                    if enclosing == Some(Open::Subprogram(true)) {
                        let code = ranges(dwarf, &unit, entry, code, INLINE)?;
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
        Ok(records)
    }

    mod layout {
        //! Struct and union layout (ADR-0046 D11-2). One pass over every unit records each type DIE a
        //! member's size can depend on, and each struct and union definition with its members. Sizes are
        //! resolved after the pass, by global `.debug_info` offset, so a type another unit defines resolves
        //! too.

        use std::collections::HashMap;

        use super::{
            Aggregate, AttributeValue, LAYOUT, LayoutRecords, MAX_DEPTH, MAX_DIES, MAX_TYPE_HOPS,
            MemberRecord, R, TypeRecord, global_ref, layout_unreadable,
        };

        /// What a type DIE says about its size.
        enum Node {
            Size(u64),
            /// A typedef or a qualifier: the size of the type it refers to.
            Alias(usize),
            /// The element's size times every dimension's count. A dimension without a count is unknown,
            /// and so is the array.
            Array {
                element: Option<usize>,
                counts: Vec<Option<u64>>,
            },
            /// A declaration, a function type, a size DWARF gives as an expression.
            Unsized,
        }

        /// Where a member is, as DWARF gives it.
        enum Location {
            Absent,
            Bytes(u64),
            /// An expression other than a single `DW_OP_plus_uconst`, or a form that is not a constant.
            Unknown,
        }

        struct Member {
            name: Option<String>,
            type_ref: Option<usize>,
            location: Location,
            data_bit_offset: Option<u64>,
            bit_size: Option<u64>,
            /// DWARF 2–4 bitfields: the offset from the storage unit's most significant bit.
            bit_offset: Option<u64>,
            /// DWARF 2–4 bitfields: the storage unit's size.
            byte_size: Option<u64>,
        }

        struct Pending {
            kind: Aggregate,
            global: usize,
            tag: Option<String>,
            size: Option<u64>,
            members: Vec<Member>,
        }

        #[derive(Clone, Copy)]
        enum Open {
            /// A struct or union definition: its index in the pending list.
            Aggregate(usize),
            /// An array type: its global offset.
            Array(usize),
            Other,
        }

        fn location(value: Option<AttributeValue<R<'_>>>, encoding: gimli::Encoding) -> Location {
            let Some(value) = value else {
                return Location::Absent;
            };
            if let AttributeValue::Exprloc(expression) = value {
                let mut operations = expression.operations(encoding);
                return match (operations.next(), operations.next()) {
                    (Ok(Some(gimli::Operation::PlusConstant { value })), Ok(None)) => {
                        Location::Bytes(value)
                    }
                    _ => Location::Unknown,
                };
            }
            value
                .udata_value()
                .map_or(Location::Unknown, Location::Bytes)
        }

        /// A flag attribute that is set: `DW_FORM_flag_present`, or `DW_FORM_flag` with a non-zero value.
        fn flag(entry: &gimli::DebuggingInformationEntry<R<'_>>, name: gimli::DwAt) -> bool {
            matches!(entry.attr_value(name), Some(AttributeValue::Flag(true)))
        }

        fn udata(
            entry: &gimli::DebuggingInformationEntry<R<'_>>,
            name: gimli::DwAt,
        ) -> Option<u64> {
            entry.attr_value(name).and_then(|value| value.udata_value())
        }

        /// One array dimension's element count: `DW_AT_count`, or the bounds (C's lower bound is 0).
        fn count(entry: &gimli::DebuggingInformationEntry<R<'_>>) -> Option<u64> {
            if let Some(count) = udata(entry, gimli::DW_AT_count) {
                return Some(count);
            }
            let upper = entry.attr_value(gimli::DW_AT_upper_bound)?;
            // `int a[0]`: GCC writes an upper bound of -1.
            if matches!(upper, AttributeValue::Sdata(-1)) {
                return Some(0);
            }
            let upper = upper.udata_value()?;
            let lower = match entry.attr_value(gimli::DW_AT_lower_bound) {
                None => 0,
                Some(value) => value.udata_value()?,
            };
            upper.checked_sub(lower)?.checked_add(1)
        }

        /// A type's size in bytes, following at most [`MAX_TYPE_HOPS`] links in all, so a cycle ends.
        fn size(nodes: &HashMap<usize, Node>, at: usize) -> Option<u64> {
            fn walk(
                nodes: &HashMap<usize, Node>,
                mut at: usize,
                budget: &mut usize,
            ) -> Option<u64> {
                loop {
                    *budget = budget.checked_sub(1)?;
                    match nodes.get(&at)? {
                        Node::Size(size) => return Some(*size),
                        Node::Alias(next) => at = *next,
                        Node::Array { element, counts } => {
                            if counts.is_empty() {
                                return None;
                            }
                            let mut total = walk(nodes, (*element)?, budget)?;
                            for count in counts {
                                total = total.checked_mul((*count)?)?;
                            }
                            return Some(total);
                        }
                        Node::Unsized => return None,
                    }
                }
            }
            let mut budget = MAX_TYPE_HOPS;
            walk(nodes, at, &mut budget)
        }

        /// A member's offset and size in bits.
        ///
        /// A bitfield is placed by `DW_AT_data_bit_offset` (DWARF 4+), or by `DW_AT_bit_offset` inside its
        /// storage unit (DWARF 2–4), counted from that unit's most significant bit, so the byte order
        /// decides. A union member without a location is at 0, as DWARF allows; a struct member without one
        /// is unknown.
        fn place(
            member: &Member,
            kind: Aggregate,
            nodes: &HashMap<usize, Node>,
            little_endian: bool,
        ) -> MemberRecord {
            let type_size = member.type_ref.and_then(|at| size(nodes, at));
            let start = match member.location {
                Location::Bytes(bytes) => bytes.checked_mul(8),
                Location::Absent if kind == Aggregate::Union => Some(0),
                Location::Absent | Location::Unknown => None,
            };
            let (offset_bits, size_bits) = match member.bit_size {
                None => (start, type_size.and_then(|bytes| bytes.checked_mul(8))),
                Some(bits) => {
                    let offset = match (member.data_bit_offset, member.bit_offset) {
                        (Some(offset), _) => Some(offset),
                        (None, Some(from_msb)) => {
                            let storage_bits = member
                                .byte_size
                                .or(type_size)
                                .and_then(|bytes| bytes.checked_mul(8));
                            let unit_start = match member.location {
                                Location::Absent => Some(0),
                                _ => start,
                            };
                            match (unit_start, storage_bits) {
                                (Some(unit_start), Some(storage_bits)) if little_endian => {
                                    unit_start
                                        .checked_add(storage_bits)
                                        .and_then(|v| v.checked_sub(from_msb))
                                        .and_then(|v| v.checked_sub(bits))
                                }
                                (Some(unit_start), Some(_)) => unit_start.checked_add(from_msb),
                                _ => None,
                            }
                        }
                        (None, None) => None,
                    };
                    (offset, Some(bits))
                }
            };
            MemberRecord {
                name: member.name.clone(),
                offset_bits,
                size_bits,
                bitfield: member.bit_size.is_some(),
            }
        }

        #[allow(clippy::too_many_lines)]
        pub(super) fn records(
            dwarf: &gimli::Dwarf<R<'_>>,
            little_endian: bool,
        ) -> Result<LayoutRecords, String> {
            let mut nodes: HashMap<usize, Node> = HashMap::new();
            let mut pending: Vec<Pending> = Vec::new();
            // Every named typedef and what it refers to, in DIE order, and every qualifier's target: an
            // anonymous type takes the first typedef that reaches it, through qualifiers, so
            // `typedef volatile struct { … } regs_t;` names the struct.
            let mut typedefs: Vec<(usize, String)> = Vec::new();
            let mut qualifiers: HashMap<usize, usize> = HashMap::new();
            let mut dies = 0u64;
            let mut headers = dwarf.units();
            while let Some(header) = headers.next().map_err(layout_unreadable)? {
                let unit = dwarf.unit(header).map_err(layout_unreadable)?;
                let encoding = unit.encoding();
                let mut entries = unit.entries();
                let mut open: Vec<(isize, Open)> = Vec::new();
                while let Some(entry) = entries.next_dfs().map_err(layout_unreadable)? {
                    dies += 1;
                    if dies > MAX_DIES {
                        return Err(format!(
                            "the DWARF holds more than {MAX_DIES} entries; {LAYOUT}"
                        ));
                    }
                    let depth = entry.depth();
                    if depth > MAX_DEPTH {
                        return Err(format!(
                            "the DWARF nests deeper than {MAX_DEPTH} entries; {LAYOUT}"
                        ));
                    }
                    while open.last().is_some_and(|(d, _)| *d >= depth) {
                        open.pop();
                    }
                    let parent = open
                        .last()
                        .filter(|(d, _)| *d == depth - 1)
                        .map(|(_, kind)| *kind);
                    let Some(global) = entry
                        .offset()
                        .to_debug_info_offset(&unit.header)
                        .map(|offset| offset.0)
                    else {
                        open.push((depth, Open::Other));
                        continue;
                    };
                    let name = || {
                        entry
                            .attr_value(gimli::DW_AT_name)
                            .and_then(|value| dwarf.attr_string(&unit, value).ok())
                            .map(|name| name.to_string_lossy().into_owned())
                    };
                    let type_ref = || {
                        entry
                            .attr_value(gimli::DW_AT_type)
                            .and_then(|value| global_ref(&unit, value))
                    };
                    let tag = entry.tag();
                    let mut kind = Open::Other;
                    match tag {
                        gimli::DW_TAG_structure_type
                        | gimli::DW_TAG_union_type
                        | gimli::DW_TAG_class_type => {
                            let declaration = flag(entry, gimli::DW_AT_declaration);
                            let size = udata(entry, gimli::DW_AT_byte_size);
                            nodes.insert(
                                global,
                                match (declaration, size) {
                                    (false, Some(size)) => Node::Size(size),
                                    _ => Node::Unsized,
                                },
                            );
                            // A C++ class is sized for its members' sake but not listed: D11-2 lays
                            // out structs and unions.
                            if !declaration && tag != gimli::DW_TAG_class_type {
                                kind = Open::Aggregate(pending.len());
                                pending.push(Pending {
                                    kind: if tag == gimli::DW_TAG_union_type {
                                        Aggregate::Union
                                    } else {
                                        Aggregate::Struct
                                    },
                                    global,
                                    tag: name(),
                                    size,
                                    members: Vec::new(),
                                });
                            }
                        }
                        gimli::DW_TAG_base_type | gimli::DW_TAG_enumeration_type => {
                            nodes.insert(
                                global,
                                udata(entry, gimli::DW_AT_byte_size)
                                    .map_or(Node::Unsized, Node::Size),
                            );
                        }
                        gimli::DW_TAG_pointer_type
                        | gimli::DW_TAG_reference_type
                        | gimli::DW_TAG_rvalue_reference_type
                        | gimli::DW_TAG_ptr_to_member_type => {
                            let size = udata(entry, gimli::DW_AT_byte_size)
                                .unwrap_or(u64::from(encoding.address_size));
                            nodes.insert(global, Node::Size(size));
                        }
                        gimli::DW_TAG_typedef => match type_ref() {
                            Some(target) => {
                                if let Some(name) = name() {
                                    typedefs.push((target, name));
                                }
                                nodes.insert(global, Node::Alias(target));
                            }
                            None => {
                                nodes.insert(global, Node::Unsized);
                            }
                        },
                        gimli::DW_TAG_const_type
                        | gimli::DW_TAG_volatile_type
                        | gimli::DW_TAG_restrict_type
                        | gimli::DW_TAG_atomic_type
                        | gimli::DW_TAG_immutable_type
                        | gimli::DW_TAG_packed_type
                        | gimli::DW_TAG_shared_type => {
                            let target = type_ref();
                            if let Some(target) = target {
                                qualifiers.insert(global, target);
                            }
                            nodes.insert(global, target.map_or(Node::Unsized, Node::Alias));
                        }
                        gimli::DW_TAG_array_type => {
                            nodes.insert(
                                global,
                                match udata(entry, gimli::DW_AT_byte_size) {
                                    Some(size) => Node::Size(size),
                                    None => Node::Array {
                                        element: type_ref(),
                                        counts: Vec::new(),
                                    },
                                },
                            );
                            kind = Open::Array(global);
                        }
                        gimli::DW_TAG_subrange_type => {
                            if let Some(Open::Array(array)) = parent
                                && let Some(Node::Array { counts, .. }) = nodes.get_mut(&array)
                            {
                                counts.push(count(entry));
                            }
                        }
                        // A static data member (DWARF 2–4) is a declaration and takes no space.
                        gimli::DW_TAG_member if flag(entry, gimli::DW_AT_declaration) => {}
                        // A C++ base class occupies bytes like a member: laid out as one named `(base)`,
                        // so its bytes are not taken for padding.
                        gimli::DW_TAG_member | gimli::DW_TAG_inheritance => {
                            if let Some(Open::Aggregate(index)) = parent {
                                pending[index].members.push(Member {
                                    name: if tag == gimli::DW_TAG_inheritance {
                                        Some("(base)".to_owned())
                                    } else {
                                        name()
                                    },
                                    type_ref: type_ref(),
                                    location: location(
                                        entry.attr_value(gimli::DW_AT_data_member_location),
                                        encoding,
                                    ),
                                    data_bit_offset: udata(entry, gimli::DW_AT_data_bit_offset),
                                    bit_size: udata(entry, gimli::DW_AT_bit_size),
                                    bit_offset: udata(entry, gimli::DW_AT_bit_offset),
                                    byte_size: udata(entry, gimli::DW_AT_byte_size),
                                });
                            }
                        }
                        gimli::DW_TAG_subroutine_type | gimli::DW_TAG_unspecified_type => {
                            nodes.insert(global, Node::Unsized);
                        }
                        _ => {}
                    }
                    open.push((depth, kind));
                }
            }
            let mut named: HashMap<usize, String> = HashMap::new();
            for (target, name) in typedefs {
                let mut at = target;
                for _ in 0..MAX_TYPE_HOPS {
                    match qualifiers.get(&at) {
                        Some(next) => at = *next,
                        None => break,
                    }
                }
                named.entry(at).or_insert(name);
            }
            let types = pending
                .iter()
                .map(|pending| TypeRecord {
                    kind: pending.kind,
                    typedef: if pending.tag.is_none() {
                        named.get(&pending.global).cloned()
                    } else {
                        None
                    },
                    tag: pending.tag.clone(),
                    size: pending.size,
                    members: pending
                        .members
                        .iter()
                        .map(|member| place(member, pending.kind, &nodes, little_endian))
                        .collect(),
                })
                .collect();
            Ok(LayoutRecords { types })
        }
    }

    /// Frame sizes from `.debug_frame` (ADR-0046 D11-3).
    mod cfi {
        use firmwaresight_core::domain::frames::{
            FdeFrame, FdeRecord, FrameEvidence, FrameRecords,
        };
        use gimli::{
            BaseAddresses, CfaRule, CieOrFde, DebugFrame, RunTimeEndian, UnwindContext,
            UnwindSection,
        };
        use object::{Object, ObjectSection};

        use super::super::{
            MAX_CFI_WORK_BYTES, MAX_DEBUG_INFO_BYTES, MAX_FDES, MAX_ROWS_PER_FDE, NO_DEBUG_FRAME,
        };

        /// What the frames say when they cannot be had.
        pub(in super::super) const FRAMES: &str = "frame sizes are not available";

        fn unreadable(error: gimli::Error) -> String {
            format!("the call frame information could not be read ({error}); {FRAMES}")
        }

        /// The frame evidence of a parsed ELF. `code` is the image's code sections, as for inlining.
        pub(in super::super) fn evidence(
            file: &object::File<'_>,
            endian: RunTimeEndian,
            code: &[(u64, u64)],
        ) -> FrameEvidence {
            let Some(section) = file.section_by_name(".debug_frame") else {
                return FrameEvidence::unavailable(NO_DEBUG_FRAME);
            };
            let data = match section.uncompressed_data() {
                Ok(data) => data,
                Err(error) => {
                    return FrameEvidence::unavailable(format!(
                        ".debug_frame could not be decompressed ({error})"
                    ));
                }
            };
            if data.len() > MAX_DEBUG_INFO_BYTES {
                return FrameEvidence::unavailable(format!(
                    ".debug_frame is larger than {} MiB; {FRAMES}",
                    MAX_DEBUG_INFO_BYTES >> 20
                ));
            }
            let address_size = if file.is_64() { 8 } else { 4 };
            match records(&data, endian, address_size, code) {
                Ok(records) => FrameEvidence::Available(records),
                Err(reason) => FrameEvidence::unavailable(reason),
            }
        }

        fn records(
            data: &[u8],
            endian: RunTimeEndian,
            address_size: u8,
            code: &[(u64, u64)],
        ) -> Result<FrameRecords, String> {
            let mut section = DebugFrame::new(data, endian);
            section.set_address_size(address_size);
            let bases = BaseAddresses::default();
            let mut context = Box::new(UnwindContext::new());
            let mut entries = section.entries(&bases);
            let (mut fdes, mut outside_code, mut at_zero, mut read, mut work) =
                (Vec::new(), 0u64, 0u64, 0usize, 0usize);
            while let Some(entry) = entries.next().map_err(unreadable)? {
                let CieOrFde::Fde(partial) = entry else {
                    continue;
                };
                read += 1;
                if read > MAX_FDES {
                    return Err(format!(
                        ".debug_frame holds more than {MAX_FDES} entries; {FRAMES}"
                    ));
                }
                let fde = partial
                    .parse(|section, bases, offset| section.cie_from_offset(bases, offset))
                    .map_err(unreadable)?;
                work = work
                    .saturating_add(fde.cie().entry_len())
                    .saturating_add(fde.entry_len());
                if work > MAX_CFI_WORK_BYTES {
                    return Err(format!(
                        "the call frame entries hold more than {} MiB of instructions to run; {FRAMES}",
                        MAX_CFI_WORK_BYTES >> 20
                    ));
                }
                let start = fde.initial_address() & !1;
                let end = fde.initial_address().saturating_add(fde.len()) & !1;
                // The linker leaves the FDE of a function it discarded pointing at 0 (or another
                // tombstone); only code inside a code section counts, as for inlining.
                let in_code = code.iter().any(|&(lo, hi)| lo <= start && end <= hi);
                if end <= start || !in_code {
                    outside_code += 1;
                    continue;
                }
                // Where code starts at 0, a discarded function's FDE lies inside it, as for inlining. It
                // would give its frame to a function there.
                if start == 0 {
                    at_zero += 1;
                    continue;
                }
                let mut table = fde
                    .rows(&section, &bases, &mut context)
                    .map_err(unreadable)?;
                // The stack pointer is the register the CFA is defined by at the function's entry, for
                // every ABI. A row on another register means a frame pointer took over.
                let (mut entry_register, mut largest, mut unknown, mut frame_pointer, mut rows) =
                    (None, None::<i64>, false, false, 0usize);
                while let Some(row) = table.next_row().map_err(unreadable)? {
                    rows += 1;
                    if rows > MAX_ROWS_PER_FDE {
                        return Err(format!(
                            "an FDE has more than {MAX_ROWS_PER_FDE} rows; {FRAMES}"
                        ));
                    }
                    match row.cfa() {
                        CfaRule::RegisterAndOffset { register, offset } => {
                            let stack_pointer = *entry_register.get_or_insert(*register);
                            if *register == stack_pointer {
                                largest = Some(largest.map_or(*offset, |held| held.max(*offset)));
                            } else {
                                frame_pointer = true;
                            }
                        }
                        CfaRule::Expression(_) => unknown = true,
                    }
                }
                let frame = match largest.map(u64::try_from) {
                    Some(Ok(bytes)) if !unknown => FdeFrame::Bytes(bytes),
                    _ => FdeFrame::Unknown,
                };
                fdes.push(FdeRecord {
                    start,
                    end,
                    frame,
                    frame_pointer,
                });
            }
            Ok(FrameRecords {
                fdes,
                outside_code,
                at_zero,
            })
        }
    }
}
