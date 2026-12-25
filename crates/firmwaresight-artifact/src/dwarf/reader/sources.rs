//! Which compile unit each byte was written in (ADR-0049). One pass over every unit records the addresses of
//! each concrete function, of every inline site in it at every depth, and of each variable at a fixed
//! address. The unit is where the chain of `abstract_origin` and `specification` links ends: GCC keeps an LTO
//! build's definitions in early-debug units named by source file, and its code in partition units named
//! `<artificial>`.

use std::collections::HashMap;

use firmwaresight_core::domain::sources::{SourcePiece, SourceRecords, SourceUnit};
use object::{Object, ObjectSymbol, SymbolKind};

use super::{AttributeValue, MAX_DEPTH, MAX_DIES, MAX_ORIGIN_HOPS, Open, R, global_ref, ranges};

pub(super) const SOURCES: &str = "LTO partitions are not split by source file";

/// The name GCC gives a unit it made itself, such as an LTO partition. It names no file.
const ARTIFICIAL: &[u8] = b"<artificial>";
/// A link to a DIE that cannot be followed: no unit holds this offset.
const NOWHERE: usize = usize::MAX;

/// A piece whose unit is still a DIE to start from: its own global offset.
struct Found {
    begin: u64,
    end: u64,
    level: u32,
    at: usize,
}

/// The size the symbol table gives the object at each address: DWARF gives a variable's address, and its size
/// only through its type.
fn object_sizes(file: &object::File<'_>) -> HashMap<u64, u64> {
    let mut sizes: HashMap<u64, u64> = HashMap::new();
    for symbol in file.symbols() {
        if symbol.kind() == SymbolKind::Data && symbol.size() > 0 {
            let size = sizes.entry(symbol.address()).or_default();
            *size = (*size).max(symbol.size());
        }
    }
    sizes
}

/// A variable's address, when its location is one fixed address and nothing else.
fn fixed_address(
    dwarf: &gimli::Dwarf<R<'_>>,
    unit: &gimli::Unit<R<'_>>,
    entry: &gimli::DebuggingInformationEntry<R<'_>>,
) -> Option<u64> {
    let AttributeValue::Exprloc(expression) = entry.attr_value(gimli::DW_AT_location)? else {
        return None;
    };
    let mut operations = expression.operations(unit.encoding());
    let address = match operations.next().ok()?? {
        gimli::Operation::Address { address } => address,
        gimli::Operation::AddressIndex { index } => dwarf.address(unit, index).ok()?,
        _ => return None,
    };
    matches!(operations.next(), Ok(None)).then_some(address)
}

pub(super) fn records(
    dwarf: &gimli::Dwarf<R<'_>>,
    file: &object::File<'_>,
    code: &[(u64, u64)],
) -> Result<SourceRecords, String> {
    let unreadable =
        |error: gimli::Error| format!("the DWARF could not be read ({error}); {SOURCES}");
    let sizes = object_sizes(file);
    let mut records = SourceRecords::default();
    // Every unit's extent in `.debug_info`, in order, with its index in `records.units` when it names a file.
    let mut extents: Vec<(usize, usize, Option<usize>)> = Vec::new();
    let mut links: HashMap<usize, usize> = HashMap::new();
    let mut found: Vec<Found> = Vec::new();
    let mut dies = 0u64;
    let mut headers = dwarf.units();
    while let Some(header) = headers.next().map_err(unreadable)? {
        let start = header.debug_info_offset().map(|offset| offset.0);
        let length = header.length_including_self();
        let unit = dwarf.unit(header).map_err(unreadable)?;
        if let Some(start) = start {
            let named = unit
                .name
                .filter(|name| !name.is_empty() && name.slice() != ARTIFICIAL)
                .map(|name| {
                    records.units.push(SourceUnit {
                        name: name.to_string_lossy().into_owned(),
                        comp_dir: unit.comp_dir.map(|dir| dir.to_string_lossy().into_owned()),
                    });
                    records.units.len() - 1
                });
            extents.push((start, start.saturating_add(length), named));
        }
        let mut entries = unit.entries();
        // The level is that of the innermost open function or inline site.
        let mut open: Vec<(isize, Open, u32)> = Vec::new();
        while let Some(entry) = entries.next_dfs().map_err(unreadable)? {
            dies += 1;
            if dies > MAX_DIES {
                return Err(format!(
                    "the DWARF holds more than {MAX_DIES} entries; {SOURCES}"
                ));
            }
            let depth = entry.depth();
            if depth > MAX_DEPTH {
                return Err(format!(
                    "the DWARF nests deeper than {MAX_DEPTH} entries; {SOURCES}"
                ));
            }
            while open.last().is_some_and(|(d, _, _)| *d >= depth) {
                open.pop();
            }
            let tag = entry.tag();
            let function = tag == gimli::DW_TAG_subprogram;
            let inlined = tag == gimli::DW_TAG_inlined_subroutine;
            if !function && !inlined && tag != gimli::DW_TAG_variable {
                continue;
            }
            let Some(at) = entry
                .offset()
                .to_debug_info_offset(&unit.header)
                .map(|offset| offset.0)
            else {
                continue;
            };
            if let Some(value) = entry
                .attr_value(gimli::DW_AT_abstract_origin)
                .or_else(|| entry.attr_value(gimli::DW_AT_specification))
            {
                links.insert(at, global_ref(&unit, value).unwrap_or(NOWHERE));
            }
            if function {
                let mut code = ranges(dwarf, &unit, entry, code, SOURCES)?;
                // The linker leaves the DWARF of a function it discarded in place, moved to address 0. On a
                // part whose memory starts there it would claim the vector table. Its inline sites have to
                // go with it: DWARF 5 states them relative to that 0, so they do not start at 0 themselves.
                if code.iter().any(|(begin, _)| *begin == 0) {
                    code.clear();
                }
                open.push((depth, Open::Subprogram(!code.is_empty()), 0));
                found.extend(code.into_iter().map(|(begin, end)| Found {
                    begin,
                    end,
                    level: 0,
                    at,
                }));
            } else if inlined {
                // Inside an abstract function a site describes no code of this image.
                let Some(level) = open
                    .last()
                    .filter(|(_, kind, _)| *kind != Open::Subprogram(false))
                    .map(|(_, _, level)| level + 1)
                else {
                    continue;
                };
                open.push((depth, Open::Inline, level));
                for (begin, end) in ranges(dwarf, &unit, entry, code, SOURCES)? {
                    found.push(Found {
                        begin,
                        end,
                        level,
                        at,
                    });
                }
            } else if let Some(address) = fixed_address(dwarf, &unit, entry)
                // A discarded variable, as above.
                && address != 0
                && let Some(size) = sizes.get(&address)
            {
                found.push(Found {
                    begin: address,
                    end: address.saturating_add(*size),
                    level: 0,
                    at,
                });
            }
        }
    }

    let unit_of = |mut at: usize| -> Option<usize> {
        for _ in 0..=MAX_ORIGIN_HOPS {
            match links.get(&at) {
                Some(next) => at = *next,
                None => {
                    let after = extents.partition_point(|(start, _, _)| *start <= at);
                    let (_, end, named) = extents.get(after.checked_sub(1)?)?;
                    return named.filter(|_| at < *end);
                }
            }
        }
        None
    };
    records.pieces = found
        .into_iter()
        .map(|piece| SourcePiece {
            begin: piece.begin,
            end: piece.end,
            level: piece.level,
            unit: unit_of(piece.at),
        })
        .collect();
    // One function described by two units gives the same piece twice.
    records.pieces.sort_unstable();
    records.pieces.dedup();
    Ok(records)
}
