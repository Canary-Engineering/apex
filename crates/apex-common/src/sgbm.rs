//! BMW SGBM (Software Gruppe Block Manager) header parser.
//!
//! BMW firmware binaries contain SGBM block headers embedded near the end of
//! each flash block. Each header identifies the block type and the ECU
//! sub-variant that produced it.
//!
//! # Block types
//!
//! | Marker | Full Name | Purpose |
//! |--------|-----------|---------|
//! | BTL | Bootloader | Bootloader code |
//! | PST | Program Software Table | Application / program code |
//! | DST | Data Software Table | Calibration data (the tunable region) |
//!
//! # Header format
//!
//! Bosch-era BMWs (MG1, MD1, MEVD17.2):
//! ```text
//! #DME__{hwrev}#{variant}#{blocktype}#{description}#{ecusub}
//! ```
//!
//! Siemens-era BMWs (MSD80/81):
//! ```text
//! REGE{ecutype}___TSW_{partnumbers}
//! ```
//!
//! Headers are located near the end of each flash block, typically at
//! `block_end - 0x1E0` to `block_end`, followed by 0xFF padding and a
//! 4-byte checksum before the block boundary.

use std::fmt;

/// SGBM flash block type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SgbmBlockType {
    /// Bootloader code.
    Btl,
    /// Program software (application code).
    Pst,
    /// Data software (calibration / tune data).
    Dst,
    /// Siemens REGE header (MSD80/81).
    Rege,
}

impl fmt::Display for SgbmBlockType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Btl => write!(f, "BTL"),
            Self::Pst => write!(f, "PST"),
            Self::Dst => write!(f, "DST"),
            Self::Rege => write!(f, "REGE"),
        }
    }
}

/// A parsed SGBM block descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SgbmBlock {
    /// Block type (BTL / PST / DST / REGE).
    pub block_type: SgbmBlockType,
    /// ECU sub-variant identifier extracted from the header.
    ///
    /// Examples: `"MG1CS003"`, `"MG1CS024"`, `"MG1CS201"`, `"MEVD17.2.8"`,
    /// `"MEVD17.2"`, `"MSD80"`.
    pub ecu_id: String,
    /// The full header string as found in the binary.
    pub raw_header: String,
    /// Byte offset where this header was found in the firmware binary.
    pub header_offset: usize,
    /// Inferred block end boundary (next aligned boundary after the header).
    pub block_end: usize,
}

/// Result of a full firmware binary analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SgbmAnalysis {
    /// All SGBM blocks found, ordered by header offset.
    pub blocks: Vec<SgbmBlock>,
    /// ECU sub-variant from the BTL header (most authoritative source).
    pub ecu_subvariant: Option<String>,
    /// Firmware format: Bosch SGBM or Siemens REGE.
    pub format: FirmwareFormat,
}

/// Firmware header format family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareFormat {
    /// Bosch SGBM format with `#DME` headers (MG1, MD1, MEVD17.2).
    BoschSgbm,
    /// Siemens REGE format (MSD80, MSD81).
    SiemensRege,
    /// No recognized headers found.
    Unknown,
}

impl fmt::Display for FirmwareFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BoschSgbm => write!(f, "Bosch SGBM"),
            Self::SiemensRege => write!(f, "Siemens REGE"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

/// Scan a firmware binary for SGBM block headers.
///
/// Searches the entire binary for Bosch `#DME` and Siemens `REGE` header
/// patterns. Returns all found blocks sorted by offset.
pub fn parse_sgbm_headers(firmware: &[u8]) -> SgbmAnalysis {
    let mut blocks = Vec::new();

    let mut i = 0;
    while i + 6 < firmware.len() {
        if firmware[i] == b'#'
            && firmware.get(i + 1) == Some(&b'D')
            && firmware.get(i + 2) == Some(&b'M')
            && firmware.get(i + 3) == Some(&b'E')
        {
            if let Some(block) = try_parse_bosch_header(firmware, i) {
                blocks.push(block);
                i += 16;
                continue;
            }
        }
        if firmware[i] == b'R'
            && firmware.get(i + 1) == Some(&b'E')
            && firmware.get(i + 2) == Some(&b'G')
            && firmware.get(i + 3) == Some(&b'E')
        {
            if let Some(block) = try_parse_rege_header(firmware, i) {
                blocks.push(block);
                i += 16;
                continue;
            }
        }
        i += 1;
    }

    blocks.sort_by_key(|b| b.header_offset);
    dedup_blocks(&mut blocks);

    let format = if blocks.iter().any(|b| {
        matches!(
            b.block_type,
            SgbmBlockType::Btl | SgbmBlockType::Pst | SgbmBlockType::Dst
        )
    }) {
        FirmwareFormat::BoschSgbm
    } else if blocks.iter().any(|b| b.block_type == SgbmBlockType::Rege) {
        FirmwareFormat::SiemensRege
    } else {
        FirmwareFormat::Unknown
    };

    let ecu_subvariant = blocks
        .iter()
        .find(|b| b.block_type == SgbmBlockType::Btl)
        .map(|b| b.ecu_id.clone())
        .or_else(|| {
            blocks
                .iter()
                .find(|b| b.block_type == SgbmBlockType::Rege)
                .map(|b| b.ecu_id.clone())
        });

    SgbmAnalysis {
        blocks,
        ecu_subvariant,
        format,
    }
}

/// Convenience: extract just the ECU sub-variant string from firmware.
///
/// Returns identifiers like `"MG1CS003"`, `"MG1CS024"`, `"MEVD17.2"`, `"MSD80"`.
pub fn detect_ecu_subvariant(firmware: &[u8]) -> Option<String> {
    parse_sgbm_headers(firmware).ecu_subvariant
}

fn try_parse_bosch_header(firmware: &[u8], start: usize) -> Option<SgbmBlock> {
    let header_str = extract_ascii_string(firmware, start, 256)?;

    let block_type = if header_str.contains("#BTL#") {
        SgbmBlockType::Btl
    } else if header_str.contains("#PST#") {
        SgbmBlockType::Pst
    } else if header_str.contains("#DST#") {
        SgbmBlockType::Dst
    } else {
        return None;
    };

    let ecu_id = extract_ecu_id_from_bosch(&header_str, block_type);
    let block_end = find_block_boundary(firmware, start);

    Some(SgbmBlock {
        block_type,
        ecu_id,
        raw_header: header_str,
        header_offset: start,
        block_end,
    })
}

fn try_parse_rege_header(firmware: &[u8], start: usize) -> Option<SgbmBlock> {
    let header_str = extract_ascii_string(firmware, start, 128)?;

    if !header_str.starts_with("REGE") {
        return None;
    }

    let after_rege = &header_str[4..];
    let ecu_id = after_rege
        .split("___")
        .next()
        .unwrap_or("")
        .trim()
        .to_string();

    if ecu_id.is_empty() {
        return None;
    }

    let block_end = find_block_boundary(firmware, start);

    Some(SgbmBlock {
        block_type: SgbmBlockType::Rege,
        ecu_id,
        raw_header: header_str,
        header_offset: start,
        block_end,
    })
}

/// Extract ECU sub-variant ID from a Bosch SGBM header string.
fn extract_ecu_id_from_bosch(header: &str, block_type: SgbmBlockType) -> String {
    if block_type == SgbmBlockType::Btl {
        let fields: Vec<&str> = header.split('#').collect();
        for field in fields.iter().rev() {
            let trimmed = field.trim().trim_end_matches('_');
            if let Some(id) = extract_known_ecu_pattern(trimmed) {
                return id;
            }
        }
    }

    if let Some(id) = extract_known_ecu_pattern(header) {
        return id;
    }

    let fields: Vec<&str> = header.split('#').collect();
    if fields.len() >= 3 {
        let variant = fields[1].trim().trim_end_matches('_');
        if !variant.is_empty() {
            return variant.to_string();
        }
    }

    "Unknown".to_string()
}

fn extract_known_ecu_pattern(s: &str) -> Option<String> {
    // Ordered longest-first so "MEVD17.2.8" matches before "MEVD17.2"
    let patterns = [
        "MG1CS003", "MG1CS024", "MG1CS201",
        "MEVD17.2.8", "MEVD17.2",
        "MSD80", "MSD81", "MSD85",
        "MD1CP002", "MD1",
    ];

    for pattern in &patterns {
        if let Some(pos) = s.find(pattern) {
            let remainder = &s[pos..];
            // Only alphanumeric and dots are part of the ECU identifier;
            // underscores, dashes, and other chars are field separators.
            let end = remainder
                .find(|c: char| !c.is_alphanumeric() && c != '.')
                .unwrap_or(remainder.len());
            let id = &remainder[..end];
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn extract_ascii_string(data: &[u8], start: usize, max_len: usize) -> Option<String> {
    let end = (start + max_len).min(data.len());
    let mut s = String::new();
    let mut found_printable = false;

    for &b in &data[start..end] {
        if b.is_ascii_graphic() || b == b' ' || b == b'_' {
            s.push(b as char);
            if b != b'_' && b != b' ' {
                found_printable = true;
            }
        } else if found_printable {
            break;
        } else {
            return None;
        }
    }

    if found_printable && s.len() >= 8 {
        let trimmed = s.trim_end_matches('_').trim().to_string();
        Some(trimmed)
    } else {
        None
    }
}

fn find_block_boundary(firmware: &[u8], header_offset: usize) -> usize {
    let block_sizes: &[usize] = &[
        0x0_4000,  // 16 KB
        0x1_0000,  // 64 KB
        0x2_0000,  // 128 KB
        0x4_0000,  // 256 KB
        0x8_0000,  // 512 KB
        0x10_0000, // 1 MB
    ];

    for &bs in block_sizes {
        let next_boundary = ((header_offset / bs) + 1).saturating_mul(bs);
        if next_boundary <= firmware.len() && next_boundary > header_offset {
            let gap = next_boundary - header_offset;
            if gap < 0x400 {
                let check_start = (header_offset + 32).min(next_boundary);
                let region_size = next_boundary - check_start;
                if region_size > 0 {
                    let ff_count = firmware[check_start..next_boundary]
                        .iter()
                        .filter(|&&b| b == 0xFF)
                        .count();
                    if ff_count > region_size / 2 {
                        return next_boundary;
                    }
                }
            }
        }
    }

    (header_offset + 0x200).min(firmware.len())
}

fn dedup_blocks(blocks: &mut Vec<SgbmBlock>) {
    let mut seen: std::collections::HashMap<(std::mem::Discriminant<SgbmBlockType>, usize), usize> =
        std::collections::HashMap::new();
    let mut to_remove = Vec::new();

    for (i, block) in blocks.iter().enumerate() {
        let key = (std::mem::discriminant(&block.block_type), block.block_end);
        if let Some(&prev_idx) = seen.get(&key) {
            if block.header_offset > blocks[prev_idx].header_offset {
                to_remove.push(prev_idx);
                seen.insert(key, i);
            } else {
                to_remove.push(i);
            }
        } else {
            seen.insert(key, i);
        }
    }

    to_remove.sort_unstable();
    to_remove.dedup();
    for idx in to_remove.into_iter().rev() {
        blocks.remove(idx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_ecu_pattern_mg1cs003() {
        let s = "#DME__861#D1#BTL#MDG1G_LK-CB_011_253.5_1.A#MG1CS003_LK";
        assert_eq!(extract_known_ecu_pattern(s), Some("MG1CS003".to_string()));
    }

    #[test]
    fn extract_ecu_pattern_mg1cs024() {
        let s = "#DME_86T0#C2#BTL#MDG1G_35up-CB_011_253.19_4.1.1#MG1CS024_35up";
        assert_eq!(extract_known_ecu_pattern(s), Some("MG1CS024".to_string()));
    }

    #[test]
    fn extract_ecu_pattern_mg1cs201() {
        let s = "#DME_88T0#D0#BTL#MDG1GI2SG_35UP-CB_011_253.13_2.3#MG1CS201_35UP";
        assert_eq!(extract_known_ecu_pattern(s), Some("MG1CS201".to_string()));
    }

    #[test]
    fn extract_ecu_pattern_mevd1728() {
        let s = "#DME-MEVD17.2.8______#C1#BTL##MEVD17.2.8-CB_L6C-D.6.2.0_G.5.7.0";
        assert_eq!(
            extract_known_ecu_pattern(s),
            Some("MEVD17.2.8".to_string())
        );
    }

    #[test]
    fn extract_ecu_pattern_mevd172() {
        let s = "#DME-MEVD17.2________#C2#BTL##MEVD17.2-CB_L6C-D.6.2.0_G.5.7.0";
        assert_eq!(extract_known_ecu_pattern(s), Some("MEVD17.2".to_string()));
    }

    #[test]
    fn extract_ecu_pattern_msd80() {
        let s = "REGEMSD80___TSW_33R22717205480--6577979003------";
        assert_eq!(extract_known_ecu_pattern(s), Some("MSD80".to_string()));
    }

    #[test]
    fn parse_bosch_btl_header() {
        let header = b"#DME__861#D1#BTL#MDG1G_LK-CB_011_253.5_1.A#MG1CS003_LK";
        let mut firmware = vec![0u8; 0x10000];
        let offset = 0xFE1E;
        firmware[offset..offset + header.len()].copy_from_slice(header);
        for b in &mut firmware[offset + header.len()..0xFFF0] {
            *b = 0xFF;
        }

        let result = parse_sgbm_headers(&firmware);
        assert_eq!(result.format, FirmwareFormat::BoschSgbm);
        assert_eq!(result.ecu_subvariant, Some("MG1CS003".to_string()));

        let btl = result
            .blocks
            .iter()
            .find(|b| b.block_type == SgbmBlockType::Btl);
        assert!(btl.is_some());
        assert_eq!(btl.unwrap().ecu_id, "MG1CS003");
    }

    #[test]
    fn parse_rege_header() {
        let header = b"REGEMSD80___TSW_33R22717205480--6577979003------";
        let mut firmware = vec![0u8; 4096];
        firmware[0x720..0x720 + header.len()].copy_from_slice(header);

        let result = parse_sgbm_headers(&firmware);
        assert_eq!(result.format, FirmwareFormat::SiemensRege);
        assert_eq!(result.ecu_subvariant, Some("MSD80".to_string()));
    }

    #[test]
    fn empty_firmware_returns_unknown() {
        let firmware = vec![0u8; 1024];
        let result = parse_sgbm_headers(&firmware);
        assert_eq!(result.format, FirmwareFormat::Unknown);
        assert!(result.blocks.is_empty());
        assert!(result.ecu_subvariant.is_none());
    }

    #[test]
    fn detect_subvariant_convenience() {
        let header = b"#DME_86T0#C2#BTL#MDG1G_35up-CB_011_253.19_4.1.1#MG1CS024_35up";
        let mut firmware = vec![0u8; 0x10000];
        let offset = 0xFE1E;
        firmware[offset..offset + header.len()].copy_from_slice(header);
        for b in &mut firmware[offset + header.len()..0xFFF0] {
            *b = 0xFF;
        }

        assert_eq!(
            detect_ecu_subvariant(&firmware),
            Some("MG1CS024".to_string())
        );
    }
}
