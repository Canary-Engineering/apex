//! MapSwitchBase template system — MHD+ calibration extension region overlay.
//!
//! MHD+ stores its custom features (multi-map, antilag, FlexFuel, KnockCEL,
//! wheel controls, performance gauges, etc.) in a ~30–40 KB extension region
//! that overlaps unused space in the stock calibration. In stock ROMs this
//! region is filled with `0xC3` bytes.
//!
//! Before per-option patches can be applied, this region must be populated
//! with a **MapSwitchBase template** — a binary blob containing default values
//! for all MHD+ tables. The template is ROM-specific (different ROMs have
//! different extension region addresses and sizes).
//!
//! # B58 Gen1 example
//!
//! - Extension region: `0x710000`–`0x719FFF` (40 KB)
//! - Stock fill: `0xC3` (all bytes)
//! - MapSwitchBase overwrites the whole region up to `0x719FFF` (seen in the
//!   `00003076501103` / `00003076501D02` templates and a real MHD backup)
//! - Key tables placed by the template:
//!   - `Enable Map Switch` at `0x7104CE`
//!   - `Active Map Slots` at `0x7104CF`
//!   - `Inhibit Mapswitch Controls` at `0x7104D5`
//!   - `Inhibit Steering Wheel Cruise Controls` at `0x7104D0`
//!   - `Inhibit BC Button Controls` at `0x7104D1`
//!   - `Enable KnockCEL` at `0x7104AE`
//!   - `Enable Antilag` at `0x71000B`
//!   - `Enable FlexFuel` at `0x710592`
//!
//! # File naming convention
//!
//! MapSwitchBase files are named `{ROMID}_MapSwitchBase.bin` and stored
//! alongside the XDF files. They are **not** embedded in the binary —
//! they are loaded at runtime from the filesystem or provided by the app.
//!
//! # Flow
//!
//! 1. Load the MapSwitchBase template for the target ROM.
//! 2. Validate it matches the expected calibration size.
//! 3. Overlay it onto the calibration buffer (replacing `0xC3` fill).
//! 4. Apply per-option patches on top (via `PatchResolver`).
//!
//! To build the region from a car's own stock image instead of overlaying a
//! template made from someone else's calibration, see
//! [`crate::mapswitch_gen`].

use apex_common::CanaryError;

/// Metadata for a MapSwitchBase template.
#[derive(Debug, Clone)]
pub struct MapSwitchBaseInfo {
    /// ROM identifier (e.g., "00003076501103").
    pub rom_id: String,
    /// Start address of the MHD+ extension region in the calibration.
    pub region_start: u32,
    /// End address (exclusive) of the extension region.
    pub region_end: u32,
    /// The fill byte used in stock ROMs for the extension region.
    pub stock_fill_byte: u8,
}

/// Default B58 Gen1 extension region parameters.
pub const B58_GEN1_REGION_START: u32 = 0x0071_0000;
/// End of the B58 Gen1 extension region.
pub const B58_GEN1_REGION_END: u32 = 0x0071_A000;
/// Stock fill byte for unused calibration space.
pub const STOCK_FILL_BYTE: u8 = 0xC3;

/// Apply a MapSwitchBase template onto a calibration buffer.
///
/// Overlays the template bytes starting at `region_start` in the calibration
/// buffer. Only writes over bytes that match the `stock_fill_byte` (0xC3)
/// to avoid clobbering real calibration data.
///
/// # Arguments
///
/// * `cal` — mutable calibration buffer (modified in place).
/// * `template` — MapSwitchBase template bytes (same length as the cal buffer,
///   or at minimum covering the extension region).
/// * `info` — region metadata.
///
/// # Errors
///
/// Returns an error if the template is too small to cover the extension region,
/// or if the region extends beyond the calibration buffer.
pub fn apply_mapswitch_base(
    cal: &mut [u8],
    template: &[u8],
    info: &MapSwitchBaseInfo,
) -> Result<usize, CanaryError> {
    let start = info.region_start as usize;
    let end = info.region_end as usize;

    if end > cal.len() {
        return Err(CanaryError::Internal(format!(
            "MapSwitchBase region end 0x{:X} exceeds calibration buffer size 0x{:X}",
            end,
            cal.len()
        )));
    }

    if end > template.len() {
        return Err(CanaryError::Internal(format!(
            "MapSwitchBase template size 0x{:X} is too small for region end 0x{:X}",
            template.len(),
            end
        )));
    }

    let mut bytes_written = 0usize;
    for i in start..end {
        if cal[i] == info.stock_fill_byte && template[i] != info.stock_fill_byte {
            cal[i] = template[i];
            bytes_written += 1;
        }
    }

    Ok(bytes_written)
}

/// Check whether a calibration buffer has the extension region in stock
/// (unused) state — all bytes are the fill byte.
pub fn is_extension_region_stock(cal: &[u8], info: &MapSwitchBaseInfo) -> bool {
    let start = info.region_start as usize;
    let end = info.region_end as usize;

    if end > cal.len() {
        return false;
    }

    cal[start..end].iter().all(|&b| b == info.stock_fill_byte)
}

/// Check whether a calibration buffer already has a MapSwitchBase applied
/// (i.e., the extension region contains non-fill data).
pub fn has_mapswitch_base(cal: &[u8], info: &MapSwitchBaseInfo) -> bool {
    !is_extension_region_stock(cal, info)
}

/// Apply a MapSwitchBase template with forced overwrite.
///
/// Unlike [`apply_mapswitch_base`], this overwrites ALL bytes in the extension
/// region from the template, regardless of the current calibration content.
/// Use this when updating an existing MapSwitchBase to a newer version.
///
/// Returns the number of bytes written.
pub fn apply_mapswitch_base_force(
    cal: &mut [u8],
    template: &[u8],
    info: &MapSwitchBaseInfo,
) -> Result<usize, CanaryError> {
    let start = info.region_start as usize;
    let end = info.region_end as usize;

    if start > end {
        return Err(CanaryError::Internal(format!(
            "MapSwitchBase region_start 0x{:X} exceeds region_end 0x{:X}",
            start, end
        )));
    }

    if end > cal.len() {
        return Err(CanaryError::Internal(format!(
            "MapSwitchBase region end 0x{:X} exceeds calibration buffer size 0x{:X}",
            end, cal.len()
        )));
    }

    if end > template.len() {
        return Err(CanaryError::Internal(format!(
            "MapSwitchBase template size 0x{:X} is too small for region end 0x{:X}",
            template.len(), end
        )));
    }

    cal[start..end].copy_from_slice(&template[start..end]);
    Ok(end - start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_info() -> MapSwitchBaseInfo {
        MapSwitchBaseInfo {
            rom_id: "test".into(),
            region_start: 4,
            region_end: 8,
            stock_fill_byte: 0xC3,
        }
    }

    #[test]
    fn apply_to_stock_region() {
        let mut cal = vec![0x00, 0x01, 0x02, 0x03, 0xC3, 0xC3, 0xC3, 0xC3, 0xFF];
        let template = vec![0x00, 0x01, 0x02, 0x03, 0xAA, 0xBB, 0xCC, 0xDD, 0xFF];
        let info = test_info();

        let count = apply_mapswitch_base(&mut cal, &template, &info).unwrap();
        assert_eq!(count, 4);
        assert_eq!(&cal[4..8], &[0xAA, 0xBB, 0xCC, 0xDD]);
        assert_eq!(cal[0], 0x00);
        assert_eq!(cal[8], 0xFF);
    }

    #[test]
    fn skips_non_stock_bytes() {
        let mut cal = vec![0x00, 0x01, 0x02, 0x03, 0xC3, 0x42, 0xC3, 0xC3, 0xFF];
        let template = vec![0x00, 0x01, 0x02, 0x03, 0xAA, 0xBB, 0xCC, 0xDD, 0xFF];
        let info = test_info();

        let count = apply_mapswitch_base(&mut cal, &template, &info).unwrap();
        assert_eq!(count, 3);
        assert_eq!(cal[5], 0x42);
    }

    #[test]
    fn detects_stock_region() {
        let cal = vec![0x00, 0x01, 0x02, 0x03, 0xC3, 0xC3, 0xC3, 0xC3, 0xFF];
        let info = test_info();
        assert!(is_extension_region_stock(&cal, &info));
    }

    #[test]
    fn detects_non_stock_region() {
        let cal = vec![0x00, 0x01, 0x02, 0x03, 0xC3, 0xAA, 0xC3, 0xC3, 0xFF];
        let info = test_info();
        assert!(!is_extension_region_stock(&cal, &info));
        assert!(has_mapswitch_base(&cal, &info));
    }

    #[test]
    fn error_on_small_template() {
        let mut cal = vec![0xC3; 10];
        let template = vec![0xAA; 4];
        let info = test_info();
        assert!(apply_mapswitch_base(&mut cal, &template, &info).is_err());
    }

    #[test]
    fn force_overwrites_existing_data() {
        let mut cal = vec![0x00, 0x01, 0x02, 0x03, 0xAA, 0xBB, 0xCC, 0xDD, 0xFF];
        let template = vec![0x00, 0x01, 0x02, 0x03, 0x11, 0x22, 0x33, 0x44, 0xFF];
        let info = test_info();

        let count = apply_mapswitch_base_force(&mut cal, &template, &info).unwrap();
        assert_eq!(count, 4);
        assert_eq!(&cal[4..8], &[0x11, 0x22, 0x33, 0x44]);
    }

    #[test]
    fn error_on_small_cal() {
        let mut cal = vec![0xC3; 4];
        let template = vec![0xAA; 10];
        let info = test_info();
        assert!(apply_mapswitch_base(&mut cal, &template, &info).is_err());
    }
}
