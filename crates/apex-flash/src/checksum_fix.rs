use apex_common::checksum::{
    fix_bosch10_be, fix_bosch10_le, fix_sgbm_block_crc, parse_ercosek, pflash_to_offset,
    ChecksumAlgorithm, SgbmBlockCrc,
};
use apex_common::CanaryError;

/// Fix all ERCOSEK/Bosch10 checksums in the given calibration buffer.
///
/// After patching flash options, the embedded Bosch10 checksums become invalid.
/// This function parses the ERCOSEK headers, translates PFlash addresses to
/// buffer-relative offsets, and writes correction values so the ECU accepts
/// the modified data.
///
/// `big_endian` indicates whether the ECU processor uses big-endian byte order.
/// MD1 (AURIX TC298) is always big-endian. MG1 is usually little-endian
/// (TC298/TriCore) but MG1CS003 on MPC5777M (PowerPC) is big-endian.
///
/// `cal_start` is the flash offset where the calibration region begins
/// (e.g. 0x130000 for MG1). Records whose address range falls outside the
/// buffer are silently skipped (they cover the program region, which isn't
/// being modified).
///
/// Returns the number of checksums that were corrected.
pub fn fix_checksums(data: &mut [u8], big_endian: bool, cal_start: u32) -> usize {

    let analysis = parse_ercosek(data);
    let mut fixed = 0;

    for record in &analysis.checksum_records {
        if !matches!(record.algorithm, ChecksumAlgorithm::Bosch10) {
            continue;
        }

        let from_offset = match pflash_to_offset(record.checksum_from) {
            Some(off) => off,
            None => continue,
        };
        let to_offset = match pflash_to_offset(record.checksum_to) {
            Some(off) => off,
            None => continue,
        };
        let correction_offset = match pflash_to_offset(record.current_checksum_pointer) {
            Some(off) => off,
            None => continue,
        };

        let buf_from = match from_offset.checked_sub(cal_start as usize) {
            Some(v) => v,
            None => continue,
        };
        let buf_to = match to_offset.checked_sub(cal_start as usize) {
            Some(v) => v,
            None => continue,
        };
        let buf_correction = match correction_offset.checked_sub(cal_start as usize) {
            Some(v) => v,
            None => continue,
        };

        if buf_to > data.len() || buf_correction >= data.len() {
            continue;
        }
        if buf_from >= buf_to {
            continue;
        }

        let corrected = if big_endian {
            fix_bosch10_be(
                data,
                buf_from,
                buf_to,
                record.checksum_init,
                record.checksum_mask,
                record.checksum_target,
                buf_correction,
            )
        } else {
            fix_bosch10_le(
                data,
                buf_from,
                buf_to,
                record.checksum_init,
                record.checksum_mask,
                record.checksum_target,
                buf_correction,
            )
        };

        if corrected {
            fixed += 1;
        }
    }

    fixed
}

/// Recompute the SGBM CRC-32 trailer of an MG1CS003 (MPC5777M) calibration
/// buffer.
///
/// `data` must hold the whole DST block, starting at flash offset
/// `cal_start`. Fails if no SGBM block header is found there — on this ECU
/// that means the buffer is not a calibration block and must not be flashed.
pub fn fix_sgbm_calibration_crc(
    data: &mut [u8],
    cal_start: u32,
) -> Result<SgbmBlockCrc, CanaryError> {
    let cal_start = cal_start as usize;
    fix_sgbm_block_crc(data, cal_start, cal_start).ok_or_else(|| CanaryError::FlashWriteRejected {
        reason: format!(
            "no SGBM block header at calibration start 0x{cal_start:X}: cannot set the \
             MG1CS003 (MPC5777M) calibration CRC, refusing to flash"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use apex_common::checksum::{
        verify_bosch10_le, FLAGS_CALIBRATION, SEGMENT_DELIM_A, SEGMENT_DELIM_B,
    };
    use apex_common::PFLASH_BASE;

    /// Build a synthetic buffer with a single ERCOSEK calibration checksum record.
    ///
    /// Layout:
    ///   [0x000..0x100]  dirty calibration data
    ///   [0x100..0x104]  correction pointer slot (zeroed)
    ///   [0x200..0x208]  FADECAFE CAFEAFFE (delimiter 1)
    ///   [0x208..0x220]  24-byte segment header (FLAGS_CALIBRATION)
    ///   [0x220..0x228]  FADECAFE CAFEAFFE (delimiter 2, makes total_size=24)
    ///   rest: padding
    fn build_synthetic_firmware(cal_start: u32) -> Vec<u8> {
        let region_size: usize = 0x400;
        let mut data = vec![0u8; region_size];

        let base_addr = PFLASH_BASE + cal_start;
        let from_addr = base_addr;
        let to_addr = base_addr + region_size as u32;
        let correction_addr = base_addr + 0x100;
        let prev_correction_addr = 0u32;

        data[0..4].copy_from_slice(&0x12345678u32.to_le_bytes());

        let d1 = 0x200;
        data[d1..d1 + 4].copy_from_slice(&SEGMENT_DELIM_A.to_le_bytes());
        data[d1 + 4..d1 + 8].copy_from_slice(&SEGMENT_DELIM_B.to_le_bytes());

        let h = d1 + 8;
        data[h..h + 4].copy_from_slice(&correction_addr.to_le_bytes());
        data[h + 4..h + 8].copy_from_slice(&prev_correction_addr.to_le_bytes());
        data[h + 8..h + 12].copy_from_slice(&FLAGS_CALIBRATION.to_le_bytes());
        data[h + 12..h + 16].copy_from_slice(&0u32.to_le_bytes());
        data[h + 16..h + 20].copy_from_slice(&from_addr.to_le_bytes());
        data[h + 20..h + 24].copy_from_slice(&to_addr.to_le_bytes());

        let d2 = h + 24;
        data[d2..d2 + 4].copy_from_slice(&SEGMENT_DELIM_A.to_le_bytes());
        data[d2 + 4..d2 + 8].copy_from_slice(&SEGMENT_DELIM_B.to_le_bytes());

        data
    }

    #[test]
    fn fix_checksums_corrects_bosch10() {
        let cal_start = 0x130000u32;
        let mut data = build_synthetic_firmware(cal_start);

        let (valid_before, _) = verify_bosch10_le(&data, 0, data.len(), 0, 0xFFFFFFFF, 0);
        assert!(!valid_before, "should be invalid before fix");

        let fixed = fix_checksums(&mut data, false, cal_start);
        assert_eq!(fixed, 1);

        let (valid_after, _) = verify_bosch10_le(&data, 0, data.len(), 0, 0xFFFFFFFF, 0);
        assert!(valid_after, "should be valid after fix");
    }

    #[test]
    fn fix_checksums_skips_out_of_range() {
        let cal_start = 0x130000u32;
        let mut data = vec![0u8; 0x100];
        let fixed = fix_checksums(&mut data, false, cal_start);
        assert_eq!(fixed, 0);
    }
}
