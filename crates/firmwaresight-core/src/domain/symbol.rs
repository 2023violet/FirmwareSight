//! Normalized symbol facts.
//!
//! Deliberately bounded: `04_TECH/13_FRONTEND_ARCHITECTURE.md` forbids copying a 100k symbol
//! table anywhere in one payload, so the domain carries per-symbol facts and the application
//! layer pages them.

use crate::domain::identity::Fact;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    NotType,
    Object,
    Function,
    Section,
    File,
    Common,
    Other(u8),
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolBinding {
    Local,
    Global,
    Weak,
    Other(u8),
    Unknown,
}

/// Linkage target: which section header index the symbol is relative to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolSectionRef {
    Undefined,
    Absolute,
    Index(usize),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: Fact<String>,
    pub address: Fact<u64>,
    pub size: Fact<u64>,
    pub kind: SymbolKind,
    pub binding: SymbolBinding,
    pub section: SymbolSectionRef,
}

impl Symbol {
    /// Names the UI is expected to be able to page over without a second parse.
    #[must_use]
    pub fn is_callable(&self) -> bool {
        self.kind == SymbolKind::Function
    }

    /// Why this symbol is table bookkeeping rather than code or data, if it is (ADR-0043 D1).
    #[must_use]
    pub fn bookkeeping(&self) -> Option<Bookkeeping> {
        bookkeeping_of(self.name.value().map(String::as_str), self.kind)
    }
}

/// A symbol-table entry that names no code or data of its own (ADR-0043 D1). The snapshot keeps it; the
/// comparison leaves it out and counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bookkeeping {
    /// An AAELF mapping symbol (`$a`, `$t`, `$d`, `$x`, optionally `.`-suffixed): it marks where Arm code,
    /// Thumb code or literal data starts, and repeats by design.
    Mapping,
    /// An `STT_FILE` entry: the source file name the following locals came from.
    File,
    /// An `STT_SECTION` entry: a section's own symbol.
    Section,
}

/// AAELF 4.5.7: `$a`, `$t`, `$d` or `$x`, alone or followed by `.` and anything. `$foo` is not one.
#[must_use]
pub fn is_mapping_symbol_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= 2
        && bytes[0] == b'$'
        && matches!(bytes[1], b'a' | b't' | b'd' | b'x')
        && (bytes.len() == 2 || bytes[2] == b'.')
}

/// [`Symbol::bookkeeping`] for a row known only by its name and kind.
#[must_use]
pub fn bookkeeping_of(name: Option<&str>, kind: SymbolKind) -> Option<Bookkeeping> {
    match kind {
        SymbolKind::File => Some(Bookkeeping::File),
        SymbolKind::Section => Some(Bookkeeping::Section),
        _ if name.is_some_and(is_mapping_symbol_name) => Some(Bookkeeping::Mapping),
        _ => None,
    }
}

/// What the outermost compiler suffix of a name says about it, once any rename suffix is stripped
/// (ADR-0043 D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SuffixClass {
    /// No clone or fragment suffix.
    Plain,
    /// `.isra.N` or `.constprop.N`: a specialized copy of another function, not that function.
    Clone,
    /// `.part.N`, `.cold` or `.cold.N`: a piece split off a parent function.
    Fragment,
}

/// A name read through GCC's suffix conventions. Every part borrows from the name it was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuffixReading<'a> {
    /// The name with every trailing `.lto_priv.N` removed: what the symbol was called before LTO renamed it.
    pub pre_rename: &'a str,
    /// Whether at least one `.lto_priv.N` was removed.
    pub renamed: bool,
    pub class: SuffixClass,
    /// For a clone, the function it was cloned from; for a fragment, its parent. Otherwise `pre_rename`.
    pub stem: &'a str,
}

/// Strip one `.<word>.<digits>` suffix, returning what precedes it.
fn strip_numbered<'a>(name: &'a str, word: &str) -> Option<&'a str> {
    let (head, digits) = name.rsplit_once('.')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let stem = head.strip_suffix(word)?.strip_suffix('.')?;
    (!stem.is_empty()).then_some(stem)
}

/// Read a name in the fixed order of ADR-0043 D2: rename suffixes from the outside first, then the outermost
/// remaining clone or fragment suffix.
#[must_use]
pub fn read_suffixes(name: &str) -> SuffixReading<'_> {
    let mut pre_rename = name;
    let mut renamed = false;
    while let Some(stem) = strip_numbered(pre_rename, "lto_priv") {
        pre_rename = stem;
        renamed = true;
    }
    let clone =
        strip_numbered(pre_rename, "isra").or_else(|| strip_numbered(pre_rename, "constprop"));
    let fragment = strip_numbered(pre_rename, "part")
        .or_else(|| strip_numbered(pre_rename, "cold"))
        .or_else(|| {
            pre_rename
                .strip_suffix(".cold")
                .filter(|stem| !stem.is_empty())
        });
    let (class, stem) = match (clone, fragment) {
        (Some(stem), _) => (SuffixClass::Clone, stem),
        (None, Some(stem)) => (SuffixClass::Fragment, stem),
        (None, None) => (SuffixClass::Plain, pre_rename),
    };
    SuffixReading {
        pre_rename,
        renamed,
        class,
        stem,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_symbols_follow_aaelf_and_nothing_else() {
        for name in ["$t", "$d", "$a", "$x", "$d.realdata", "$t.0"] {
            assert!(is_mapping_symbol_name(name), "{name}");
        }
        for name in ["$foo", "$", "$tx", "t", "", "$b", "my$t"] {
            assert!(!is_mapping_symbol_name(name), "{name}");
        }
        assert_eq!(
            bookkeeping_of(Some("$t"), SymbolKind::NotType),
            Some(Bookkeeping::Mapping)
        );
        assert_eq!(
            bookkeeping_of(Some("main.c"), SymbolKind::File),
            Some(Bookkeeping::File)
        );
        assert_eq!(
            bookkeeping_of(None, SymbolKind::Section),
            Some(Bookkeeping::Section)
        );
        assert_eq!(bookkeeping_of(Some("main"), SymbolKind::Function), None);
    }

    #[test]
    fn suffixes_are_read_rename_first_then_the_outermost_class() {
        let plain = read_suffixes("foc_runtime_control");
        assert_eq!(
            (plain.pre_rename, plain.renamed, plain.class, plain.stem),
            (
                "foc_runtime_control",
                false,
                SuffixClass::Plain,
                "foc_runtime_control"
            )
        );
        let renamed = read_suffixes("foc_current_step_internal.lto_priv.0");
        assert_eq!(
            (renamed.pre_rename, renamed.renamed, renamed.class),
            ("foc_current_step_internal", true, SuffixClass::Plain)
        );
        // The stacked case from the user report: a fragment that LTO then renamed.
        let stacked = read_suffixes("foc_runtime_trip_resolve.part.0.lto_priv.0");
        assert_eq!(
            (
                stacked.pre_rename,
                stacked.renamed,
                stacked.class,
                stacked.stem
            ),
            (
                "foc_runtime_trip_resolve.part.0",
                true,
                SuffixClass::Fragment,
                "foc_runtime_trip_resolve"
            )
        );
        assert_eq!(read_suffixes("gain_of.isra.0").class, SuffixClass::Clone);
        assert_eq!(read_suffixes("shaped.constprop.3").stem, "shaped");
        assert_eq!(read_suffixes("f.cold").class, SuffixClass::Fragment);
        assert_eq!(read_suffixes("f.cold.1").stem, "f");
        assert_eq!(read_suffixes("a.lto_priv.0.lto_priv.1").pre_rename, "a");
        // A clone of a clone: the outermost suffix decides, and the stem keeps the inner one.
        let nested = read_suffixes("f.constprop.0.isra.0");
        assert_eq!(
            (nested.class, nested.stem),
            (SuffixClass::Clone, "f.constprop.0")
        );
        // Look-alikes are plain names.
        for name in [
            "part.0",
            ".isra.0",
            "x.isra",
            "x.isra.y",
            "trips.0",
            "lto_priv.0",
        ] {
            assert_eq!(read_suffixes(name).class, SuffixClass::Plain, "{name}");
            assert!(!read_suffixes(name).renamed, "{name}");
        }
    }

    #[test]
    fn symbol_without_debug_info_still_carries_observable_fields() {
        let symbol = Symbol {
            name: Fact::known("mqtt_task".to_owned()),
            address: Fact::known(0x0800_0010),
            size: Fact::known(0x2c),
            kind: SymbolKind::Function,
            binding: SymbolBinding::Global,
            section: SymbolSectionRef::Index(1),
        };

        assert!(symbol.is_callable());
        assert_eq!(symbol.name.value(), Some(&"mqtt_task".to_owned()));
    }

    #[test]
    fn missing_size_is_unknown_and_not_zero() {
        let symbol = Symbol {
            name: Fact::known("g_zero".to_owned()),
            address: Fact::known(0x2000_0000),
            size: Fact::unknown("STT_OBJECT entry carried sh_size 0"),
            kind: SymbolKind::Object,
            binding: SymbolBinding::Global,
            section: SymbolSectionRef::Index(4),
        };

        assert_eq!(symbol.size.value(), None);
        assert!(symbol.size.reason_if_unknown().is_some());
    }
}
