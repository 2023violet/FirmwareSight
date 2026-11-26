//! Whether a build was linked with link-time optimization, and what says so (ADR-0043 D3).
//!
//! Two independent traces are read, each Observed:
//! - the linker MAP lists GNU ld partition objects (`ccXXXXXX.ltransN.ltrans.o`), which the attribution
//!   summary has already folded and counted;
//! - the symbol table holds names GCC gives a static it promoted across partitions (`name.lto_priv.N`).
//!
//! A build with neither carries no evidence, which is not proof that LTO was off: a single-partition link
//! that promoted nothing leaves only the partition row, and a build without a MAP leaves only the names.

use super::attribution::{AttributionSummary, LTO_PARTITIONS_KEY};

/// The LTO traces one build carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LtoEvidence {
    /// Distinct partition objects in the MAP; 0 when the MAP lists none or no MAP was read.
    pub partitions: usize,
    /// Symbols renamed `.lto_priv.N`.
    pub renamed_symbols: usize,
    /// Objects (application objects and library members) the MAP still names one by one beside the
    /// partitions: what stayed outside LTO. `None` without partitions, where the count says nothing.
    pub objects_outside: Option<usize>,
}

impl LtoEvidence {
    /// The evidence in `symbol_names` and `attribution`, or `None` when neither trace is present.
    pub fn detect<'a, I>(symbol_names: I, attribution: Option<&AttributionSummary>) -> Option<Self>
    where
        I: IntoIterator<Item = &'a str>,
    {
        let renamed_symbols = symbol_names
            .into_iter()
            .filter(|name| name.contains(".lto_priv."))
            .count();
        let partitions = attribution.map_or(0, |summary| summary.lto_partitions);
        if partitions == 0 && renamed_symbols == 0 {
            return None;
        }
        let objects_outside = attribution.filter(|_| partitions > 0).map(|summary| {
            summary
                .objects
                .iter()
                .filter(|usage| usage.key != LTO_PARTITIONS_KEY)
                .count()
        });
        Some(Self {
            partitions,
            renamed_symbols,
            objects_outside,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::attribution::ObjectUsage;

    fn usage(key: &str) -> ObjectUsage {
        ObjectUsage {
            key: key.to_owned(),
            archive: None,
            nonvolatile: Some(4),
            runtime_ram: Some(0),
            rows: 1,
        }
    }

    fn summary(objects: &[&str], partitions: usize) -> AttributionSummary {
        AttributionSummary {
            objects: objects.iter().map(|key| usage(key)).collect(),
            libraries: Vec::new(),
            unattributed_nonvolatile: None,
            unattributed_runtime_ram: None,
            lto_partitions: partitions,
        }
    }

    #[test]
    fn no_trace_is_no_evidence() {
        assert_eq!(
            LtoEvidence::detect(["main", "foo.isra.0"], Some(&summary(&["main.o"], 0))),
            None
        );
        assert_eq!(LtoEvidence::detect(["main"], None), None);
    }

    #[test]
    fn partitions_and_renames_are_counted_separately() {
        let both = LtoEvidence::detect(
            ["main", "step.lto_priv.0", "frames.lto_priv.1"],
            Some(&summary(&[LTO_PARTITIONS_KEY, "anchor.o"], 3)),
        )
        .expect("evidence");
        assert_eq!(
            both,
            LtoEvidence {
                partitions: 3,
                renamed_symbols: 2,
                objects_outside: Some(1)
            }
        );
        // Names alone, no MAP: the partition count is 0 and nothing is claimed about objects.
        let names = LtoEvidence::detect(["a.lto_priv.0"], None).expect("evidence");
        assert_eq!((names.partitions, names.objects_outside), (0, None));
    }
}
