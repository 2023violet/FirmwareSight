//! Pairing the symbols of two builds (ADR-0043 D1, D2).
//!
//! Bookkeeping symbols (ARM mapping symbols, FILE and SECTION entries, and since A2 every symbol defined in
//! one of that side's debug sections) are counted and left out. Each side's
//! fragments (`f.part.0`, `f.cold`) are folded into their parent when the parent is on that side. What remains
//! is paired in three rounds, each seeing only what the rounds before it left:
//!
//! 1. exact: (name, kind, binding);
//! 2. binding change: (name, kind), unique on both sides' whole comparable set;
//! 3. rename: (name before `.lto_priv.N`, kind), unique on both sides' whole comparable set.
//!
//! A key that repeats is never paired by guesswork: its rows stay unpaired and ambiguous. A clone
//! (`.isra.N`, `.constprop.N`) is never paired with the function it was cloned from.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::identity::Fact;
use crate::domain::section::SectionRole;
use crate::domain::symbol::{SuffixClass, is_mapping_symbol_name, read_suffixes};

use super::{
    BindingChange, BookkeepingCounts, ByteChange, ChangeKind, Comparability, DiffSection,
    DiffSymbol, ParentAbsent, SymbolChange, SymbolComparison, SymbolPairing, compare_values,
};

/// One comparable symbol of one side, with any fragments folded into it.
#[derive(Debug, Clone)]
struct Entry {
    /// The parent row, its size replaced by parent plus fragments when fragments were folded.
    symbol: DiffSymbol,
    name: String,
    fragments: Vec<String>,
    /// The name this side's symbol table actually holds for the row. A round-4 group without a plain parent
    /// has none: its row is named by the stem, and its symbols are listed as fragments (review of D10a-3).
    own_name: Option<String>,
}

impl Entry {
    fn reading(&self) -> crate::domain::symbol::SuffixReading<'_> {
        read_suffixes(&self.name)
    }
}

/// What one side contributes after bookkeeping is removed.
struct Side {
    entries: Vec<Entry>,
    nameless: Vec<DiffSymbol>,
    excluded: BookkeepingCounts,
    raw_total: usize,
}

/// The header indices of one side's debug sections (ADR-0043 A2). The role is the one the ELF reader stored, so a
/// build stored before A2 is read the same way. A section that is only not allocated is not one of them: GNU ld
/// writes an empty output section such as `.spim` without `SHF_ALLOC`, and its boundary symbols are real.
fn debug_sections(sections: &[DiffSection]) -> BTreeSet<i64> {
    sections
        .iter()
        .filter(|section| SectionRole::from_name(&section.role) == Some(SectionRole::Debug))
        .map(|section| section.index)
        .collect()
}

/// The section header index a symbol is defined relative to, from its stored reference (`Index(n)`). `Undefined`,
/// `Absolute` and `Unknown` name no section.
fn section_index(section_ref: &str) -> Option<i64> {
    section_ref
        .strip_prefix("Index(")?
        .strip_suffix(')')?
        .parse()
        .ok()
}

/// Which bookkeeping counter a symbol belongs to, if any. D1's three kinds are decided first, so the
/// `.debug_info` SECTION symbol stays a `section`; only then does a debug section claim it (A2).
fn bookkeeping(symbol: &DiffSymbol, debug: &BTreeSet<i64>) -> Option<fn(&mut BookkeepingCounts)> {
    match symbol.kind.as_str() {
        "File" => Some(|counts| counts.file += 1),
        "Section" => Some(|counts| counts.section += 1),
        _ if symbol
            .name
            .value()
            .is_some_and(|name| is_mapping_symbol_name(name)) =>
        {
            Some(|counts| counts.mapping += 1)
        }
        _ if section_index(&symbol.section_ref).is_some_and(|index| debug.contains(&index)) => {
            Some(|counts| counts.debug += 1)
        }
        _ => None,
    }
}

fn split(rows: &[DiffSymbol], sections: &[DiffSection]) -> Side {
    let debug = debug_sections(sections);
    let mut excluded = BookkeepingCounts::default();
    let mut named = Vec::new();
    let mut nameless = Vec::new();
    for row in rows {
        if let Some(count) = bookkeeping(row, &debug) {
            count(&mut excluded);
            continue;
        }
        match row.name.value() {
            Some(name) => named.push((name.clone(), row.clone())),
            None => nameless.push(row.clone()),
        }
    }
    Side {
        entries: fold_fragments(named),
        nameless,
        excluded,
        raw_total: rows.len(),
    }
}

/// Fold each fragment into its parent on the same side, when exactly one non-fragment symbol of the same
/// kind carries the parent's name (before any rename). A fragment with no such parent stays a row of its own.
fn fold_fragments(named: Vec<(String, DiffSymbol)>) -> Vec<Entry> {
    let mut folded_into: Vec<Option<usize>> = vec![None; named.len()];
    {
        let mut parents: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (index, (name, symbol)) in named.iter().enumerate() {
            let reading = read_suffixes(name);
            if reading.class != SuffixClass::Fragment {
                parents
                    .entry((reading.pre_rename, &symbol.kind))
                    .or_default()
                    .push(index);
            }
        }
        for (index, (name, symbol)) in named.iter().enumerate() {
            let reading = read_suffixes(name);
            if reading.class != SuffixClass::Fragment {
                continue;
            }
            if let Some([parent]) = parents
                .get(&(reading.stem, symbol.kind.as_str()))
                .map(Vec::as_slice)
            {
                folded_into[index] = Some(*parent);
            }
        }
    }
    let mut entries: Vec<Option<Entry>> = named
        .into_iter()
        .map(|(name, symbol)| {
            Some(Entry {
                symbol,
                own_name: Some(name.clone()),
                name,
                fragments: Vec::new(),
            })
        })
        .collect();
    for (index, parent) in folded_into.iter().enumerate() {
        let Some(parent) = *parent else { continue };
        let fragment = entries[index].take().expect("a fragment is folded once");
        let target = entries[parent]
            .as_mut()
            .expect("a parent is never a fragment");
        target.symbol.size = match (target.symbol.size.value(), fragment.symbol.size.value()) {
            (Some(a), Some(b)) => Fact::known(a.saturating_add(*b)),
            _ => Fact::unknown("the function or one of its fragments records no size"),
        };
        target.fragments.push(fragment.name);
    }
    entries
        .into_iter()
        .flatten()
        .map(|mut entry| {
            entry.fragments.sort();
            entry
        })
        .collect()
}

fn count_by<'a, K: Ord>(entries: &'a [Entry], key: impl Fn(&'a Entry) -> K) -> BTreeMap<K, usize> {
    let mut counts = BTreeMap::new();
    for entry in entries {
        *counts.entry(key(entry)).or_insert(0) += 1;
    }
    counts
}

/// How often one key occurs on each side's whole comparable set, and the target row that holds it (the last
/// one, which is the only one whenever `target` is 1). One table per round replaces a count per side and a
/// separate target index, so each row costs one lookup instead of three (PERF-04).
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    base: usize,
    target: usize,
    target_row: usize,
}

fn tally<'a, K: Ord>(
    base: &'a [Entry],
    target: &'a [Entry],
    key: impl Fn(&'a Entry) -> K,
) -> BTreeMap<K, Tally> {
    let mut tallies: BTreeMap<K, Tally> = BTreeMap::new();
    for entry in base {
        tallies.entry(key(entry)).or_default().base += 1;
    }
    for (row, entry) in target.iter().enumerate() {
        let tally = tallies.entry(key(entry)).or_default();
        tally.target += 1;
        tally.target_row = row;
    }
    tallies
}

// The keys borrow from the entry. A tuple of `&str` orders exactly as the same tuple of `String`, so every map
// below iterates in the order it did when the keys were owned copies (PERF-04), without allocating three strings
// per row per round.
fn exact_key(entry: &Entry) -> (&str, &str, &str) {
    (&entry.name, &entry.symbol.kind, &entry.symbol.binding)
}

fn name_key(entry: &Entry) -> (&str, &str) {
    (&entry.name, &entry.symbol.kind)
}

fn rename_key(entry: &Entry) -> (&str, &str) {
    (read_suffixes(&entry.name).pre_rename, &entry.symbol.kind)
}

/// [`diff_symbols_in`] for two sides with no sections, so no symbol sits in a debug section.
#[cfg(test)]
pub(super) fn diff_symbols(
    base: &[DiffSymbol],
    target: &[DiffSymbol],
) -> (Vec<SymbolChange>, usize, SymbolComparison) {
    diff_symbols_in(base, &[], target, &[])
}

/// Compare the symbols of two builds. Each side's sections say which of its symbols sit in a debug section
/// (ADR-0043 A2). Returns the changed rows, how many pairs were identical, and the accounting of what was
/// compared.
pub(super) fn diff_symbols_in(
    base: &[DiffSymbol],
    base_sections: &[DiffSection],
    target: &[DiffSymbol],
    target_sections: &[DiffSection],
) -> (Vec<SymbolChange>, usize, SymbolComparison) {
    let base = split(base, base_sections);
    let target = split(target, target_sections);
    let mut comparison = SymbolComparison {
        raw_total_base: base.raw_total,
        raw_total_target: target.raw_total,
        excluded_base: base.excluded,
        excluded_target: target.excluded,
        ..SymbolComparison::default()
    };
    let mut rows = Vec::new();
    let mut unchanged = 0_usize;
    let mut pairs: Vec<(usize, usize, SymbolPairing)> = Vec::new();
    let mut base_open = vec![true; base.entries.len()];
    let mut target_open = vec![true; target.entries.len()];
    let mut base_ambiguous = vec![false; base.entries.len()];
    let mut target_ambiguous = vec![false; target.entries.len()];

    // Round 1: (name, kind, binding). A repeated key is ambiguous and goes no further.
    let exact = tally(&base.entries, &target.entries, exact_key);
    for (b, entry) in base.entries.iter().enumerate() {
        let found = exact[&exact_key(entry)];
        let (in_base, in_target) = (found.base, found.target);
        if in_base == 1 && in_target == 1 {
            let t = found.target_row;
            pairs.push((b, t, SymbolPairing::Exact));
            base_open[b] = false;
            target_open[t] = false;
        } else if in_base > 1 || in_target > 1 {
            base_ambiguous[b] = true;
            base_open[b] = false;
        }
    }
    for (t, entry) in target.entries.iter().enumerate() {
        // A key repeated on either side leaves every row of it ambiguous.
        let found = exact[&exact_key(entry)];
        let repeats = found.target > 1 || found.base > 1;
        if target_open[t] && repeats {
            target_ambiguous[t] = true;
            target_open[t] = false;
        }
    }

    // Round 2: (name, kind), unique on both whole sets; the binding differs, or round 1 would have paired it.
    let binding_ambiguity = pair_round(
        &base.entries,
        &target.entries,
        &mut base_open,
        &mut target_open,
        name_key,
        |_, _| true,
        SymbolPairing::Exact,
        &mut pairs,
    );
    for b in binding_ambiguity.0 {
        base_ambiguous[b] = true;
        base_open[b] = false;
    }
    for t in binding_ambiguity.1 {
        target_ambiguous[t] = true;
        target_open[t] = false;
    }

    // Round 3: the name before `.lto_priv.N`, unique on both whole sets, at least one side renamed.
    let rename_ambiguity = pair_round(
        &base.entries,
        &target.entries,
        &mut base_open,
        &mut target_open,
        rename_key,
        |b, t| b.reading().renamed || t.reading().renamed,
        SymbolPairing::Renamed,
        &mut pairs,
    );
    for b in rename_ambiguity.0 {
        base_ambiguous[b] = true;
        base_open[b] = false;
    }
    for t in rename_ambiguity.1 {
        target_ambiguous[t] = true;
        target_open[t] = false;
    }

    // Review of D10a-1: ambiguity is symmetric. A row left open whose (name, kind) or pre-rename name is held by
    // an ambiguous row on the other side may be that row's counterpart, so "added" or "removed" would claim more
    // than the evidence does. It is ambiguous too.
    fn ambiguous_keys<'a>(
        entries: &'a [Entry],
        ambiguous: &[bool],
    ) -> BTreeSet<(&'a str, &'a str)> {
        let mut keys = BTreeSet::new();
        for (entry, flagged) in entries.iter().zip(ambiguous) {
            if *flagged {
                keys.insert(name_key(entry));
                keys.insert(rename_key(entry));
            }
        }
        keys
    }
    let base_keys = ambiguous_keys(&base.entries, &base_ambiguous);
    let target_keys = ambiguous_keys(&target.entries, &target_ambiguous);
    for (b, entry) in base.entries.iter().enumerate() {
        if base_open[b]
            && (target_keys.contains(&name_key(entry)) || target_keys.contains(&rename_key(entry)))
        {
            base_ambiguous[b] = true;
            base_open[b] = false;
        }
    }
    for (t, entry) in target.entries.iter().enumerate() {
        if target_open[t]
            && (base_keys.contains(&name_key(entry)) || base_keys.contains(&rename_key(entry)))
        {
            target_ambiguous[t] = true;
            target_open[t] = false;
        }
    }

    // Round 4 (ADR-0043 A1): a function and its fragments, paired across sides when one side lost the parent.
    // LTO can inline a parent away and keep only its split-off body (`f` in the base, only `f.part.0` in the
    // target). Each side's still-open rows are grouped by parent stem and merged into "parent with fragments";
    // the groups pair only when one side lacks its parent and neither side holds more than one plain `f`.
    let mut merged: Vec<(Entry, Entry, ParentAbsent)> = Vec::new();
    {
        let base_plain = count_by(&base.entries, plain_key);
        let target_plain = count_by(&target.entries, plain_key);
        let base_groups = open_groups(&base.entries, &base_open);
        let target_groups = open_groups(&target.entries, &target_open);
        for (key, b_rows) in &base_groups {
            let Some(t_rows) = target_groups.get(key) else {
                continue;
            };
            let plain_in = |entries: &[Entry], rows: &[usize]| {
                rows.iter()
                    .filter(|&&i| entries[i].reading().class == SuffixClass::Plain)
                    .count()
            };
            let (b_plain, t_plain) = (
                plain_in(&base.entries, b_rows),
                plain_in(&target.entries, t_rows),
            );
            let whole = |counts: &BTreeMap<Option<(&str, &str)>, usize>| {
                counts.get(&Some(*key)).copied().unwrap_or(0)
            };
            if b_plain > 1 || t_plain > 1 || whole(&base_plain) > 1 || whole(&target_plain) > 1 {
                continue;
            }
            if b_plain == 1 && t_plain == 1 {
                continue;
            }
            let absent = match (b_plain, t_plain) {
                (0, 0) => ParentAbsent::Both,
                (0, _) => ParentAbsent::Base,
                _ => ParentAbsent::Target,
            };
            merged.push((
                merge_group(&base.entries, b_rows, key.0),
                merge_group(&target.entries, t_rows, key.0),
                absent,
            ));
            for &b in b_rows {
                base_open[b] = false;
            }
            for &t in t_rows {
                target_open[t] = false;
            }
        }
    }

    // The pairs of rounds 1 to 3 are read in place, then the merged round-4 groups, in the order they were made.
    let paired = pairs
        .into_iter()
        .map(|(b, t, round)| {
            (
                &base.entries[b],
                &target.entries[t],
                round,
                ParentAbsent::None,
            )
        })
        .chain(
            merged
                .iter()
                .map(|(b, t, absent)| (b, t, SymbolPairing::WithFragments, *absent)),
        );
    for (base_entry, target_entry, round, absent) in paired {
        let row = pair(base_entry, target_entry, round, absent);
        // A round-4 pair was not made by name: it counts only under "with fragments".
        match (row.pairing, absent) {
            (_, ParentAbsent::Base | ParentAbsent::Target | ParentAbsent::Both) => {}
            (Some(SymbolPairing::Renamed), _) => comparison.renamed += 1,
            _ => comparison.exact += 1,
        }
        if !row.base_fragments.is_empty() || !row.target_fragments.is_empty() {
            comparison.with_fragments += 1;
        }
        match row.binding_change {
            BindingChange::Localized => comparison.localized += 1,
            BindingChange::Globalized => comparison.globalized += 1,
            BindingChange::None => {}
        }
        if row.differing_fields.is_empty() && row.indeterminate_fields.is_empty() {
            unchanged += 1;
        } else {
            rows.push(row);
        }
    }

    for (b, entry) in base.entries.iter().enumerate() {
        if base_open[b] || base_ambiguous[b] {
            let row = unpaired(ChangeKind::Removed, entry, base_ambiguous[b]);
            if row.pairing == Some(SymbolPairing::Clone) {
                comparison.clone += 1;
            }
            rows.push(row);
        }
    }
    for (t, entry) in target.entries.iter().enumerate() {
        if target_open[t] || target_ambiguous[t] {
            let row = unpaired(ChangeKind::Added, entry, target_ambiguous[t]);
            if row.pairing == Some(SymbolPairing::Clone) {
                comparison.clone += 1;
            }
            rows.push(row);
        }
    }
    for symbol in &base.nameless {
        rows.push(unnamed(ChangeKind::Removed, symbol));
    }
    for symbol in &target.nameless {
        rows.push(unnamed(ChangeKind::Added, symbol));
    }

    sort_symbols(&mut rows);
    (rows, unchanged, comparison)
}

/// Pair the still-open rows whose `key` is unique on each side's whole comparable set and still open on both.
/// Returns the open rows whose key the other side also has open but which could not be paired because the key
/// repeats: those are ambiguous, not added or removed.
#[allow(clippy::too_many_arguments)]
fn pair_round<'a, K: Ord + Clone>(
    base: &'a [Entry],
    target: &'a [Entry],
    base_open: &mut [bool],
    target_open: &mut [bool],
    key: impl Fn(&'a Entry) -> K,
    admit: impl Fn(&Entry, &Entry) -> bool,
    round: SymbolPairing,
    pairs: &mut Vec<(usize, usize, SymbolPairing)>,
) -> (Vec<usize>, Vec<usize>) {
    let counts = tally(base, target, &key);
    let mut open_target: BTreeMap<K, Vec<usize>> = BTreeMap::new();
    for (t, entry) in target.iter().enumerate() {
        if target_open[t] {
            open_target.entry(key(entry)).or_default().push(t);
        }
    }
    let mut ambiguous_base = Vec::new();
    let mut ambiguous_target = Vec::new();
    for (b, entry) in base.iter().enumerate() {
        if !base_open[b] {
            continue;
        }
        let k = key(entry);
        let Some(candidates) = open_target.get(&k) else {
            continue;
        };
        let found = counts[&k];
        let unique = found.base == 1 && found.target == 1 && candidates.len() == 1;
        if unique {
            let t = candidates[0];
            if target_open[t] && admit(entry, &target[t]) {
                pairs.push((b, t, round));
                base_open[b] = false;
                target_open[t] = false;
            }
        } else if candidates.iter().any(|&t| admit(entry, &target[t])) {
            ambiguous_base.push(b);
            ambiguous_target.extend(candidates.iter().copied().filter(|&t| target_open[t]));
        }
    }
    ambiguous_target.sort_unstable();
    ambiguous_target.dedup();
    (ambiguous_base, ambiguous_target)
}

fn binding_change(base: &str, target: &str) -> BindingChange {
    let exported = |binding: &str| binding == "Global" || binding == "Weak";
    match (base, target) {
        (from, "Local") if exported(from) => BindingChange::Localized,
        ("Local", to) if exported(to) => BindingChange::Globalized,
        _ => BindingChange::None,
    }
}

/// Plain functions per (pre-rename name, kind) on a whole side: `None` for any other row.
fn plain_key(entry: &Entry) -> Option<(&str, &str)> {
    let reading = entry.reading();
    (reading.class == SuffixClass::Plain)
        .then_some((reading.pre_rename, entry.symbol.kind.as_str()))
}

/// Open rows grouped by parent stem: a plain function's pre-rename name, a fragment's stem. Clones never group.
fn open_groups<'a>(
    entries: &'a [Entry],
    open: &[bool],
) -> BTreeMap<(&'a str, &'a str), Vec<usize>> {
    let mut groups: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (index, entry) in entries.iter().enumerate() {
        if !open[index] {
            continue;
        }
        let reading = entry.reading();
        let stem = match reading.class {
            SuffixClass::Plain => reading.pre_rename,
            SuffixClass::Fragment => reading.stem,
            SuffixClass::Clone => continue,
        };
        groups
            .entry((stem, entry.symbol.kind.as_str()))
            .or_default()
            .push(index);
    }
    groups
}

/// One side of a round-4 pair: the parent (or, without one, the first fragment's row) with every fragment's
/// size added and every fragment named. A size Unknown anywhere makes the whole Unknown.
fn merge_group(entries: &[Entry], rows: &[usize], stem: &str) -> Entry {
    let mut members: Vec<&Entry> = rows.iter().map(|&i| &entries[i]).collect();
    members.sort_by_key(|entry| {
        (
            entry.reading().class != SuffixClass::Plain,
            entry.name.clone(),
        )
    });
    let mut merged = members[0].clone();
    merged.name = stem.to_owned();
    merged.own_name = members
        .iter()
        .find(|member| member.reading().class == SuffixClass::Plain)
        .map(|member| member.name.clone());
    let mut fragments: Vec<String> = Vec::new();
    let mut size = Some(0_u64);
    for member in &members {
        size = match (size, member.symbol.size.value()) {
            (Some(total), Some(bytes)) => Some(total.saturating_add(*bytes)),
            _ => None,
        };
        fragments.extend(member.fragments.iter().cloned());
        if member.reading().class == SuffixClass::Fragment {
            fragments.push(member.name.clone());
        }
    }
    merged.symbol.size = match size {
        Some(bytes) => Fact::known(bytes),
        None => Fact::unknown("the function or one of its fragments records no size"),
    };
    fragments.sort();
    fragments.dedup();
    merged.fragments = fragments;
    merged
}

fn pair(base: &Entry, target: &Entry, round: SymbolPairing, absent: ParentAbsent) -> SymbolChange {
    let (from, to) = (&base.symbol, &target.symbol);
    let mut differing = Vec::new();
    let mut indeterminate = Vec::new();
    if base.name != target.name {
        differing.push("name".to_owned());
    }
    // A round-4 pair sets a parent against a fragment: two different symbols, whose bindings say nothing about
    // a binding change (review of D10a-3).
    let across = absent != ParentAbsent::None;
    if from.binding != to.binding && !across {
        differing.push("binding".to_owned());
    }
    compare_values(
        "address",
        from.address,
        to.address,
        &mut differing,
        &mut indeterminate,
    );
    compare_values(
        "size",
        from.size.value().copied(),
        to.size.value().copied(),
        &mut differing,
        &mut indeterminate,
    );
    if from.section_ref != to.section_ref {
        differing.push("section".to_owned());
    }
    let with_fragments = !base.fragments.is_empty() || !target.fragments.is_empty();
    let pairing = match round {
        SymbolPairing::Renamed => SymbolPairing::Renamed,
        _ if with_fragments => SymbolPairing::WithFragments,
        other => other,
    };
    let name = match round {
        SymbolPairing::Renamed => base.reading().pre_rename.to_owned(),
        _ => base.name.clone(),
    };
    SymbolChange {
        change: ChangeKind::Changed,
        name,
        name_known: true,
        ambiguous: false,
        kind: from.kind.clone(),
        binding: to.binding.clone(),
        base: Some(from.clone()),
        target: Some(to.clone()),
        size: match (from.size.value(), to.size.value()) {
            (Some(a), Some(b)) => ByteChange::between(Some(*a), Some(*b), Comparability::Exact),
            (a, b) => ByteChange::unknown(
                a.copied(),
                b.copied(),
                "at least one side records no size for this symbol",
            ),
        },
        differing_fields: differing,
        indeterminate_fields: indeterminate,
        pairing: Some(pairing),
        binding_change: if across {
            BindingChange::None
        } else {
            binding_change(&from.binding, &to.binding)
        },
        base_name: base.own_name.clone(),
        target_name: target.own_name.clone(),
        clone_of: None,
        base_fragments: base.fragments.clone(),
        target_fragments: target.fragments.clone(),
        parent_absent: absent,
    }
}

fn unpaired(change: ChangeKind, entry: &Entry, ambiguous: bool) -> SymbolChange {
    let symbol = &entry.symbol;
    let bytes = symbol.size.value().copied();
    let reading = entry.reading();
    let clone_of = (reading.class == SuffixClass::Clone).then(|| reading.stem.to_owned());
    let (base_fragments, target_fragments) = match change {
        ChangeKind::Removed => (entry.fragments.clone(), Vec::new()),
        _ => (Vec::new(), entry.fragments.clone()),
    };
    SymbolChange {
        change,
        name: entry.name.clone(),
        name_known: true,
        ambiguous,
        kind: symbol.kind.clone(),
        binding: symbol.binding.clone(),
        base: (change == ChangeKind::Removed).then(|| symbol.clone()),
        target: (change == ChangeKind::Added).then(|| symbol.clone()),
        size: match change {
            ChangeKind::Removed => ByteChange::removed(bytes),
            _ => ByteChange::added(bytes),
        },
        differing_fields: Vec::new(),
        indeterminate_fields: Vec::new(),
        pairing: clone_of.as_ref().map(|_| SymbolPairing::Clone),
        binding_change: BindingChange::None,
        base_name: (change == ChangeKind::Removed).then(|| entry.name.clone()),
        target_name: (change == ChangeKind::Added).then(|| entry.name.clone()),
        clone_of,
        base_fragments,
        target_fragments,
        parent_absent: ParentAbsent::None,
    }
}

/// A row with no name cannot be matched at all: it is reported unpaired and ambiguous, as before.
fn unnamed(change: ChangeKind, symbol: &DiffSymbol) -> SymbolChange {
    let bytes = symbol.size.value().copied();
    SymbolChange {
        change,
        name: format!("unnamed symbol {}", symbol.ordinal),
        name_known: false,
        ambiguous: true,
        kind: symbol.kind.clone(),
        binding: symbol.binding.clone(),
        base: (change == ChangeKind::Removed).then(|| symbol.clone()),
        target: (change == ChangeKind::Added).then(|| symbol.clone()),
        size: match change {
            ChangeKind::Removed => ByteChange::removed(bytes),
            _ => ByteChange::added(bytes),
        },
        differing_fields: Vec::new(),
        indeterminate_fields: Vec::new(),
        pairing: None,
        binding_change: BindingChange::None,
        base_name: None,
        target_name: None,
        clone_of: None,
        base_fragments: Vec::new(),
        target_fragments: Vec::new(),
        parent_absent: ParentAbsent::None,
    }
}

fn ordinal(symbol: &Option<DiffSymbol>) -> i64 {
    symbol.as_ref().map_or(i64::MIN, |row| row.ordinal)
}

fn sort_symbols(rows: &mut [SymbolChange]) {
    rows.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.binding.cmp(&b.binding))
            .then_with(|| a.change.cmp(&b.change))
            .then_with(|| ordinal(&a.base).cmp(&ordinal(&b.base)))
            .then_with(|| ordinal(&a.target).cmp(&ordinal(&b.target)))
    });
}

#[cfg(test)]
mod tests;
