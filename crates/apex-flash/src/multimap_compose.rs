//! Multi-map composition — overlay multiple calibration slots onto a base calibration binary.
//!
//! Used to build a single flash image from a base calibration and per-slot
//! map data for ECUs that support multiple tune maps.

use apex_common::{CanaryError, EcuMemoryMap};

/// Configuration for composing a multi-map calibration image.
#[derive(Debug, Clone)]
pub struct MultiMapComposeConfig {
    /// Base calibration binary (full calibration sector).
    pub base_cal: Vec<u8>,
    /// Per-slot calibration data. Each entry is the raw map data for one slot.
    pub slot_data: Vec<Vec<u8>>,
    /// ECU memory map describing the calibration sector layout.
    pub memory_map: EcuMemoryMap,
}

/// Validate that all slot data entries are the same size and fit within the calibration sector.
pub fn validate_slots(config: &MultiMapComposeConfig) -> Result<(), CanaryError> {
    if config.slot_data.is_empty() {
        return Err(CanaryError::Internal("no slot data provided".into()));
    }

    let slot_size = config.slot_data[0].len();
    if slot_size == 0 {
        return Err(CanaryError::Internal("slot data is empty".into()));
    }

    for (i, slot) in config.slot_data.iter().enumerate() {
        if slot.len() != slot_size {
            return Err(CanaryError::Internal(format!(
                "slot {} size {} differs from slot 0 size {}",
                i,
                slot.len(),
                slot_size
            )));
        }
    }

    let cal = config
        .memory_map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector in memory map".into()))?;

    let total_required = slot_size.checked_mul(config.slot_data.len())
        .ok_or_else(|| CanaryError::Internal("multimap size overflow".into()))?;
    if total_required > cal.size as usize {
        return Err(CanaryError::FlashWriteRejected {
            reason: format!(
                "slot data total ({} bytes = {} slots × {} bytes) exceeds calibration sector size ({} bytes)",
                total_required,
                config.slot_data.len(),
                slot_size,
                cal.size
            ),
        });
    }

    if config.base_cal.len() != cal.size as usize {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "base calibration size {} does not match calibration sector size {}",
                config.base_cal.len(),
                cal.size
            ),
        });
    }

    Ok(())
}

/// Compose a multi-map calibration image by overlaying slot data onto the base calibration.
///
/// Each slot's data is written at `cal_start + slot_index * slot_size` within
/// the output buffer. The base calibration fills the rest of the image.
pub fn compose_multimap(config: &MultiMapComposeConfig) -> Result<Vec<u8>, CanaryError> {
    validate_slots(config)?;

    let mut output = config.base_cal.clone();
    let slot_size = config.slot_data[0].len();

    for (i, slot) in config.slot_data.iter().enumerate() {
        let offset = i * slot_size;
        let end = offset + slot_size;
        if end > output.len() {
            return Err(CanaryError::FlashWriteRejected {
                reason: format!(
                    "slot {} write at offset 0x{:08X}..0x{:08X} exceeds output buffer size 0x{:08X}",
                    i, offset, end, output.len()
                ),
            });
        }
        output[offset..end].copy_from_slice(slot);
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use apex_common::{EcuMemoryMap, ecu_type::MemorySector};

    fn test_memory_map(cal_size: u32) -> EcuMemoryMap {
        EcuMemoryMap {
            flash_start: 0x0000_0000,
            flash_size: cal_size + 0x1_0000,
            block_size: 0x100,
            transfer_size: 0x100,
            erase_required: true,
            sectors: Box::leak(Box::new([
                MemorySector {
                    name: "Bootloader",
                    start: 0,
                    size: 0x1_0000,
                    protected: true,
                },
                MemorySector {
                    name: "Calibration",
                    start: 0x1_0000,
                    size: cal_size,
                    protected: false,
                },
            ])),
        }
    }

    #[test]
    fn compose_two_slots() {
        let cal_size = 1024u32;
        let map = test_memory_map(cal_size);
        let base = vec![0xFFu8; cal_size as usize];
        let slot0 = vec![0xAAu8; 256];
        let slot1 = vec![0xBBu8; 256];

        let config = MultiMapComposeConfig {
            base_cal: base,
            slot_data: vec![slot0, slot1],
            memory_map: map,
        };

        let result = compose_multimap(&config).unwrap();
        assert_eq!(result.len(), cal_size as usize);
        assert!(result[..256].iter().all(|&b| b == 0xAA));
        assert!(result[256..512].iter().all(|&b| b == 0xBB));
        assert!(result[512..].iter().all(|&b| b == 0xFF));
    }

    #[test]
    fn validate_rejects_mismatched_slot_sizes() {
        let map = test_memory_map(1024);
        let config = MultiMapComposeConfig {
            base_cal: vec![0u8; 1024],
            slot_data: vec![vec![0u8; 256], vec![0u8; 128]],
            memory_map: map,
        };
        let err = validate_slots(&config).unwrap_err();
        assert!(err.to_string().contains("differs"), "got: {err}");
    }

    #[test]
    fn validate_rejects_empty_slots() {
        let map = test_memory_map(1024);
        let config = MultiMapComposeConfig {
            base_cal: vec![0u8; 1024],
            slot_data: vec![],
            memory_map: map,
        };
        let err = validate_slots(&config).unwrap_err();
        assert!(err.to_string().contains("no slot data"), "got: {err}");
    }

    #[test]
    fn validate_rejects_overflow() {
        let map = test_memory_map(512);
        let config = MultiMapComposeConfig {
            base_cal: vec![0u8; 512],
            slot_data: vec![vec![0u8; 256], vec![0u8; 256], vec![0u8; 256]],
            memory_map: map,
        };
        let err = validate_slots(&config).unwrap_err();
        assert!(err.to_string().contains("exceeds"), "got: {err}");
    }

    #[test]
    fn validate_rejects_wrong_base_size() {
        let map = test_memory_map(1024);
        let config = MultiMapComposeConfig {
            base_cal: vec![0u8; 512],
            slot_data: vec![vec![0u8; 256]],
            memory_map: map,
        };
        let err = validate_slots(&config).unwrap_err();
        assert!(err.to_string().contains("does not match"), "got: {err}");
    }

    #[test]
    fn compose_preserves_unslotted_region() {
        let cal_size = 1024u32;
        let map = test_memory_map(cal_size);
        let mut base = vec![0xCDu8; cal_size as usize];
        base[512..768].fill(0xEF);

        let slot0 = vec![0x11u8; 128];
        let config = MultiMapComposeConfig {
            base_cal: base,
            slot_data: vec![slot0],
            memory_map: map,
        };

        let result = compose_multimap(&config).unwrap();
        assert!(result[..128].iter().all(|&b| b == 0x11));
        assert!(result[128..512].iter().all(|&b| b == 0xCD));
        assert!(result[512..768].iter().all(|&b| b == 0xEF));
        assert!(result[768..].iter().all(|&b| b == 0xCD));
    }
}
