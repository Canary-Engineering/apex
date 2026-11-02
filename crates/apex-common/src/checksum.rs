//! Bosch ERCOSEK sector checksum types and algorithms.
//!
//! Bosch ECUs embed self-describing checksum records in the firmware binary.
//! Each record defines an address range, algorithm parameters, and a
//! correction pointer where a fixup value can be written.
//!
//! # Firmware Structure
//!
//! Firmware segments are delimited by `FADECAFE CAFEAFFE` 8-byte markers.
//! Each segment begins with a 24-byte record header (6 × u32 LE):
//!
//! | Word | flags=0x1000 (bootloader) | flags=0x1010 (program) |
//! |------|---------------------------|------------------------|
//! | 0    | correction_ptr (or 0)     | checksum_from          |
//! | 1    | end_marker                | checksum_to            |
//! | 2    | flags                     | flags                  |
//! | 3    | checksum / index          | index (packed)         |
//! | 4    | from_addr (PFlash)        | correction_ptr         |
//! | 5    | to_addr (PFlash)          | prev_correction_ptr    |
//!
//! The `DEADBEEF` sentinel marks the table header, which contains the
//! calibration start address at offset +36 from the sentinel.
//!
//! See `docs/BOSCH_CHECKSUMS.md` for the full reverse engineering writeup.

use std::fmt;

use crate::ecu_type::PFLASH_BASE;

fn read_u32_le(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .and_then(|s| s.try_into().ok())
        .map(u32::from_le_bytes)
}

fn read_u32_be(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .and_then(|s| s.try_into().ok())
        .map(u32::from_be_bytes)
}

/// Sentinel value used as the table header in Bosch ERCOSEK firmware.
pub const ERCOSEK_SENTINEL: u32 = 0xDEAD_BEEF;

/// Segment delimiter (first word of the 8-byte pair).
pub const SEGMENT_DELIM_A: u32 = 0xFADE_CAFE;

/// Segment delimiter (second word of the 8-byte pair).
pub const SEGMENT_DELIM_B: u32 = 0xCAFE_AFFE;

/// Mask value commonly found in TriCore/MPC5777M checksum configurations.
pub const COMMON_CHECKSUM_MASK: u32 = 0x0007_FF00;

/// Checksum algorithm type, as determined by the `checksumFlags` or
/// `checksumsAlgorithmIndex` fields in the ERCOSEK record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumAlgorithm {
    /// 16-bit summation.
    Sum16,
    /// 32-bit summation.
    Sum32,
    /// CRC-32 (IEEE polynomial).
    Crc32,
    /// Bosch proprietary algorithm #10: masked 32-bit sum with correction pointer.
    Bosch10,
    /// Unknown or unsupported algorithm.
    Unknown(u32),
}

impl fmt::Display for ChecksumAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sum16 => write!(f, "SUM16"),
            Self::Sum32 => write!(f, "SUM32"),
            Self::Crc32 => write!(f, "CRC32"),
            Self::Bosch10 => write!(f, "Bosch10"),
            Self::Unknown(id) => write!(f, "Unknown({id})"),
        }
    }
}

/// A single Bosch ERCOSEK sector checksum record, parsed from firmware.
///
/// These records are embedded in the firmware binary itself and define
/// the parameters for checksum verification and correction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecksumRecord {
    /// Start address of the region to checksum.
    pub checksum_from: u32,
    /// End address of the region to checksum (exclusive).
    pub checksum_to: u32,
    /// Initial accumulator value.
    pub checksum_init: u32,
    /// Mask applied to the final computed checksum.
    pub checksum_mask: u32,
    /// Expected checksum result after masking.
    pub checksum_target: u32,
    /// Index of this record in the table.
    pub checksum_index: u32,
    /// Algorithm selection flags.
    pub checksum_flags: u32,
    /// Address where the correction value is stored (must be within the
    /// checksummed range).
    pub current_checksum_pointer: u32,
    /// Previous correction value location (for rollback).
    pub previous_checksum_pointer: u32,
    /// Algorithm type determined from the flags.
    pub algorithm: ChecksumAlgorithm,
}

/// Result of checksum verification on a single record.
#[derive(Debug, Clone)]
pub struct ChecksumResult {
    /// The record that was checked.
    pub record_index: u32,
    /// Algorithm used.
    pub algorithm: ChecksumAlgorithm,
    /// Address range [from, to).
    pub from: u32,
    pub to: u32,
    /// Whether the checksum was valid.
    pub valid: bool,
    /// Computed checksum value (after masking).
    pub computed: u32,
    /// Expected checksum value.
    pub expected: u32,
}

/// Verify a Bosch10 checksum over a data range.
///
/// Computes a 32-bit wrapping sum of all little-endian words in
/// `data[from..to]`, initialized with `init`, masked with `mask`,
/// and compared against `target`.
pub fn verify_bosch10_le(
    data: &[u8],
    from: usize,
    to: usize,
    init: u32,
    mask: u32,
    target: u32,
) -> (bool, u32) {
    let mut sum = init;
    let mut offset = from;
    while offset + 4 <= to && offset + 4 <= data.len() {
        let word = u32::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]);
        sum = sum.wrapping_add(word);
        offset += 4;
    }
    let result = sum & mask;
    (result == target, result)
}

/// Fix a Bosch10 checksum by computing and writing a correction value.
///
/// Zeroes the correction pointer location, computes the sum, then writes the
/// delta needed to make the masked sum equal the target.
///
/// Returns `true` if a correction was applied, `false` if already valid.
pub fn fix_bosch10_le(
    data: &mut [u8],
    from: usize,
    to: usize,
    init: u32,
    mask: u32,
    target: u32,
    correction_ptr: usize,
) -> bool {
    if correction_ptr + 4 > data.len() || correction_ptr < from || correction_ptr + 4 > to {
        return false;
    }

    data[correction_ptr..correction_ptr + 4].copy_from_slice(&[0u8; 4]);

    let (valid, computed) = verify_bosch10_le(data, from, to, init, mask, target);
    if valid {
        return false;
    }

    let correction = target.wrapping_sub(computed);
    data[correction_ptr..correction_ptr + 4].copy_from_slice(&correction.to_le_bytes());
    true
}

/// Verify a Bosch10 checksum over a data range (big-endian variant for MPC5777M).
pub fn verify_bosch10_be(
    data: &[u8],
    from: usize,
    to: usize,
    init: u32,
    mask: u32,
    target: u32,
) -> (bool, u32) {
    let mut sum = init;
    let mut offset = from;
    while offset + 4 <= to && offset + 4 <= data.len() {
        let word = u32::from_be_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]);
        sum = sum.wrapping_add(word);
        offset += 4;
    }
    let result = sum & mask;
    (result == target, result)
}

/// Fix a Bosch10 checksum (big-endian variant for MPC5777M).
pub fn fix_bosch10_be(
    data: &mut [u8],
    from: usize,
    to: usize,
    init: u32,
    mask: u32,
    target: u32,
    correction_ptr: usize,
) -> bool {
    if correction_ptr + 4 > data.len() || correction_ptr < from || correction_ptr + 4 > to {
        return false;
    }

    data[correction_ptr..correction_ptr + 4].copy_from_slice(&[0u8; 4]);

    let (valid, computed) = verify_bosch10_be(data, from, to, init, mask, target);
    if valid {
        return false;
    }

    let correction = target.wrapping_sub(computed);
    data[correction_ptr..correction_ptr + 4].copy_from_slice(&correction.to_be_bytes());
    true
}

/// Compute a plain 32-bit wrapping sum over a data range (little-endian).
pub fn sum32_le(data: &[u8], from: usize, to: usize) -> u32 {
    let mut sum: u32 = 0;
    let mut offset = from;
    while offset + 4 <= to && offset + 4 <= data.len() {
        let word = u32::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]);
        sum = sum.wrapping_add(word);
        offset += 4;
    }
    sum
}

/// Compute a plain 32-bit wrapping sum over a data range (big-endian).
pub fn sum32_be(data: &[u8], from: usize, to: usize) -> u32 {
    let mut sum: u32 = 0;
    let mut offset = from;
    while offset + 4 <= to && offset + 4 <= data.len() {
        let word = u32::from_be_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]);
        sum = sum.wrapping_add(word);
        offset += 4;
    }
    sum
}

/// Compute a 16-bit wrapping sum over a data range (little-endian words).
pub fn sum16_le(data: &[u8], from: usize, to: usize) -> u16 {
    let mut sum: u16 = 0;
    let mut offset = from;
    while offset + 2 <= to && offset + 2 <= data.len() {
        let word = u16::from_le_bytes([data[offset], data[offset + 1]]);
        sum = sum.wrapping_add(word);
        offset += 2;
    }
    sum
}

/// CRC-32 (IEEE 802.3 polynomial) over a data range.
pub fn crc32_ieee(data: &[u8], from: usize, to: usize) -> u32 {
    let end = to.min(data.len());
    if from >= end {
        return 0;
    }
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in &data[from..end] {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    crc ^ 0xFFFF_FFFF
}

// ---------------------------------------------------------------------------
// ERCOSEK record parsing from firmware
// ---------------------------------------------------------------------------

/// Flags value indicating a bootloader-region checksum record.
pub const FLAGS_BOOTLOADER: u32 = 0x1000;

/// Flags value indicating a program-region checksum record (Bosch10).
pub const FLAGS_PROGRAM: u32 = 0x1010;

/// Flags value indicating a calibration-region checksum record.
pub const FLAGS_CALIBRATION: u32 = 0x1001;

/// A firmware segment delimited by `FADECAFE CAFEAFFE` markers.
///
/// Each segment starts with a 6-word (24-byte) header followed by
/// variable-length data (which may be zero bytes for metadata-only segments).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmwareSegment {
    /// File offset where this segment's header begins (after the delimiter).
    pub header_offset: usize,
    /// Total segment size in bytes (header + data, up to the next delimiter).
    pub total_size: usize,
    /// The 6-word header parsed from the segment start.
    pub header: SegmentHeader,
}

/// The 24-byte (6 × u32) header at the start of each firmware segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentHeader {
    /// Word 0 — correction pointer (flags=0x1000) or checksum_from (flags=0x1010).
    pub word0: u32,
    /// Word 1 — end marker (flags=0x1000) or checksum_to (flags=0x1010).
    pub word1: u32,
    /// Word 2 — algorithm/region flags.
    pub flags: u32,
    /// Word 3 — checksum value, hash, or packed index.
    pub checksum_or_index: u32,
    /// Word 4 — from_addr (flags=0x1000) or correction_ptr (flags=0x1010).
    pub word4: u32,
    /// Word 5 — to_addr (flags=0x1000) or prev_correction_ptr (flags=0x1010).
    pub word5: u32,
}

impl SegmentHeader {
    /// Interpret the header as a checksum record based on the flags field.
    ///
    /// Returns `None` if the flags value is unrecognized or the addresses
    /// are not plausible PFlash values.
    pub fn as_checksum_record(&self) -> Option<ChecksumRecord> {
        match self.flags {
            FLAGS_BOOTLOADER => {
                let from = self.word4;
                let to = self.word5;
                if to <= from {
                    return None;
                }
                Some(ChecksumRecord {
                    checksum_from: from,
                    checksum_to: to,
                    checksum_init: 0,
                    checksum_mask: 0xFFFF_FFFF,
                    checksum_target: 0,
                    checksum_index: self.checksum_or_index,
                    checksum_flags: self.flags,
                    current_checksum_pointer: self.word0,
                    previous_checksum_pointer: 0,
                    algorithm: ChecksumAlgorithm::Sum32,
                })
            }
            FLAGS_PROGRAM => {
                let from = self.word0;
                let to = self.word1;
                if to <= from {
                    return None;
                }
                Some(ChecksumRecord {
                    checksum_from: from,
                    checksum_to: to,
                    checksum_init: 0,
                    checksum_mask: 0xFFFF_FFFF,
                    checksum_target: 0,
                    checksum_index: self.checksum_or_index,
                    checksum_flags: self.flags,
                    current_checksum_pointer: self.word4,
                    previous_checksum_pointer: self.word5,
                    algorithm: ChecksumAlgorithm::Bosch10,
                })
            }
            FLAGS_CALIBRATION => {
                let from = self.word4;
                let to = self.word5;
                if to <= from {
                    return None;
                }
                Some(ChecksumRecord {
                    checksum_from: from,
                    checksum_to: to,
                    checksum_init: self.checksum_or_index,
                    checksum_mask: 0xFFFF_FFFF,
                    checksum_target: 0,
                    checksum_index: 0,
                    checksum_flags: self.flags,
                    current_checksum_pointer: self.word0,
                    previous_checksum_pointer: self.word1,
                    algorithm: ChecksumAlgorithm::Bosch10,
                })
            }
            _ => None,
        }
    }
}

/// Result of parsing ERCOSEK structures from a firmware binary.
#[derive(Debug, Clone)]
pub struct ErcosekAnalysis {
    /// All firmware segments found, in file order.
    pub segments: Vec<FirmwareSegment>,
    /// Checksum records extracted from metadata segments.
    pub checksum_records: Vec<ChecksumRecord>,
    /// Calibration start address (PFlash), extracted from the DEADBEEF header.
    pub cal_start: Option<u32>,
    /// Program code size, extracted from the DEADBEEF header.
    pub pst_code_size: Option<u32>,
}

/// Parse ERCOSEK checksum structures from a firmware binary.
///
/// Scans for `FADECAFE CAFEAFFE` segment delimiters and `DEADBEEF` table
/// headers. Extracts segment metadata, checksum records, and the calibration
/// start address.
pub fn parse_ercosek(firmware: &[u8]) -> ErcosekAnalysis {
    let delim_positions = find_delimiters(firmware);
    let mut segments = Vec::new();

    for i in 0..delim_positions.len() {
        let header_offset = delim_positions[i] + 8;
        if header_offset + 24 > firmware.len() {
            continue;
        }

        let total_size = if i + 1 < delim_positions.len() {
            delim_positions[i + 1] - header_offset
        } else {
            firmware.len() - header_offset
        };

        let header = SegmentHeader {
            word0: read_u32_le(firmware, header_offset).unwrap_or(0),
            word1: read_u32_le(firmware, header_offset + 4).unwrap_or(0),
            flags: read_u32_le(firmware, header_offset + 8).unwrap_or(0),
            checksum_or_index: read_u32_le(firmware, header_offset + 12).unwrap_or(0),
            word4: read_u32_le(firmware, header_offset + 16).unwrap_or(0),
            word5: read_u32_le(firmware, header_offset + 20).unwrap_or(0),
        };

        segments.push(FirmwareSegment {
            header_offset,
            total_size,
            header,
        });
    }

    let checksum_records: Vec<ChecksumRecord> = segments
        .iter()
        .filter(|s| s.total_size == 24)
        .filter_map(|s| s.header.as_checksum_record())
        .collect();

    let (cal_start, pst_code_size) = extract_cal_start_from_deadbeef(firmware);

    ErcosekAnalysis {
        segments,
        checksum_records,
        cal_start,
        pst_code_size,
    }
}

/// Extract calibration start address from the DEADBEEF table header.
///
/// The table header layout (offsets from DEADBEEF sentinel):
/// - +32: PST code size
/// - +36: calibration start (PFlash address)
///
/// Returns `(cal_start, pst_code_size)` where both are `Option<u32>`.
pub fn extract_cal_start_from_deadbeef(firmware: &[u8]) -> (Option<u32>, Option<u32>) {
    let sentinel = ERCOSEK_SENTINEL.to_le_bytes();
    let mut pos = 0;
    while pos + 40 <= firmware.len() {
        let idx = match firmware[pos..].windows(4).position(|w| w == sentinel) {
            Some(i) => pos + i,
            None => break,
        };

        let cal_offset = idx + 36;
        if cal_offset + 4 <= firmware.len() {
            let cal_val = read_u32_le(firmware, cal_offset).unwrap_or(0);
            if (0x8010_0000..=0x8200_0000).contains(&cal_val) {
                let size_offset = idx + 32;
                let pst_size = read_u32_le(firmware, size_offset).unwrap_or(0);
                return (Some(cal_val), Some(pst_size));
            }
        }
        pos = idx + 4;
    }
    (None, None)
}

/// Convert a PFlash address to a file offset by subtracting the PFlash base.
///
/// Returns `None` if the address is not in the PFlash range.
pub fn pflash_to_offset(addr: u32) -> Option<usize> {
    if addr >= PFLASH_BASE {
        Some((addr - PFLASH_BASE) as usize)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// TC298/AURIX checksum parsing (fixed-offset table format)
// ---------------------------------------------------------------------------

/// TC298 type discriminator for CRC-32 (Motorola/IEEE).
pub const TC298_TYPE_CRC32: u8 = 0xB5;

/// TC298 type discriminator for Bosch10 (masked 32-bit sum).
pub const TC298_TYPE_BOSCH10: u8 = 0x78;

/// Sentinel value inserted by BM3 at sector boundaries in AURIX firmware.
pub const SENTINEL_FEEDAFFE: u32 = 0xFEED_AFFE;

/// Second sentinel marker written at sector-end minus 4 bytes.
pub const SENTINEL_TC298_MARKER: u32 = 0x180E_82BB;

/// Firmware byte offset where the TC298 record count is stored.
const TC298_RECORD_COUNT_OFFSET: usize = 0x13;

/// Firmware byte offset where TC298 checksum records begin.
const TC298_RECORDS_START: usize = 0x50;

/// Size of a single TC298 checksum record in bytes.
const TC298_RECORD_SIZE: usize = 16;

/// Internal PFlash size boundary for external flash offset correction.
const TC298_INTERNAL_FLASH_BOUNDARY: u32 = 0x80_0000;

/// Offset subtracted from addresses beyond the internal flash boundary.
const TC298_EXTERNAL_FLASH_CORRECTION: u32 = 0x60_0000;

/// Address mask applied by BM3 `fixChecksumOnRecord` (BIC #0xFF000000).
const TC298_ADDR_MASK: u32 = 0x00FF_FFFF;

/// A TC298/AURIX checksum record parsed from firmware.
///
/// TC298 firmware stores checksum records at fixed offsets (starting at 0x50)
/// rather than using `FADECAFE` delimiters. Each record is 16 bytes with the
/// algorithm type encoded in the MSB of word 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tc298ChecksumRecord {
    /// Start address of the checksum range (24-bit, top byte is flags).
    pub checksum_from: u32,
    /// End address of the checksum range (24-bit, top byte is flags).
    pub checksum_to: u32,
    /// Raw word 2 value (init/mask, with type discriminator in MSB).
    pub init_mask_raw: u32,
    /// Expected checksum result.
    pub checksum_target: u32,
    /// Algorithm determined from the type discriminator byte.
    pub algorithm: ChecksumAlgorithm,
    /// Raw type discriminator byte (0xB5 = CRC32, 0x78 = Bosch10).
    pub type_byte: u8,
}

/// Result of parsing TC298/AURIX checksum structures from firmware.
#[derive(Debug, Clone)]
pub struct Tc298Analysis {
    /// Number of checksum records (from byte at firmware offset 0x13).
    pub record_count: u8,
    /// Parsed checksum records.
    pub records: Vec<Tc298ChecksumRecord>,
    /// Whether `DEADBEEF` sentinels were found at expected sector boundaries.
    pub has_deadbeef_sentinels: bool,
}

/// Parse TC298/AURIX checksum records from firmware.
///
/// TC298 firmware uses a fixed-offset table (not `FADECAFE` delimiters):
/// - Record count at byte 0x13
/// - Records start at offset 0x50, each 16 bytes
/// - Address fields have type/flag info in the top byte (masked with BIC #0xFF000000)
/// - Type discriminator at byte +0x0B of each record selects the algorithm
///
/// Returns `None` if the firmware is too small or record count is implausible.
pub fn parse_tc298_checksums(firmware: &[u8]) -> Option<Tc298Analysis> {
    if firmware.len() < TC298_RECORDS_START + TC298_RECORD_SIZE {
        return None;
    }

    let record_count = firmware[TC298_RECORD_COUNT_OFFSET];
    if record_count == 0 || record_count > 64 {
        return None;
    }

    let mut records = Vec::new();
    for i in 0..record_count as usize {
        let base = TC298_RECORDS_START + i * TC298_RECORD_SIZE;
        if base + TC298_RECORD_SIZE > firmware.len() {
            break;
        }

        let raw_from = read_u32_le(firmware, base).unwrap_or(0);
        let raw_to = read_u32_le(firmware, base + 4).unwrap_or(0);
        let init_mask_raw = read_u32_le(firmware, base + 8).unwrap_or(0);
        let target = read_u32_le(firmware, base + 12).unwrap_or(0);

        let type_byte = firmware[base + 0x0B];

        let algorithm = match type_byte {
            TC298_TYPE_CRC32 => ChecksumAlgorithm::Crc32,
            TC298_TYPE_BOSCH10 => ChecksumAlgorithm::Bosch10,
            _ => {
                tracing::warn!(
                    "unknown TC298 checksum type byte: 0x{type_byte:02X}, treating as Bosch10"
                );
                ChecksumAlgorithm::Bosch10
            }
        };

        records.push(Tc298ChecksumRecord {
            checksum_from: raw_from & TC298_ADDR_MASK,
            checksum_to: raw_to & TC298_ADDR_MASK,
            init_mask_raw,
            checksum_target: target,
            algorithm,
            type_byte,
        });
    }

    let has_deadbeef = firmware.len() >= 0x2_8004
        && read_u32_le(firmware, 0x2_8000) == Some(ERCOSEK_SENTINEL);

    Some(Tc298Analysis {
        record_count,
        records,
        has_deadbeef_sentinels: has_deadbeef,
    })
}

/// Apply external flash offset correction for TC298/MPC5777M firmware.
///
/// Firmware binaries pack internal PFlash (8 MB at offsets 0x000000–0x7FFFFF)
/// followed by external QSPI flash data. Checksum addresses beyond the
/// 0x800000 boundary need correction: `address -= 0x600000`.
pub fn fix_offset_for_external_flash(address: u32) -> u32 {
    if address >= TC298_INTERNAL_FLASH_BOUNDARY {
        address - TC298_EXTERNAL_FLASH_CORRECTION
    } else {
        address
    }
}

// ---------------------------------------------------------------------------
// SGBM block CRC-32 (MG1CS003 / MPC5777M)
// ---------------------------------------------------------------------------
//
// MPC5777M images carry no ERCOSEK (FADECAFE) records. Instead every SGBM
// block (BTL, PST, DST) starts with a big-endian header at block + 0x100:
//
//   +0x00  block magic   0x020000_50 (BTL) / _60 (PST) / _70 (DST)
//   +0x04  trailer addr  (SGBM address, 0x09000000-based)
//   +0x08  next block    (SGBM address of the next block's start; 0 = last)
//
// The CRC-32/IEEE of `[block + 0x100, trailer + 0x518)` is stored big-endian
// at `trailer + 0x518`. Verified on all three blocks of every B58 Gen1 dump in
// BMW-XDFs/B58gen1 and on a real 440i MHD backup (ROM 00003076501D02).

/// Offset of the SGBM block header from the block start.
pub const SGBM_BLOCK_HEADER_OFFSET: usize = 0x100;

/// Base of the address space used inside SGBM block headers (flash offset 0).
pub const SGBM_ADDR_BASE: u32 = 0x0900_0000;

/// Offset of the stored CRC-32 from the block's trailer address.
pub const SGBM_TRAILER_CRC_OFFSET: usize = 0x518;

/// Mask/value identifying an SGBM block header magic word (`0x020000xx`).
const SGBM_BLOCK_MAGIC_MASK: u32 = 0xFFFF_FF00;
const SGBM_BLOCK_MAGIC: u32 = 0x0200_0000;

/// CRC state of one SGBM block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SgbmBlockCrc {
    /// Flash offset of the block start.
    pub block_start: usize,
    /// Header magic word (`0x02000050` BTL, `…60` PST, `…70` DST).
    pub magic: u32,
    /// Flash offset where the CRC range begins (`block_start + 0x100`).
    pub crc_from: usize,
    /// Flash offset of the stored CRC (also the exclusive end of the range).
    pub crc_slot: usize,
    /// Flash offset of the next block, or `None` for the last block.
    pub next_block: Option<usize>,
    /// CRC currently stored in the image.
    pub stored: u32,
    /// CRC computed over the block contents.
    pub computed: u32,
}

impl SgbmBlockCrc {
    /// Whether the stored CRC matches the block contents.
    pub fn is_valid(&self) -> bool {
        self.stored == self.computed
    }
}

/// Read the SGBM block at flash offset `block_start` from `data`, where
/// `data[0]` sits at flash offset `base_offset` (0 for a full image, the
/// calibration start for a calibration-only buffer).
///
/// Returns `None` if there is no SGBM block header there or its trailer
/// falls outside `data`.
pub fn sgbm_block_crc(data: &[u8], base_offset: usize, block_start: usize) -> Option<SgbmBlockCrc> {
    let to_buf = |flash_off: usize| flash_off.checked_sub(base_offset);
    let hdr = to_buf(block_start.checked_add(SGBM_BLOCK_HEADER_OFFSET)?)?;

    let magic = read_u32_be(data, hdr)?;
    if magic & SGBM_BLOCK_MAGIC_MASK != SGBM_BLOCK_MAGIC {
        return None;
    }
    let trailer = read_u32_be(data, hdr + 4)?.checked_sub(SGBM_ADDR_BASE)? as usize;
    let next = read_u32_be(data, hdr + 8)?;

    let crc_slot = trailer.checked_add(SGBM_TRAILER_CRC_OFFSET)?;
    let crc_from = block_start + SGBM_BLOCK_HEADER_OFFSET;
    if crc_slot <= crc_from {
        return None;
    }
    let (buf_from, buf_slot) = (to_buf(crc_from)?, to_buf(crc_slot)?);
    let stored = read_u32_be(data, buf_slot)?;

    let next_block = match next {
        0 => None,
        n => {
            let n = n.checked_sub(SGBM_ADDR_BASE)? as usize;
            // The chain must move forward past this block's trailer.
            if n < crc_slot + 4 {
                return None;
            }
            Some(n)
        }
    };

    Some(SgbmBlockCrc {
        block_start,
        magic,
        crc_from,
        crc_slot,
        next_block,
        stored,
        computed: crc32_ieee(data, buf_from, buf_slot),
    })
}

/// Walk the SGBM block chain of a full-flash image starting at offset 0 and
/// report the CRC state of every block (BTL → PST → DST on MG1CS003).
///
/// Returns an empty list when the image has no SGBM block header at 0x100.
pub fn verify_sgbm_block_crcs(firmware: &[u8]) -> Vec<SgbmBlockCrc> {
    let mut blocks = Vec::new();
    let mut start = Some(0usize);
    while let Some(s) = start {
        let Some(block) = sgbm_block_crc(firmware, 0, s) else { break };
        start = block.next_block;
        blocks.push(block);
    }
    blocks
}

/// Recompute and store the CRC of the SGBM block at flash offset
/// `block_start` (see [`sgbm_block_crc`] for `base_offset`).
///
/// Returns the block state after fixing (`stored == computed`), or `None` if
/// no SGBM block header was found.
pub fn fix_sgbm_block_crc(
    data: &mut [u8],
    base_offset: usize,
    block_start: usize,
) -> Option<SgbmBlockCrc> {
    let mut block = sgbm_block_crc(data, base_offset, block_start)?;
    let slot = block.crc_slot - base_offset;
    data[slot..slot + 4].copy_from_slice(&block.computed.to_be_bytes());
    block.stored = block.computed;
    Some(block)
}

fn find_delimiters(firmware: &[u8]) -> Vec<usize> {
    let needle = [
        SEGMENT_DELIM_A.to_le_bytes(),
        SEGMENT_DELIM_B.to_le_bytes(),
    ]
    .concat();
    let mut positions = Vec::new();
    let mut pos = 0;
    while pos + 8 <= firmware.len() {
        match firmware[pos..].windows(8).position(|w| w == needle) {
            Some(i) => {
                positions.push(pos + i);
                pos = pos + i + 8;
            }
            None => break,
        }
    }
    positions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bosch10_verify_valid() {
        let mut data = vec![0u8; 16];
        // Set up: init=0, mask=0xFFFFFFFF, target=0x0A
        // Write word 0x0A at offset 0
        data[0..4].copy_from_slice(&0x0Au32.to_le_bytes());
        let (valid, computed) = verify_bosch10_le(&data, 0, 16, 0, 0xFFFF_FFFF, 0x0A);
        assert!(valid);
        assert_eq!(computed, 0x0A);
    }

    #[test]
    fn bosch10_verify_invalid() {
        let data = vec![0u8; 16];
        let (valid, _) = verify_bosch10_le(&data, 0, 16, 0, 0xFFFF_FFFF, 0x0A);
        assert!(!valid);
    }

    #[test]
    fn bosch10_fix_applies_correction() {
        let mut data = vec![0u8; 16];
        data[0..4].copy_from_slice(&0x05u32.to_le_bytes());
        // target=0x0A, correction_ptr at offset 4
        let fixed = fix_bosch10_le(&mut data, 0, 16, 0, 0xFFFF_FFFF, 0x0A, 4);
        assert!(fixed);
        // Verify the correction value
        let correction = u32::from_le_bytes(data[4..8].try_into().unwrap());
        assert_eq!(correction, 0x05); // 0x0A - 0x05 = 0x05
        // Now verify passes
        let (valid, _) = verify_bosch10_le(&data, 0, 16, 0, 0xFFFF_FFFF, 0x0A);
        assert!(valid);
    }

    #[test]
    fn bosch10_fix_with_mask() {
        let mut data = vec![0u8; 16];
        data[0..4].copy_from_slice(&0x00FF_0100u32.to_le_bytes());
        // mask=0x0007FF00, target=0x0001FF00
        let fixed = fix_bosch10_le(&mut data, 0, 16, 0, 0x0007_FF00, 0x0001_FF00, 4);
        assert!(fixed);
        let (valid, _) = verify_bosch10_le(&data, 0, 16, 0, 0x0007_FF00, 0x0001_FF00);
        assert!(valid);
    }

    #[test]
    fn bosch10_fix_noop_when_already_valid() {
        let mut data = vec![0u8; 16];
        data[0..4].copy_from_slice(&0x0Au32.to_le_bytes());
        let fixed = fix_bosch10_le(&mut data, 0, 16, 0, 0xFFFF_FFFF, 0x0A, 4);
        assert!(!fixed);
        let correction = u32::from_le_bytes(data[4..8].try_into().unwrap());
        assert_eq!(correction, 0);
    }

    #[test]
    fn bosch10_be_verify_valid() {
        let mut data = vec![0u8; 16];
        data[0..4].copy_from_slice(&0x0Au32.to_be_bytes());
        let (valid, computed) = verify_bosch10_be(&data, 0, 16, 0, 0xFFFF_FFFF, 0x0A);
        assert!(valid);
        assert_eq!(computed, 0x0A);
    }

    #[test]
    fn bosch10_be_fix_applies_correction() {
        let mut data = vec![0u8; 16];
        data[0..4].copy_from_slice(&0x05u32.to_be_bytes());
        let fixed = fix_bosch10_be(&mut data, 0, 16, 0, 0xFFFF_FFFF, 0x0A, 4);
        assert!(fixed);
        let correction = u32::from_be_bytes(data[4..8].try_into().unwrap());
        assert_eq!(correction, 0x05);
        let (valid, _) = verify_bosch10_be(&data, 0, 16, 0, 0xFFFF_FFFF, 0x0A);
        assert!(valid);
    }

    #[test]
    fn sum32_le_computes_correctly() {
        let mut data = vec![0u8; 12];
        data[0..4].copy_from_slice(&1u32.to_le_bytes());
        data[4..8].copy_from_slice(&2u32.to_le_bytes());
        data[8..12].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(sum32_le(&data, 0, 12), 6);
    }

    #[test]
    fn sum16_le_computes_correctly() {
        let mut data = vec![0u8; 6];
        data[0..2].copy_from_slice(&10u16.to_le_bytes());
        data[2..4].copy_from_slice(&20u16.to_le_bytes());
        data[4..6].copy_from_slice(&30u16.to_le_bytes());
        assert_eq!(sum16_le(&data, 0, 6), 60);
    }

    #[test]
    fn crc32_ieee_known_value() {
        let data = b"123456789";
        assert_eq!(crc32_ieee(data, 0, 9), 0xCBF4_3926);
    }

    #[test]
    fn pflash_to_offset_valid() {
        assert_eq!(pflash_to_offset(0x8020_0000), Some(0x20_0000));
        assert_eq!(pflash_to_offset(0x8000_0000), Some(0));
    }

    #[test]
    fn pflash_to_offset_below_base() {
        assert_eq!(pflash_to_offset(0x0080_0000), None);
    }

    #[test]
    fn find_delimiters_finds_pairs() {
        let mut data = vec![0u8; 64];
        // Place a FADECAFE+CAFEAFFE at offset 16
        data[16..20].copy_from_slice(&SEGMENT_DELIM_A.to_le_bytes());
        data[20..24].copy_from_slice(&SEGMENT_DELIM_B.to_le_bytes());
        // Place another at offset 48
        data[48..52].copy_from_slice(&SEGMENT_DELIM_A.to_le_bytes());
        data[52..56].copy_from_slice(&SEGMENT_DELIM_B.to_le_bytes());

        let positions = find_delimiters(&data);
        assert_eq!(positions, vec![16, 48]);
    }

    #[test]
    fn parse_ercosek_extracts_segments() {
        let mut firmware = vec![0u8; 128];
        // Delimiter at offset 0
        firmware[0..4].copy_from_slice(&SEGMENT_DELIM_A.to_le_bytes());
        firmware[4..8].copy_from_slice(&SEGMENT_DELIM_B.to_le_bytes());
        // 24-byte segment header (flags=0x1000, from=0x80000010, to=0x80000020)
        firmware[16..20].copy_from_slice(&0x1000u32.to_le_bytes()); // flags
        firmware[24..28].copy_from_slice(&0x8000_0010u32.to_le_bytes()); // from
        firmware[28..32].copy_from_slice(&0x8000_0020u32.to_le_bytes()); // to
        // Delimiter at offset 32
        firmware[32..36].copy_from_slice(&SEGMENT_DELIM_A.to_le_bytes());
        firmware[36..40].copy_from_slice(&SEGMENT_DELIM_B.to_le_bytes());

        let analysis = parse_ercosek(&firmware);
        assert_eq!(analysis.segments.len(), 2);
        assert_eq!(analysis.segments[0].total_size, 24);
        assert_eq!(analysis.checksum_records.len(), 1);
        assert_eq!(analysis.checksum_records[0].checksum_from, 0x8000_0010);
        assert_eq!(analysis.checksum_records[0].checksum_to, 0x8000_0020);
    }

    #[test]
    fn extract_cal_start_from_deadbeef_finds_address() {
        let mut firmware = vec![0u8; 64];
        firmware[0..4].copy_from_slice(&ERCOSEK_SENTINEL.to_le_bytes());
        // PST code size at +32
        firmware[32..36].copy_from_slice(&0x0015_FC04u32.to_le_bytes());
        // cal_start at +36
        firmware[36..40].copy_from_slice(&0x8020_0000u32.to_le_bytes());

        let (cal_start, pst_size) = extract_cal_start_from_deadbeef(&firmware);
        assert_eq!(cal_start, Some(0x8020_0000));
        assert_eq!(pst_size, Some(0x0015_FC04));
    }

    #[test]
    fn segment_header_bootloader_record() {
        let header = SegmentHeader {
            word0: 0,
            word1: 0x8000_FB74,
            flags: FLAGS_BOOTLOADER,
            checksum_or_index: 0x0012_0431,
            word4: 0x8000_0078,
            word5: 0x8000_0203,
        };
        let record = header.as_checksum_record().unwrap();
        assert_eq!(record.checksum_from, 0x8000_0078);
        assert_eq!(record.checksum_to, 0x8000_0203);
        assert_eq!(record.algorithm, ChecksumAlgorithm::Sum32);
    }

    #[test]
    fn segment_header_program_record() {
        let header = SegmentHeader {
            word0: 0x8000_FB78,
            word1: 0x8017_FB74,
            flags: FLAGS_PROGRAM,
            checksum_or_index: 0x0004_0441,
            word4: 0x8005_3A48,
            word5: 0x8006_6337,
        };
        let record = header.as_checksum_record().unwrap();
        assert_eq!(record.checksum_from, 0x8000_FB78);
        assert_eq!(record.checksum_to, 0x8017_FB74);
        assert_eq!(record.current_checksum_pointer, 0x8005_3A48);
        assert_eq!(record.algorithm, ChecksumAlgorithm::Bosch10);
    }

    #[test]
    fn tc298_parse_two_records() {
        let mut firmware = vec![0u8; 0x100];
        firmware[TC298_RECORD_COUNT_OFFSET] = 2;

        // Record 0 at offset 0x50: Bosch10, from=0x100, to=0x200
        let base0 = TC298_RECORDS_START;
        firmware[base0..base0 + 4].copy_from_slice(&0x0000_0100u32.to_le_bytes());
        firmware[base0 + 4..base0 + 8].copy_from_slice(&0x0000_0200u32.to_le_bytes());
        // Word 2 with type byte 0x78 (Bosch10) in MSB
        firmware[base0 + 8..base0 + 12].copy_from_slice(&0x7800_0000u32.to_le_bytes());
        firmware[base0 + 12..base0 + 16].copy_from_slice(&0xAABB_CCDDu32.to_le_bytes());

        // Record 1 at offset 0x60: CRC32, from=0x300, to=0x400
        let base1 = TC298_RECORDS_START + TC298_RECORD_SIZE;
        firmware[base1..base1 + 4].copy_from_slice(&0xFF00_0300u32.to_le_bytes());
        firmware[base1 + 4..base1 + 8].copy_from_slice(&0xFF00_0400u32.to_le_bytes());
        firmware[base1 + 8..base1 + 12].copy_from_slice(&0xB500_0000u32.to_le_bytes());
        firmware[base1 + 12..base1 + 16].copy_from_slice(&0x1234_5678u32.to_le_bytes());

        let analysis = parse_tc298_checksums(&firmware).unwrap();
        assert_eq!(analysis.record_count, 2);
        assert_eq!(analysis.records.len(), 2);

        assert_eq!(analysis.records[0].checksum_from, 0x0100);
        assert_eq!(analysis.records[0].checksum_to, 0x0200);
        assert_eq!(analysis.records[0].algorithm, ChecksumAlgorithm::Bosch10);
        assert_eq!(analysis.records[0].checksum_target, 0xAABB_CCDD);

        assert_eq!(analysis.records[1].checksum_from, 0x0300);
        assert_eq!(analysis.records[1].checksum_to, 0x0400);
        assert_eq!(analysis.records[1].algorithm, ChecksumAlgorithm::Crc32);
        assert_eq!(analysis.records[1].checksum_target, 0x1234_5678);
    }

    #[test]
    fn tc298_addr_mask_strips_top_byte() {
        let mut firmware = vec![0u8; 0x80];
        firmware[TC298_RECORD_COUNT_OFFSET] = 1;
        let base = TC298_RECORDS_START;
        firmware[base..base + 4].copy_from_slice(&0xAB12_3456u32.to_le_bytes());
        firmware[base + 4..base + 8].copy_from_slice(&0xCD78_9ABCu32.to_le_bytes());
        firmware[base + 8..base + 12].copy_from_slice(&0x7800_0000u32.to_le_bytes());
        firmware[base + 12..base + 16].copy_from_slice(&0u32.to_le_bytes());

        let analysis = parse_tc298_checksums(&firmware).unwrap();
        assert_eq!(analysis.records[0].checksum_from, 0x12_3456);
        assert_eq!(analysis.records[0].checksum_to, 0x78_9ABC);
    }

    #[test]
    fn tc298_rejects_zero_record_count() {
        let mut firmware = vec![0u8; 0x80];
        firmware[TC298_RECORD_COUNT_OFFSET] = 0;
        assert!(parse_tc298_checksums(&firmware).is_none());
    }

    #[test]
    fn tc298_rejects_implausible_record_count() {
        let mut firmware = vec![0u8; 0x80];
        firmware[TC298_RECORD_COUNT_OFFSET] = 65;
        assert!(parse_tc298_checksums(&firmware).is_none());
    }

    #[test]
    fn external_flash_offset_correction() {
        assert_eq!(fix_offset_for_external_flash(0x100), 0x100);
        assert_eq!(fix_offset_for_external_flash(0x7F_FFFF), 0x7F_FFFF);
        assert_eq!(fix_offset_for_external_flash(0x80_0000), 0x20_0000);
        assert_eq!(fix_offset_for_external_flash(0x80_0001), 0x20_0001);
        assert_eq!(fix_offset_for_external_flash(0x90_0000), 0x30_0000);
    }

    /// Two-block SGBM image: block A at 0x0000 (trailer 0x0800), block B at
    /// 0x1000 (trailer 0x1800, last). Both CRC slots start zeroed.
    fn build_sgbm_image() -> Vec<u8> {
        let mut fw = vec![0u8; 0x2000];
        let put = |fw: &mut Vec<u8>, off: usize, v: u32| fw[off..off + 4].copy_from_slice(&v.to_be_bytes());
        put(&mut fw, 0x0100, 0x0200_0050);
        put(&mut fw, 0x0104, SGBM_ADDR_BASE + 0x0800);
        put(&mut fw, 0x0108, SGBM_ADDR_BASE + 0x1000);
        put(&mut fw, 0x1100, 0x0200_0070);
        put(&mut fw, 0x1104, SGBM_ADDR_BASE + 0x1800);
        put(&mut fw, 0x1108, 0);
        for (i, b) in fw[0x200..0x600].iter_mut().enumerate() {
            *b = i as u8;
        }
        for (i, b) in fw[0x1200..0x1500].iter_mut().enumerate() {
            *b = (i * 7) as u8;
        }
        fw
    }

    #[test]
    fn sgbm_block_chain_and_fix() {
        let mut fw = build_sgbm_image();
        let blocks = verify_sgbm_block_crcs(&fw);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].crc_slot, 0x0800 + SGBM_TRAILER_CRC_OFFSET);
        assert_eq!(blocks[0].next_block, Some(0x1000));
        assert_eq!(blocks[1].next_block, None);
        assert!(blocks.iter().all(|b| !b.is_valid()));

        for b in &blocks {
            let fixed = fix_sgbm_block_crc(&mut fw, 0, b.block_start).expect("block");
            assert!(fixed.is_valid());
            assert_eq!(fixed.computed, crc32_ieee(&fw, b.crc_from, b.crc_slot));
        }
        assert!(verify_sgbm_block_crcs(&fw).iter().all(SgbmBlockCrc::is_valid));
    }

    #[test]
    fn sgbm_block_fix_on_calibration_only_buffer() {
        let full = build_sgbm_image();
        let mut cal = full[0x1000..].to_vec();
        let fixed = fix_sgbm_block_crc(&mut cal, 0x1000, 0x1000).expect("block");
        assert!(fixed.is_valid());

        let mut full_fixed = full.clone();
        fix_sgbm_block_crc(&mut full_fixed, 0, 0x1000).unwrap();
        assert_eq!(cal, full_fixed[0x1000..]);
    }

    #[test]
    fn sgbm_block_rejects_non_sgbm_data() {
        assert!(verify_sgbm_block_crcs(&[0u8; 0x2000]).is_empty());
        assert!(sgbm_block_crc(&[0xC3; 0x2000], 0, 0).is_none());

        // Trailer pointing past the buffer.
        let mut fw = build_sgbm_image();
        fw[0x1104..0x1108].copy_from_slice(&(SGBM_ADDR_BASE + 0x4000).to_be_bytes());
        assert!(sgbm_block_crc(&fw, 0, 0x1000).is_none());

        // Next-block pointer that loops backwards stops the chain.
        let mut fw = build_sgbm_image();
        fw[0x0108..0x010C].copy_from_slice(&SGBM_ADDR_BASE.to_be_bytes());
        assert!(verify_sgbm_block_crcs(&fw).is_empty());
    }
}
