//! RAM the linker script reserved, for a stored build (ADR-0048 D4). No migration: the store keeps the
//! sections, the regions (migration 0009), the object rows (0007), the symbols and which adapter read the MAP.
//!
//! It keeps neither a section's charge nor the MAP's `*fill*` rows. The charges are computed again by Core
//! from the stored sections and regions, so no accounting rule is written here. Without the fill rows, the
//! symbols alone confirm, and a build that kept no mapping symbols is unknown.

use rusqlite::{OptionalExtension, params};

use crate::Database;
use crate::error::StorageError;
use crate::query::read_err;
use firmwaresight_core::domain::diff::{DiffSection, DiffSnapshotInput};
use firmwaresight_core::domain::identity::Fact;
use firmwaresight_core::domain::memory::{
    LayoutSource, MemoryFootprint, MemoryLayout, MemoryRegion, RegionKind,
};
use firmwaresight_core::domain::script_reserve::{
    ObjectRow, ReserveEvidence, ScriptReserve, SymbolMarks, find,
};
use firmwaresight_core::domain::section::{Section, SectionFlags, SectionRole};

/// The label the writer stores: the role's `Debug` text.
fn role(label: &str) -> Result<SectionRole, StorageError> {
    [
        SectionRole::Code,
        SectionRole::ReadOnlyData,
        SectionRole::InitializedData,
        SectionRole::UninitializedData,
        SectionRole::Debug,
        SectionRole::Note,
        SectionRole::SymbolTable,
        SectionRole::StringTable,
        SectionRole::ArmAttribute,
        SectionRole::Other,
        SectionRole::Unknown,
    ]
    .into_iter()
    .find(|role| format!("{role:?}") == label)
    .ok_or_else(|| StorageError::Invariant {
        detail: format!("unrecognized stored section role {label:?}"),
    })
}

fn section(stored: &DiffSection) -> Result<Section, StorageError> {
    Ok(Section {
        index: usize::try_from(stored.index).unwrap_or_default(),
        name: stored.name.clone(),
        role: role(&stored.role)?,
        flags: SectionFlags {
            alloc: stored.alloc,
            execute: stored.execute,
            write: stored.write,
            ..SectionFlags::default()
        },
        virtual_address: stored.virtual_address.clone(),
        load_address: stored.load_address.clone(),
        file_offset: stored
            .file_offset
            .map_or_else(|| Fact::unknown("not stored"), Fact::known),
        file_size: stored.file_size,
        memory_size: stored.memory_size.clone(),
        region: stored.region.clone(),
    })
}

/// The section index in a stored symbol's section reference, the `Debug` text of `SymbolSectionRef::Index`.
fn section_index(stored: &str) -> Option<usize> {
    stored
        .strip_prefix("Index(")?
        .strip_suffix(')')?
        .parse()
        .ok()
}

impl Database {
    /// The RAM the linker script of a stored build reserved. `input` is what [`Database::load_diff_input`]
    /// returned for the same snapshot, so its sections and symbols are not read a second time.
    ///
    /// # Errors
    ///
    /// As [`Database::load_diff_input`].
    pub fn script_reserve(&self, input: &DiffSnapshotInput) -> Result<ScriptReserve, StorageError> {
        let build_id = self
            .build_id_for_snapshot(&input.snapshot_id)?
            .ok_or_else(|| StorageError::NotFound {
                id: input.snapshot_id.clone(),
            })?;
        let map_parser: Option<String> = self
            .connection()
            .query_row(
                "SELECT parser_id FROM artifacts WHERE build_id = ?1 AND kind = 'Map'",
                params![build_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(read_err)?;
        let layout = self.stored_layout(&build_id)?;
        if map_parser.is_some() && layout.is_none() {
            return Ok(ScriptReserve::Unknown {
                reason: "the build was stored before its memory regions were kept".to_owned(),
            });
        }
        let sections = input
            .sections
            .iter()
            .map(section)
            .collect::<Result<Vec<_>, _>>()?;
        let footprint = MemoryFootprint::compute(&sections, &layout.unwrap_or_default());
        let stored_rows = self.object_contributions(&build_id)?;
        let rows: Vec<_> = stored_rows
            .iter()
            .map(|(row, _)| ObjectRow {
                output_section: row.output_section.as_deref(),
                range: (row.address, row.size),
            })
            .collect();
        let mut symbols = SymbolMarks::default();
        for symbol in &input.symbols {
            symbols.add(
                symbol.name.value().map(String::as_str),
                section_index(&symbol.section_ref),
                symbol.address,
                symbol.size.value().copied(),
            );
        }
        Ok(find(&ReserveEvidence {
            map_parser: map_parser.as_deref(),
            contributions: &footprint.contributions,
            object_rows: &rows,
            symbols: &symbols,
            fill: None,
        }))
    }

    /// The region table a stored build was charged against, or `None` when the build predates it.
    fn stored_layout(&self, build_id: &str) -> Result<Option<MemoryLayout>, StorageError> {
        let source: Option<String> = self
            .connection()
            .query_row(
                "SELECT layout_source FROM region_usage_sets WHERE build_id = ?1",
                params![build_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(read_err)?;
        let Some(source) = source else {
            return Ok(None);
        };
        let source = [
            LayoutSource::ProjectConfig,
            LayoutSource::MapMemoryConfiguration,
            LayoutSource::None,
        ]
        .into_iter()
        .find(|known| known.as_label() == source)
        .ok_or_else(|| StorageError::Invariant {
            detail: format!("unrecognized stored layout source {source:?}"),
        })?;
        let mut stmt = self
            .connection()
            .prepare(
                "SELECT name, kind, origin, capacity_bytes FROM region_usage
                  WHERE build_id = ?1 ORDER BY ordinal",
            )
            .map_err(read_err)?;
        let rows = stmt
            .query_map(params![build_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                ))
            })
            .map_err(read_err)?;
        let mut regions = Vec::new();
        for row in rows {
            let (name, kind, origin, capacity) = row.map_err(read_err)?;
            let mut region = MemoryRegion::new(
                name,
                origin as u64,
                capacity
                    .and_then(|bytes| u64::try_from(bytes).ok())
                    .unwrap_or(0),
                "",
                "",
            );
            region.kind = match kind.as_str() {
                "nonvolatile" => RegionKind::Nonvolatile,
                "volatile_ram" => RegionKind::VolatileRam,
                "unknown" => RegionKind::Unknown,
                other => {
                    return Err(StorageError::Invariant {
                        detail: format!("unrecognized stored region kind {other:?}"),
                    });
                }
            };
            regions.push(region);
        }
        if source == LayoutSource::MapMemoryConfiguration {
            // GNU ld closes every table with `*default*`, the whole address space with no attributes. Region
            // usage leaves it out, and without it a section outside every region would look charged by its
            // flags instead of unknown.
            regions.push(MemoryRegion::new("*default*", 0, u64::MAX, "", ""));
        }
        Ok(Some(MemoryLayout { regions, source }))
    }
}
