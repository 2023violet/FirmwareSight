//! `firmwaresight-accepted.toml`: the growth reviews a person has accepted (ADR-0047).
//!
//! The file sits beside `firmwaresight.toml` and is optional. This module reads it and refuses whatever it
//! cannot read in full; it decides nothing. Whether an entry accepts a run's review is Core's comparison
//! (`GateContext::accepted_growth_finding`).
//!
//! Unlike `firmwaresight.toml`, an unknown key is an error here. A later version may add a key that narrows
//! an entry, and a build that ignored it would accept more than was meant (D6).

use std::io::Read;
use std::path::Path;

use firmwaresight_core::domain::gate::GateRuleId;
use firmwaresight_core::domain::growth_review::{GrowthNumbers, GrowthReview};
use firmwaresight_core::domain::provenance::is_valid_config_name;
use firmwaresight_report::diff_render::terminal_safe;
use serde::Deserialize;

use crate::error::ProjectError;

/// The file `fwsight gate` looks for beside `firmwaresight.toml`. The reports name it too, so they own it.
pub use firmwaresight_report::ACCEPTED_FILE_NAME;
/// The only `schema_version` this build reads.
pub const ACCEPTED_SCHEMA_VERSION: i64 = 1;
/// The most entries one file may hold.
pub const MAX_ACCEPTED: usize = 64;
/// The largest file read, in bytes.
pub const MAX_ACCEPTED_BYTES: usize = 64 * 1024;

/// One accepted growth review. The numbers say which review; `by`, `date` and `reason` are what its author
/// wrote, which nothing here can check (AGENTS.md §8: Declared).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedEntry {
    /// The `[[images]]` name this entry is for; `None` for a single-image Gate (D5).
    pub image: Option<String>,
    pub growth: GrowthReview,
    pub by: String,
    pub date: String,
    pub reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    rule: String,
    image: Option<String>,
    flash: Option<RawSide>,
    ram: Option<RawSide>,
    by: String,
    date: String,
    reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSide {
    base: u64,
    target: u64,
    threshold: u64,
}

/// `detail` reaches a terminal or a CI log as it is, so whatever comes from the file goes through
/// [`terminal_safe`] first: the file may arrive in someone else's pull request.
fn invalid(detail: impl Into<String>) -> ProjectError {
    ProjectError::AcceptedInvalid {
        detail: detail.into(),
    }
}

/// Read `<dir>/firmwaresight-accepted.toml`. `Ok(None)` only when there is no such file.
///
/// # Errors
///
/// [`ProjectError::AcceptedUnreadable`] when the file is there and cannot be read, and
/// [`ProjectError::AcceptedInvalid`] for anything D6 names.
pub fn load_accepted(dir: &Path) -> Result<Option<Vec<AcceptedEntry>>, ProjectError> {
    let path = dir.join(ACCEPTED_FILE_NAME);
    let unreadable = |source| ProjectError::AcceptedUnreadable {
        path: path.clone(),
        source,
    };
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(invalid("it is not a regular file")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // A link whose target is gone is a file someone meant to be there, not an absent one.
            if std::fs::symlink_metadata(&path).is_ok() {
                return Err(unreadable(error));
            }
            return Ok(None);
        }
        Err(error) => return Err(unreadable(error)),
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&path)
        .and_then(|file| {
            // One byte past the limit is enough to know the file is over it, whatever its size claims.
            file.take(MAX_ACCEPTED_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(unreadable)?;
    if bytes.len() > MAX_ACCEPTED_BYTES {
        return Err(invalid(format!(
            "it is larger than {MAX_ACCEPTED_BYTES} bytes"
        )));
    }
    let text = String::from_utf8(bytes).map_err(|_| invalid("it is not valid UTF-8"))?;
    parse_accepted(&text).map(Some)
}

/// Read the entries of one file's text, in file order.
///
/// # Errors
///
/// [`ProjectError::AcceptedInvalid`], naming the entry by its index as `accepted[0]`.
pub fn parse_accepted(text: &str) -> Result<Vec<AcceptedEntry>, ProjectError> {
    let mut table = text.parse::<toml::Table>().map_err(|error| {
        // The message quotes the line at fault, under a caret, on lines of its own.
        let lines: Vec<_> = error.to_string().lines().map(terminal_safe).collect();
        invalid(format!("not valid TOML: {}", lines.join("\n")))
    })?;
    // The version is answered before any other key: a file from a later version is refused as that, not as
    // a file with a key this build has never heard of.
    match table.remove("schema_version") {
        Some(toml::Value::Integer(ACCEPTED_SCHEMA_VERSION)) => {}
        Some(toml::Value::Integer(found)) => {
            return Err(invalid(format!(
                "unsupported `schema_version` {found}; this FirmwareSight build reads version \
                 {ACCEPTED_SCHEMA_VERSION} only"
            )));
        }
        Some(_) => return Err(invalid("`schema_version` must be an integer")),
        None => return Err(invalid("`schema_version` is required")),
    }
    let rows = match table.remove("accepted") {
        None => Vec::new(),
        Some(toml::Value::Array(rows)) => rows,
        Some(_) => {
            return Err(invalid(
                "`accepted` must be written as `[[accepted]]` entries",
            ));
        }
    };
    if let Some(key) = table.keys().next() {
        return Err(invalid(format!("unknown key `{}`", terminal_safe(key))));
    }
    if rows.len() > MAX_ACCEPTED {
        return Err(invalid(format!(
            "{} entries are declared; at most {MAX_ACCEPTED} are allowed",
            rows.len()
        )));
    }
    let mut entries: Vec<AcceptedEntry> = Vec::with_capacity(rows.len());
    for (index, row) in rows.into_iter().enumerate() {
        let entry =
            entry(row).map_err(|detail| invalid(format!("`accepted[{index}]`: {detail}")))?;
        if let Some(first) = entries
            .iter()
            .position(|other| other.image == entry.image && other.growth == entry.growth)
        {
            return Err(invalid(format!(
                "`accepted[{index}]` accepts the same growth as `accepted[{first}]`"
            )));
        }
        entries.push(entry);
    }
    Ok(entries)
}

fn entry(row: toml::Value) -> Result<AcceptedEntry, String> {
    let raw: RawEntry = row
        .try_into()
        .map_err(|error: toml::de::Error| terminal_safe(error.message()))?;
    let rule = GateRuleId::BaselineGrowth.as_str();
    if raw.rule != rule {
        return Err(format!(
            "only `{rule}` can be accepted here, not `{}`",
            terminal_safe(&raw.rule)
        ));
    }
    if let Some(image) = raw.image.as_deref()
        && !is_valid_config_name(image)
    {
        return Err(
            "`image` must be an `[[images]]` name: 1 to 64 characters of letters, digits, `.`, `_` or `-`"
                .to_owned(),
        );
    }
    let growth = GrowthReview {
        nonvolatile: raw.flash.map(|side| numbers("flash", &side)).transpose()?,
        runtime_ram: raw.ram.map(|side| numbers("ram", &side)).transpose()?,
    };
    if growth.is_empty() {
        return Err("name the side that grew: `flash`, `ram` or both".to_owned());
    }
    for (key, value) in [("by", &raw.by), ("reason", &raw.reason)] {
        if !says_something(value) {
            return Err(format!("`{key}` is empty: it needs a letter or a digit"));
        }
    }
    if !is_date(&raw.date) {
        return Err("`date` must be a calendar date written \"YYYY-MM-DD\"".to_owned());
    }
    Ok(AcceptedEntry {
        image: raw.image,
        growth,
        by: raw.by,
        date: raw.date,
        reason: raw.reason,
    })
}

/// Whether a reader would see anything: a letter or a digit, in any script. Spaces, control and zero-width
/// characters are neither; the four Hangul fillers are letters to Unicode and blank on screen.
fn says_something(text: &str) -> bool {
    text.chars().any(|c| {
        c.is_alphanumeric() && !matches!(c, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}')
    })
}

fn numbers(key: &str, side: &RawSide) -> Result<GrowthNumbers, String> {
    let numbers = GrowthNumbers {
        base: side.base,
        target: side.target,
        threshold: side.threshold,
    };
    if numbers.is_over() {
        Ok(numbers)
    } else {
        Err(format!(
            "`{key}` does not grow past its threshold ({} to {} with threshold {}), so there is no review \
             to accept",
            side.base, side.target, side.threshold
        ))
    }
}

/// `YYYY-MM-DD`, and a day that exists.
fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10
        || !bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
    {
        return false;
    }
    let number = |range: std::ops::Range<usize>| {
        bytes[range]
            .iter()
            .fold(0u32, |value, digit| value * 10 + u32::from(digit - b'0'))
    };
    let (year, month, day) = (number(0..4), number(5..7), number(8..10));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// The entry a person completes to accept `growth`, as text to paste into the file. `by`, `date` and
/// `reason` are empty, and an empty field is refused, so pasting it unread accepts nothing (D3).
#[must_use]
pub fn entry_to_complete(image: Option<&str>, growth: &GrowthReview) -> String {
    let mut out = format!(
        "[[accepted]]\nrule = \"{}\"\n",
        GateRuleId::BaselineGrowth.as_str()
    );
    if let Some(image) = image {
        // An `[[images]]` name holds no character TOML would need escaped.
        out.push_str(&format!("image = \"{image}\"\n"));
    }
    for (key, side) in [("flash", growth.nonvolatile), ("ram", growth.runtime_ram)] {
        if let Some(side) = side {
            out.push_str(&format!(
                "{key} = {{ base = {}, target = {}, threshold = {} }}   # +{} B\n",
                side.base,
                side.target,
                side.threshold,
                side.growth()
            ));
        }
    }
    out.push_str("by = \"\"\ndate = \"\"\nreason = \"\"\n");
    out
}

#[cfg(test)]
mod tests;
