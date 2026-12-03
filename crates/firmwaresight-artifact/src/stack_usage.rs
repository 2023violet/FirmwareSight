//! GCC `-fstack-usage` files (`.su`), read as a cross-check for the frame sizes of `.debug_frame` (ADR-0046
//! D11-3).
//!
//! A row is `<source>:<line>:<column>:<function>\t<bytes>\t<qualifier>`. Only the function's name, the bytes
//! and the qualifier are kept: the source path stays on this machine (ADR-0046 P4). A row that does not have
//! this shape is counted as malformed and skipped, so one odd line never hides the rest. A path the user
//! names that cannot be read is an error: the user asked for that file.

use std::path::{Path, PathBuf};

use firmwaresight_core::domain::frames::{SuQualifier, SuRow};

/// The largest `.su` file read.
pub const MAX_SU_FILE_BYTES: u64 = 16 << 20;
/// The most `.su` files read for one image.
pub const MAX_SU_FILES: usize = 10_000;
/// The deepest directory walked under a directory the user names.
pub const MAX_SU_DEPTH: usize = 32;
/// The most rows kept for one image.
pub const MAX_SU_ROWS: usize = 1_000_000;

/// The rows of every `.su` file read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackUsage {
    pub rows: Vec<SuRow>,
    pub files: usize,
    /// Lines that are not a `.su` row.
    pub malformed: usize,
}

/// Why the `.su` files the user named could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackUsageError {
    Unreadable { path: PathBuf, reason: String },
    TooLarge { path: PathBuf },
    TooMany(&'static str),
    NoneFound { path: PathBuf },
}

impl std::fmt::Display for StackUsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable { path, reason } => {
                write!(f, "could not read {} ({reason})", path.display())
            }
            Self::TooLarge { path } => write!(
                f,
                "{} is larger than {} MiB",
                path.display(),
                MAX_SU_FILE_BYTES >> 20
            ),
            Self::TooMany(what) => write!(f, "{what}"),
            Self::NoneFound { path } => write!(f, "no .su file under {}", path.display()),
        }
    }
}

impl StackUsageError {
    /// The stable code the CLI reports.
    #[must_use]
    pub const fn stable_code(&self) -> &'static str {
        "su_unreadable"
    }
}

/// Read every `.su` file the user named: a file is read whatever its name; a directory is walked for files
/// ending in `.su`, without following links.
///
/// # Errors
/// A path that cannot be read, a file over [`MAX_SU_FILE_BYTES`], more than [`MAX_SU_FILES`] files or
/// [`MAX_SU_ROWS`] rows, or a directory holding no `.su` file.
pub fn read(paths: &[PathBuf]) -> Result<StackUsage, StackUsageError> {
    let mut files = Vec::new();
    for path in paths {
        let metadata = std::fs::metadata(path).map_err(|error| StackUsageError::Unreadable {
            path: path.clone(),
            reason: error.to_string(),
        })?;
        if metadata.is_dir() {
            let before = files.len();
            walk(path, 0, &mut files)?;
            if files.len() == before {
                return Err(StackUsageError::NoneFound { path: path.clone() });
            }
        } else {
            push(&mut files, path.clone())?;
        }
    }
    // One file named twice, by two spellings, is read once.
    files.sort_by_key(|path| std::fs::canonicalize(path).unwrap_or_else(|_| path.clone()));
    files.dedup_by(|later, kept| {
        std::fs::canonicalize(&*later)
            .ok()
            .is_some_and(|a| std::fs::canonicalize(&*kept).ok() == Some(a))
            || later == kept
    });
    let mut usage = StackUsage {
        rows: Vec::new(),
        files: files.len(),
        malformed: 0,
    };
    for file in &files {
        let unreadable = |error: std::io::Error| StackUsageError::Unreadable {
            path: file.clone(),
            reason: error.to_string(),
        };
        if std::fs::metadata(file).map_err(unreadable)?.len() > MAX_SU_FILE_BYTES {
            return Err(StackUsageError::TooLarge { path: file.clone() });
        }
        let bytes = std::fs::read(file).map_err(unreadable)?;
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            match parse_row(line) {
                Some(row) => {
                    if usage.rows.len() == MAX_SU_ROWS {
                        return Err(StackUsageError::TooMany(
                            "the .su files hold more than 1000000 rows",
                        ));
                    }
                    usage.rows.push(row);
                }
                None => usage.malformed += 1,
            }
        }
    }
    Ok(usage)
}

fn push(files: &mut Vec<PathBuf>, path: PathBuf) -> Result<(), StackUsageError> {
    if files.len() == MAX_SU_FILES {
        return Err(StackUsageError::TooMany("more than 10000 .su files"));
    }
    files.push(path);
    Ok(())
}

fn walk(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) -> Result<(), StackUsageError> {
    if depth > MAX_SU_DEPTH {
        return Ok(());
    }
    let unreadable = |error: std::io::Error| StackUsageError::Unreadable {
        path: dir.to_path_buf(),
        reason: error.to_string(),
    };
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(unreadable)?
        .collect::<Result<_, _>>()
        .map_err(unreadable)?;
    entries.sort_by_key(std::fs::DirEntry::path);
    for entry in entries {
        // `file_type` does not follow a link, so a link is neither walked nor read.
        let kind = entry.file_type().map_err(unreadable)?;
        let path = entry.path();
        if kind.is_dir() {
            walk(&path, depth + 1, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "su") {
            push(files, path)?;
        }
    }
    Ok(())
}

/// One `.su` row, or `None` when the line has another shape.
#[must_use]
pub fn parse_row(line: &str) -> Option<SuRow> {
    let mut fields = line.trim_end_matches('\r').split('\t');
    let (location, bytes, qualifier) = (fields.next()?, fields.next()?, fields.next()?);
    if fields.next().is_some() {
        return None;
    }
    let qualifier = match qualifier.trim() {
        "static" => SuQualifier::Static,
        "dynamic" => SuQualifier::Dynamic,
        "dynamic,bounded" => SuQualifier::DynamicBounded,
        _ => return None,
    };
    let bytes = bytes.trim().parse().ok()?;
    let function = function_name(location)?;
    Some(SuRow {
        function: function.to_owned(),
        bytes,
        qualifier,
    })
}

/// The name after the first `:<line>:<column>:`. The path in front of it may hold a `:` of its own (a
/// drive letter), and a C++ name after it may too (`ns::f`), so the split is on the first place that reads
/// as a line and a column.
fn function_name(location: &str) -> Option<&str> {
    let bytes = location.as_bytes();
    let mut start = 0;
    while let Some(found) = location[start..].find(':') {
        let colon = start + found;
        if let Some(rest) = line_and_column(&bytes[colon + 1..]) {
            let name = &location[colon + 1 + rest..];
            return (!name.is_empty()).then_some(name);
        }
        start = colon + 1;
    }
    None
}

/// The length of `<digits>:<digits>:` at the start of `bytes`, if it starts with one.
fn line_and_column(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    for _ in 0..2 {
        let digits = bytes[at..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits == 0 || bytes.get(at + digits) != Some(&b':') {
            return None;
        }
        at += digits + 1;
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_keeps_the_name_bytes_and_qualifier_and_drops_the_path() {
        assert_eq!(
            parse_row("../../source/v1/main.c:12:6:big_local\t264\tstatic"),
            Some(SuRow {
                function: "big_local".to_owned(),
                bytes: 264,
                qualifier: SuQualifier::Static,
            })
        );
        assert_eq!(
            parse_row("main.c:30:5:scratch\t16\tdynamic,bounded").map(|r| r.qualifier),
            Some(SuQualifier::DynamicBounded)
        );
    }

    #[test]
    fn a_drive_letter_in_the_path_and_colons_in_a_cpp_name_are_both_kept_apart() {
        let row =
            parse_row("C:\\work\\src\\a.cpp:7:13:void ns::f(int)\t32\tstatic").expect("a row");
        assert_eq!(row.function, "void ns::f(int)");
        let row = parse_row("C:/work/main.c:1:1:main\t8\tdynamic\r").expect("a row");
        assert_eq!(
            (row.function.as_str(), row.qualifier),
            ("main", SuQualifier::Dynamic)
        );
    }

    #[test]
    fn a_line_of_another_shape_is_not_a_row() {
        for line in [
            "main.c:12:6:f\t8",
            "main.c:12:6:f\teight\tstatic",
            "main.c:12:6:f\t8\tstatic\textra",
            "main.c:12:6:f\t8\tsometimes",
            "main.c:f\t8\tstatic",
            "main.c:12:6:\t8\tstatic",
        ] {
            assert_eq!(parse_row(line), None, "{line}");
        }
    }
}
