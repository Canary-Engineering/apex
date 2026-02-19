//! XDF (XML Definition File) parser for BMW ECU calibration maps.
//!
//! XDF files describe the location, size, data type, and scaling of tunable
//! parameters inside a raw ECU firmware binary. This crate parses them into
//! structured Rust types suitable for calibration patching, table lookup,
//! and flash option resolution.
//!
//! # Address Model
//!
//! All `mmedaddress` values in XDF files are **byte offsets into the full
//! firmware binary** (e.g., `_original.bin`), not flash-relative or
//! calibration-relative offsets. To convert to UDS RequestDownload addresses,
//! add `0x8000_0000` (PFlash base).

mod parser;

pub use parser::{
    parse_xdf, parse_xdf_file, XdfAxis, XdfCategory, XdfError, XdfHeader, XdfRom, XdfTable,
    XdfTypeFlags,
};

/// Look up tables by flash option name pattern.
///
/// Returns all tables whose title matches the given pattern (case-insensitive
/// substring match). For more precise matching, callers should filter further
/// by category or exact title.
pub fn find_tables_by_pattern<'a>(rom: &'a XdfRom, pattern: &str) -> Vec<&'a XdfTable> {
    let pat = pattern.to_lowercase();
    rom.tables
        .iter()
        .filter(|t| t.title.to_lowercase().contains(&pat))
        .collect()
}

/// Look up a table by exact title.
pub fn find_table_by_title<'a>(rom: &'a XdfRom, title: &str) -> Option<&'a XdfTable> {
    rom.tables.iter().find(|t| t.title == title)
}

/// Look up all tables in a given category.
pub fn find_tables_by_category<'a>(rom: &'a XdfRom, category: &str) -> Vec<&'a XdfTable> {
    let cat = category.to_lowercase();
    rom.tables
        .iter()
        .filter(|t| t.category.to_lowercase() == cat)
        .collect()
}
