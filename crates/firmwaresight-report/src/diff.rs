//! The portable projection of a Core `DiffResult`.
//!
//! This is the shape behind `urn:firmwaresight:schema:diff:2` (ADR-0043 D6), so the same rules that govern the
//! analyze DTO apply here: field declaration order *is* emitted key order, nothing is a `HashMap`,
//! nothing carries a wall-clock timestamp, and nothing carries a host path.
//!
//! Nothing is recomputed here either. Every number, every `Added`/`Removed`/`Changed` label and
//! every unknown reason is read off the Core result, which is the only place diff semantics live
//! (`AGENTS.md` 3). A second implementation of the comparison would be a second thing that can be
//! wrong, and the desktop and CLI would drift from the export.
//!
//! Absence is carried as absence. A row that exists only on one side reports the other side as
//! `null` with a reason, never as `0`, because `0` is a measurement that was not taken here.

use serde::Serialize;

use firmwaresight_core::domain::identity::Fact;

use firmwaresight_core::domain::diff::{
    BindingChange, BookkeepingCounts, BudgetState, ByteChange, ChangeCounts, DiffArtifact,
    DiffBudget, DiffRegion, DiffResult, DiffSection, DiffSideMemory, DiffSymbol, ParentAbsent,
    REGIONS_NOT_STORED_REASON, SectionChange, SymbolChange, SymbolPairing,
};
use firmwaresight_core::domain::lto::LtoEvidence;
use firmwaresight_core::domain::provenance::Freshness;

/// The emitted document's own identity, so a reader can find the schema without side channel.
pub const DIFF_SCHEMA_ID: &str = "urn:firmwaresight:schema:diff:2";

/// The schema major of this document. A semantics change must bump it (`04_TECH/26`). Major 2 (ADR-0043 D6)
/// compares symbols without bookkeeping entries and pairs them in three rounds.
pub const DIFF_SCHEMA_VERSION: u32 = 2;

/// The identity of the frozen major 1, which release bundles written before ADR-0043 carry.
pub const DIFF_SCHEMA_V1_ID: &str = "urn:firmwaresight:schema:diff:1";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffResultDto {
    pub schema: &'static str,
    pub schema_version: u32,
    /// The old build. A diff always names which side is which; two sides are never symmetric.
    pub base: DiffSideDto,
    /// The new build.
    pub target: DiffSideDto,
    pub memory: MemoryDiffDto,
    pub counts: ChangeCountsDto,
    pub unchanged: UnchangedCountsDto,
    /// What the symbol comparison covered and how its pairs were made (ADR-0043 D6).
    pub symbol_comparison: SymbolComparisonDto,
    /// Each side's LTO evidence and the bytes that moved between functions (ADR-0043 D3).
    pub lto: LtoDto,
    pub section_changes: Vec<SectionChangeDto>,
    pub symbol_changes: Vec<SymbolChangeDto>,
    pub object_changes: ObjectChangesDto,
    pub warnings: Vec<DiffWarningDto>,
    /// Baseline freshness (ADR-0044 D6): present only when `--base-commit` or `--target-commit` was given.
    /// Additive within major 2, so a document without it is still a whole major-2 document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freshness: Option<FreshnessPairDto>,
    /// Inline attribution from DWARF (ADR-0046 D11-1): present only when a side has DWARF. Additive within
    /// major 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inlining: Option<crate::inlining::InliningDto>,
    /// Struct and union layout from DWARF (ADR-0046 D11-2): present only when a side has DWARF. Additive
    /// within major 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<crate::layout::LayoutDto>,
    /// Per-function frame sizes from `.debug_frame` (ADR-0046 D11-3): present only when a side has call frame
    /// information. Additive within major 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frames: Option<crate::frames::FramesDto>,
    /// The bytes of LTO partitions by source file, from DWARF (ADR-0049): present only when a side has
    /// partitions and the caller read them. Additive within major 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<crate::sources::SourcesDto>,
}

/// The freshness of each side a commit was expected for.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FreshnessPairDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<FreshnessDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<FreshnessDto>,
}

/// One side's verdict, read off Core's [`Freshness`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FreshnessDto {
    pub expected: String,
    pub verdict: &'static str,
    /// The source the verdict rests on, or `null` when there is none.
    pub basis: Option<&'static str>,
    pub reasons: Vec<String>,
}

impl FreshnessDto {
    #[must_use]
    pub fn from_freshness(freshness: &Freshness) -> Self {
        Self {
            expected: freshness.expected.clone(),
            verdict: freshness.verdict.as_str(),
            basis: freshness.basis.map(|source| source.as_str()),
            reasons: freshness.reasons.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffSideDto {
    pub snapshot_id: String,
    pub artifact: DiffArtifactDto,
    pub memory: DiffSideMemoryDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffArtifactDto {
    pub file_name: String,
    pub sha256: String,
    pub byte_size: u64,
}

/// One side's own two budgets, each with the state it was accounted under.
///
/// The state matters independently of the pair's comparability: `partial` means the number is a
/// floor, and a floor against an exact total is not an exact-against-exact comparison.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffSideMemoryDto {
    /// False when this build has no stored footprint row. That is not a build of zero size.
    pub footprint_row_present: bool,
    pub nonvolatile: SideBudgetDto,
    pub runtime_ram: SideBudgetDto,
    /// Device metadata bytes held out of both budgets, `null` when there is no row to say so.
    pub excluded_metadata_bytes: Option<u64>,
    pub evidence: SideEvidenceDto,
    /// Each memory region's section sum, span and gaps (ADR-0043 D5); `null` with `regionsUnknownReason`
    /// when the side no longer holds section intervals (a stored build).
    pub regions: Option<Vec<RegionDto>>,
    pub regions_unknown_reason: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionDto {
    pub name: String,
    /// `Nonvolatile`, `VolatileRam` or `Unknown`.
    pub kind: String,
    /// The section sum the budgets use; `null` when the occupancy is not exact.
    pub used_bytes: Option<u64>,
    /// From the start of the first charged section to the end of the last, as `--print-memory-usage`
    /// counts; `null` when the occupancy is not exact or nothing is charged.
    pub span_bytes: Option<u64>,
    pub span_start: Option<String>,
    pub span_end: Option<String>,
    /// Holes between charged sections: alignment padding or memory nothing claims.
    pub gaps: Vec<RegionGapDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionGapDto {
    pub address: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolComparisonDto {
    /// Every symbol-table row of each side, bookkeeping included, to reconcile with major 1.
    pub raw_total: SidePairDto<usize>,
    pub excluded: SidePairDto<BookkeepingDto>,
    pub pairing: PairingCountsDto,
    pub binding_change: BindingCountsDto,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SidePairDto<T> {
    pub base: T,
    pub target: T,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookkeepingDto {
    pub mapping: usize,
    pub file: usize,
    pub section: usize,
    /// Symbols defined in a debug section (ADR-0043 A2). Always written; a document written before A2 omits it.
    pub debug: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCountsDto {
    pub exact: usize,
    pub renamed: usize,
    pub clone: usize,
    pub with_fragments: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingCountsDto {
    pub localized: usize,
    pub globalized: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LtoDto {
    pub base: Option<LtoEvidenceDto>,
    pub target: Option<LtoEvidenceDto>,
    pub function_movement: FunctionMovementDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LtoEvidenceDto {
    pub partitions: usize,
    pub renamed_symbols: usize,
    pub objects_outside: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionMovementDto {
    /// Known sizes of functions present only in the base.
    pub removed_bytes: u64,
    /// Removed functions whose size is unknown, left out of `removedBytes`.
    pub removed_unknown: usize,
    /// The sum of positive deltas of paired functions.
    pub grown_bytes: u64,
    /// Paired functions whose size delta is unknown, left out of `grownBytes`.
    pub changed_unknown: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SideBudgetDto {
    /// `exact`, `partial` or `unknown`.
    pub state: &'static str,
    /// Evidence class implied by the state, spelled out so a reader need not infer it.
    pub classification: &'static str,
    /// `null` when the state is `unknown`: the budget exists as a question, not as a number.
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SideEvidenceDto {
    /// Whether a supported linker MAP (GNU ld, armlink or IAR ILINK) is stored for this build. Never inferred.
    pub map_backed: bool,
    pub layout_source: String,
    pub weakest_evidence_basis: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryDiffDto {
    pub nonvolatile: ByteChangeDto,
    pub runtime_ram: ByteChangeDto,
    /// The weaker side caps the whole pair.
    pub comparability: &'static str,
    /// RAM the linker script reserved, a part of `runtimeRam` (ADR-0048): present only when a side has some.
    /// Additive within major 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script_reserve: Option<crate::reserve::ScriptReserveDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ByteChangeDto {
    /// `null` for an addition: the base side held nothing, which is not the same as holding zero.
    pub base: Option<u64>,
    /// `null` for a removal, for the same reason.
    pub target: Option<u64>,
    /// `delta = target - base`, signed, present only when both sides carry a number that fits.
    pub delta: Option<i64>,
    pub comparability: &'static str,
    /// Why there is no delta, or why the delta is weaker than it looks.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeCountsDto {
    pub sections_added: usize,
    pub sections_removed: usize,
    pub sections_changed: usize,
    pub sections_ambiguous: usize,
    pub symbols_added: usize,
    pub symbols_removed: usize,
    pub symbols_changed: usize,
    pub symbols_ambiguous: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnchangedCountsDto {
    pub sections: usize,
    pub symbols: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionChangeDto {
    /// Diff vocabulary: `Added` / `Changed` / `Removed`. Never a Gate state.
    pub change: &'static str,
    pub key: String,
    pub name_known: bool,
    pub ambiguous: bool,
    pub base: Option<SectionRowDto>,
    pub target: Option<SectionRowDto>,
    pub file_size: ByteChangeDto,
    pub memory_size: ByteChangeDto,
    pub differing_fields: Vec<String>,
    pub indeterminate_fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionRowDto {
    /// Row position within this build. Not an identity across builds.
    pub index: i64,
    pub name: Option<String>,
    pub name_unknown_reason: Option<String>,
    pub role: String,
    pub alloc: bool,
    pub write: bool,
    pub execute: bool,
    /// Hex text, because a firmware reader checks an address against a linker script by eye.
    pub virtual_address: Option<String>,
    pub virtual_address_unknown_reason: Option<String>,
    pub load_address: Option<String>,
    pub load_address_unknown_reason: Option<String>,
    /// `null` means no offset was recorded; storage keeps no reason column for it.
    pub file_offset: Option<u64>,
    pub file_size: u64,
    pub memory_size: Option<u64>,
    pub memory_size_unknown_reason: Option<String>,
    pub region: Option<String>,
    pub region_unknown_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolChangeDto {
    pub change: &'static str,
    pub name: String,
    pub name_known: bool,
    pub ambiguous: bool,
    pub kind: String,
    pub binding: String,
    pub base: Option<SymbolRowDto>,
    pub target: Option<SymbolRowDto>,
    pub size: ByteChangeDto,
    pub differing_fields: Vec<String>,
    pub indeterminate_fields: Vec<String>,
    /// `exact`, `renamed`, `clone` or `withFragments`; `null` for an ordinary unpaired row.
    pub pairing: Option<&'static str>,
    /// `none`, `localized` or `globalized`.
    pub binding_change: &'static str,
    pub base_name: Option<String>,
    pub target_name: Option<String>,
    pub clone_of: Option<String>,
    pub base_fragments: Vec<String>,
    pub target_fragments: Vec<String>,
    /// `none`, `base`, `target` or `both`: the side holding fragments but no parent function (ADR-0043 A1).
    pub parent_absent: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolRowDto {
    pub ordinal: i64,
    pub name: Option<String>,
    pub name_unknown_reason: Option<String>,
    /// `null` means no address was recorded; storage keeps no reason column for it.
    pub address: Option<String>,
    pub size: Option<u64>,
    pub size_unknown_reason: Option<String>,
    pub kind: String,
    pub binding: String,
    pub section_ref: String,
}

/// Whether a change can be attributed to an object file or module.
///
/// P2 reports the absence rather than a table: the persisted section and symbol records carry no
/// object-file field, so there is nothing on either side to attribute. `01_PRODUCT/01_PRD_MVP.md`
/// P0-3 asks for this delta only when evidence is sufficient, and here it is not.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectChangesDto {
    pub available: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffWarningDto {
    pub code: String,
    pub message: String,
}

fn hex(value: u64) -> String {
    format!("{value:#x}")
}

fn fact_text<T: Clone>(fact: &Fact<T>) -> (Option<T>, Option<String>) {
    match fact {
        Fact::Known(value) => (Some(value.clone()), None),
        Fact::Unknown { reason } => (None, Some(reason.clone())),
    }
}

fn fact_hex(fact: &Fact<u64>) -> (Option<String>, Option<String>) {
    match fact {
        Fact::Known(value) => (Some(hex(*value)), None),
        Fact::Unknown { reason } => (None, Some(reason.clone())),
    }
}

fn byte_change(change: &ByteChange) -> ByteChangeDto {
    ByteChangeDto {
        base: change.base,
        target: change.target,
        delta: change.delta,
        comparability: change.comparability.label(),
        reason: change.reason.clone(),
    }
}

fn region(row: &DiffRegion) -> RegionDto {
    RegionDto {
        name: row.name.clone(),
        kind: row.kind.clone(),
        used_bytes: row.used_bytes,
        span_bytes: row.span.as_ref().map(|span| span.bytes()),
        span_start: row.span.as_ref().map(|span| hex(span.start)),
        span_end: row.span.as_ref().map(|span| hex(span.end)),
        gaps: row
            .span
            .as_ref()
            .map(|span| {
                span.gaps
                    .iter()
                    .map(|gap| RegionGapDto {
                        address: hex(gap.address),
                        bytes: gap.bytes,
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn bookkeeping(counts: BookkeepingCounts) -> BookkeepingDto {
    BookkeepingDto {
        mapping: counts.mapping,
        file: counts.file,
        section: counts.section,
        debug: counts.debug,
    }
}

fn lto_evidence(evidence: &LtoEvidence) -> LtoEvidenceDto {
    LtoEvidenceDto {
        partitions: evidence.partitions,
        renamed_symbols: evidence.renamed_symbols,
        objects_outside: evidence.objects_outside,
    }
}

/// The JSON spelling of a pairing, shared with the text report.
#[must_use]
pub const fn pairing_label(pairing: SymbolPairing) -> &'static str {
    match pairing {
        SymbolPairing::Exact => "exact",
        SymbolPairing::Renamed => "renamed",
        SymbolPairing::Clone => "clone",
        SymbolPairing::WithFragments => "withFragments",
    }
}

/// The JSON spelling of a missing parent (ADR-0043 A1), shared with the desktop.
#[must_use]
pub const fn parent_absent_label(absent: ParentAbsent) -> &'static str {
    match absent {
        ParentAbsent::None => "none",
        ParentAbsent::Base => "base",
        ParentAbsent::Target => "target",
        ParentAbsent::Both => "both",
    }
}

/// The JSON spelling of a binding change, shared with the text report.
#[must_use]
pub const fn binding_change_label(change: BindingChange) -> &'static str {
    match change {
        BindingChange::None => "none",
        BindingChange::Localized => "localized",
        BindingChange::Globalized => "globalized",
    }
}

fn side_memory(side: &DiffSideMemory, regions: Option<&Vec<DiffRegion>>) -> DiffSideMemoryDto {
    DiffSideMemoryDto {
        regions: regions.map(|rows| rows.iter().map(region).collect()),
        regions_unknown_reason: regions.is_none().then_some(REGIONS_NOT_STORED_REASON),
        footprint_row_present: side.footprint_row_present,
        nonvolatile: side_budget(side.nonvolatile),
        runtime_ram: side_budget(side.runtime_ram),
        excluded_metadata_bytes: side.excluded_metadata_bytes,
        evidence: SideEvidenceDto {
            map_backed: side.evidence.map_backed,
            layout_source: side.evidence.layout_source.clone(),
            weakest_evidence_basis: side.evidence.weakest_basis.clone(),
        },
    }
}

fn side_budget(budget: DiffBudget) -> SideBudgetDto {
    SideBudgetDto {
        state: budget.state.as_str(),
        // Exact is the only state that says every byte is accounted for; a partial total is a
        // floor we derived, and an unknown one is a question. Mirrors `ByteTotal::classification`.
        classification: match budget.state {
            BudgetState::Exact => "observed",
            BudgetState::Partial => "derived",
            BudgetState::Unknown => "unknown",
        },
        bytes: budget.bytes,
    }
}

fn artifact(identity: &DiffArtifact) -> DiffArtifactDto {
    DiffArtifactDto {
        file_name: identity.file_name.clone(),
        sha256: identity.sha256.clone(),
        byte_size: identity.byte_size,
    }
}

fn section_row(row: &DiffSection) -> SectionRowDto {
    let (name, name_reason) = fact_text(&row.name);
    let (virtual_address, virtual_reason) = fact_hex(&row.virtual_address);
    let (load_address, load_reason) = fact_hex(&row.load_address);
    let (memory_size, memory_reason) = fact_text(&row.memory_size);
    let (region, region_reason) = fact_text(&row.region);

    SectionRowDto {
        index: row.index,
        name,
        name_unknown_reason: name_reason,
        role: row.role.clone(),
        alloc: row.alloc,
        write: row.write,
        execute: row.execute,
        virtual_address,
        virtual_address_unknown_reason: virtual_reason,
        load_address,
        load_address_unknown_reason: load_reason,
        file_offset: row.file_offset,
        file_size: row.file_size,
        memory_size,
        memory_size_unknown_reason: memory_reason,
        region,
        region_unknown_reason: region_reason,
    }
}

fn section_change(row: &SectionChange) -> SectionChangeDto {
    SectionChangeDto {
        change: row.change.label(),
        key: row.key.clone(),
        name_known: row.name_known,
        ambiguous: row.ambiguous,
        base: row.base.as_ref().map(section_row),
        target: row.target.as_ref().map(section_row),
        file_size: byte_change(&row.file_size),
        memory_size: byte_change(&row.memory_size),
        differing_fields: row.differing_fields.clone(),
        indeterminate_fields: row.indeterminate_fields.clone(),
    }
}

fn symbol_row(row: &DiffSymbol) -> SymbolRowDto {
    let (name, name_reason) = fact_text(&row.name);
    let (size, size_reason) = fact_text(&row.size);

    SymbolRowDto {
        ordinal: row.ordinal,
        name,
        name_unknown_reason: name_reason,
        address: row.address.map(hex),
        size,
        size_unknown_reason: size_reason,
        kind: row.kind.clone(),
        binding: row.binding.clone(),
        section_ref: row.section_ref.clone(),
    }
}

fn symbol_change(row: &SymbolChange) -> SymbolChangeDto {
    SymbolChangeDto {
        change: row.change.label(),
        name: row.name.clone(),
        name_known: row.name_known,
        ambiguous: row.ambiguous,
        kind: row.kind.clone(),
        binding: row.binding.clone(),
        base: row.base.as_ref().map(symbol_row),
        target: row.target.as_ref().map(symbol_row),
        size: byte_change(&row.size),
        differing_fields: row.differing_fields.clone(),
        indeterminate_fields: row.indeterminate_fields.clone(),
        pairing: row.pairing.map(pairing_label),
        binding_change: binding_change_label(row.binding_change),
        base_name: row.base_name.clone(),
        target_name: row.target_name.clone(),
        clone_of: row.clone_of.clone(),
        base_fragments: row.base_fragments.clone(),
        target_fragments: row.target_fragments.clone(),
        parent_absent: parent_absent_label(row.parent_absent),
    }
}

fn counts(values: &ChangeCounts) -> ChangeCountsDto {
    ChangeCountsDto {
        sections_added: values.sections_added,
        sections_removed: values.sections_removed,
        sections_changed: values.sections_changed,
        sections_ambiguous: values.sections_ambiguous,
        symbols_added: values.symbols_added,
        symbols_removed: values.symbols_removed,
        symbols_changed: values.symbols_changed,
        symbols_ambiguous: values.symbols_ambiguous,
    }
}

impl DiffResultDto {
    /// Project a Core result. This is the only construction path, so no caller can publish a diff
    /// that Core did not compute.
    #[must_use]
    pub fn from_diff(result: &DiffResult) -> Self {
        Self {
            schema: DIFF_SCHEMA_ID,
            schema_version: DIFF_SCHEMA_VERSION,
            base: DiffSideDto {
                snapshot_id: result.base_snapshot_id.clone(),
                artifact: artifact(&result.base_artifact),
                memory: side_memory(&result.memory.base, result.regions_base.as_ref()),
            },
            target: DiffSideDto {
                snapshot_id: result.target_snapshot_id.clone(),
                artifact: artifact(&result.target_artifact),
                memory: side_memory(&result.memory.target, result.regions_target.as_ref()),
            },
            memory: MemoryDiffDto {
                nonvolatile: byte_change(&result.memory.nonvolatile),
                runtime_ram: byte_change(&result.memory.runtime_ram),
                comparability: result.memory.comparability.label(),
                script_reserve: None,
            },
            counts: counts(&result.counts),
            unchanged: UnchangedCountsDto {
                sections: result.unchanged.sections,
                symbols: result.unchanged.symbols,
            },
            symbol_comparison: SymbolComparisonDto {
                raw_total: SidePairDto {
                    base: result.symbol_comparison.raw_total_base,
                    target: result.symbol_comparison.raw_total_target,
                },
                excluded: SidePairDto {
                    base: bookkeeping(result.symbol_comparison.excluded_base),
                    target: bookkeeping(result.symbol_comparison.excluded_target),
                },
                pairing: PairingCountsDto {
                    exact: result.symbol_comparison.exact,
                    renamed: result.symbol_comparison.renamed,
                    clone: result.symbol_comparison.clone,
                    with_fragments: result.symbol_comparison.with_fragments,
                },
                binding_change: BindingCountsDto {
                    localized: result.symbol_comparison.localized,
                    globalized: result.symbol_comparison.globalized,
                },
            },
            lto: LtoDto {
                base: result.lto_base.as_ref().map(lto_evidence),
                target: result.lto_target.as_ref().map(lto_evidence),
                function_movement: FunctionMovementDto {
                    removed_bytes: result.function_movement.removed_bytes,
                    removed_unknown: result.function_movement.removed_unknown,
                    grown_bytes: result.function_movement.grown_bytes,
                    changed_unknown: result.function_movement.changed_unknown,
                },
            },
            section_changes: result.section_changes.iter().map(section_change).collect(),
            symbol_changes: result.symbol_changes.iter().map(symbol_change).collect(),
            object_changes: ObjectChangesDto {
                available: result.attribution.available,
                reason: result.attribution.reason.clone(),
            },
            warnings: result
                .warnings
                .iter()
                .map(|warning| DiffWarningDto {
                    code: warning.code.clone(),
                    message: warning.message.clone(),
                })
                .collect(),
            freshness: None,
            inlining: None,
            layout: None,
            frames: None,
            sources: None,
        }
    }

    /// The same document with the RAM each side's linker script reserved (ADR-0048). Unchanged when neither
    /// side has any.
    #[must_use]
    pub fn with_script_reserve(
        mut self,
        reserve: &firmwaresight_core::domain::script_reserve::ScriptReserveDiff,
    ) -> Self {
        self.memory.script_reserve = crate::reserve::ScriptReserveDto::from_diff(reserve);
        self
    }

    /// The same document with its inline attribution (ADR-0046 D11-1). Unchanged when neither side has DWARF.
    #[must_use]
    pub fn with_inlining(
        mut self,
        inlining: &firmwaresight_core::domain::inlining::InlineDiff,
    ) -> Self {
        self.inlining = crate::inlining::InliningDto::from_diff(inlining);
        self
    }

    /// The same document with its struct and union layout comparison (ADR-0046 D11-2). Unchanged when
    /// neither side has DWARF.
    #[must_use]
    pub fn with_layout(mut self, layout: &firmwaresight_core::domain::layout::LayoutDiff) -> Self {
        self.layout = crate::layout::LayoutDto::from_diff(layout);
        self
    }

    /// The same document with its frame comparison (ADR-0046 D11-3). Unchanged when neither side has call
    /// frame information.
    #[must_use]
    pub fn with_frames(mut self, frames: &firmwaresight_core::domain::frames::FrameDiff) -> Self {
        self.frames = crate::frames::FramesDto::from_diff(frames);
        self
    }

    /// The same document with its LTO partitions compared by source file (ADR-0049). Unchanged when neither
    /// side has partitions.
    #[must_use]
    pub fn with_sources(
        mut self,
        sources: &firmwaresight_core::domain::sources::SourceDiff,
    ) -> Self {
        self.sources = crate::sources::SourcesDto::from_diff(sources);
        self
    }

    /// The same document with the freshness of the sides a commit was expected for (ADR-0044 D6). With
    /// neither side it is unchanged.
    #[must_use]
    pub fn with_freshness(mut self, base: Option<&Freshness>, target: Option<&Freshness>) -> Self {
        if base.is_some() || target.is_some() {
            self.freshness = Some(FreshnessPairDto {
                base: base.map(FreshnessDto::from_freshness),
                target: target.map(FreshnessDto::from_freshness),
            });
        }
        self
    }
}
