//! # apex-backup
//!
//! ECU backup (full ROM dump) and restore-to-stock operations.
//!
//! Uses UDS RequestUpload (0x35) + TransferData (0x36) to read the
//! calibration area. Restore uses the same flash flow as apex-flash.

use apex_common::{
    ecu_type::PFLASH_BASE, CanaryError, EcuId, EcuType, ProgressCallback, ProgressEvent,
    ProgressPhase,
};
use apex_transport::Transport;
use chrono::Utc;
use serde::{Deserialize, Serialize};

/// A complete ECU backup with metadata.
///
/// # Serialization
///
/// The `data` field is excluded from JSON serialization (`#[serde(skip)]`)
/// because backup data can be 7-30 MB. When deserializing from JSON, `data`
/// will be an empty `Vec`. The raw data must be stored/loaded separately
/// (e.g., as a companion `.bin` file alongside the JSON metadata).
///
/// Use [`has_data()`](Self::has_data) to check whether the backup contains
/// actual calibration bytes before attempting a restore.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcuBackup {
    /// The ECU this backup was taken from.
    pub ecu_id: EcuId,
    /// When the backup was created.
    pub created_at: chrono::DateTime<Utc>,
    /// CRC32 checksum of the raw backup data.
    pub checksum: u32,
    /// Size of the backup data in bytes.
    pub size: u32,
    /// Raw backup data (calibration area bytes).
    ///
    /// Excluded from JSON serialization. When loading from JSON, this will
    /// be empty — the raw data must be loaded separately and attached.
    #[serde(skip)]
    pub data: Vec<u8>,
}

impl EcuBackup {
    /// Returns `true` if this backup contains actual calibration data.
    ///
    /// A backup deserialized from JSON will have empty data; this method
    /// lets callers detect that before attempting a restore.
    pub fn has_data(&self) -> bool {
        !self.data.is_empty()
    }

    /// Validate that the backup data matches the stored checksum and size.
    pub fn validate(&self) -> Result<(), CanaryError> {
        if !self.has_data() {
            return Err(CanaryError::InvalidTuneFile {
                reason: "backup data is empty — was this loaded from JSON without \
                         attaching the raw .bin data?"
                    .into(),
            });
        }
        if self.data.len() != self.size as usize {
            return Err(CanaryError::InvalidTuneFile {
                reason: format!(
                    "backup data length ({}) does not match stored size ({})",
                    self.data.len(),
                    self.size
                ),
            });
        }
        let actual_crc = apex_tune_format::crc32(&self.data);
        if actual_crc != self.checksum {
            return Err(CanaryError::ChecksumMismatch {
                expected: self.checksum,
                actual: actual_crc,
            });
        }
        Ok(())
    }
}

/// Check whether a valid stock backup exists for the given ECU.
pub fn verify_backup_exists<F>(ecu_id: &EcuId, checker: F) -> bool
where
    F: FnOnce(&EcuId) -> bool,
{
    checker(ecu_id)
}

/// Read the full calibration area from the ECU (create a stock backup).
///
/// Uses UDS RequestUpload (0x35) + TransferData (0x36) in blocks,
/// then RequestTransferExit (0x37).
pub async fn create_backup<T: Transport>(
    uds: &apex_uds::UdsClient<T>,
    ecu_id: &EcuId,
    progress: Option<&dyn ProgressCallback>,
) -> Result<EcuBackup, CanaryError> {
    let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);
    let mut map = ecu_type.memory_map();
    if let Some(rom) = apex_common::rom_lookup(ecu_id) {
        map = rom.memory_map;
    } else if matches!(ecu_type, EcuType::Mg1 | EcuType::Md1) {
        return Err(CanaryError::UnknownRom {
            ecu_type: ecu_type.to_string(),
            hw_part_number: ecu_id.hw_part_number.clone(),
            sw_version: ecu_id.sw_version.clone(),
        });
    }
    let cal = map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector".into()))?;

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Reading,
            current_step: 0,
            total_steps: 0,
            message: Some("Requesting upload...".into()),
        });
    }

    let uds_addr = PFLASH_BASE.checked_add(cal.start).ok_or_else(|| CanaryError::Internal("PFLASH address overflow".into()))?;
    let ecu_max_payload = uds.request_upload(uds_addr, cal.size).await?;

    // Clamp to our map's known-safe transfer size.
    let transfer_size = (map.transfer_size as usize).min(ecu_max_payload);
    if transfer_size == 0 {
        return Err(CanaryError::Internal(
            "negotiated transfer size is 0".into(),
        ));
    }
    let total_blocks = (cal.size as usize).div_ceil(transfer_size);
    let mut data = Vec::with_capacity(cal.size as usize);
    let mut remaining = cal.size as usize;

    for i in 0..total_blocks {
        if let Some(cb) = progress {
            cb.on_progress(ProgressEvent {
                phase: ProgressPhase::Reading,
                current_step: i as u32,
                total_steps: total_blocks as u32,
                message: Some(format!("Reading block {}/{}", i + 1, total_blocks)),
            });
        }
        // ISO 14229: block counter starts at 1, increments, wraps 0xFF → 0x00.
        let block_counter = ((i + 1) % 256) as u8;
        let chunk = uds.transfer_data_read(block_counter).await?;
        let take = remaining.min(chunk.len());
        data.extend_from_slice(&chunk[..take]);
        remaining = remaining.saturating_sub(take);
    }

    uds.request_transfer_exit().await?;

    // Verify that we received the expected amount of data.
    let expected_size = cal.size as usize;
    if data.len() != expected_size {
        return Err(CanaryError::BackupReadFailed {
            address: cal.start,
            reason: format!(
                "backup incomplete: expected {} bytes, received {} bytes",
                expected_size,
                data.len()
            ),
        });
    }

    let checksum = apex_tune_format::crc32(&data);

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Complete,
            current_step: total_blocks as u32,
            total_steps: total_blocks as u32,
            message: Some("Backup complete.".into()),
        });
    }

    Ok(EcuBackup {
        ecu_id: ecu_id.clone(),
        created_at: Utc::now(),
        checksum,
        size: data.len() as u32,
        data,
    })
}

/// Restore a stock backup to the ECU.
///
/// Uses the same flash flow as apex-flash with the backup data.
pub async fn restore_stock<T: Transport>(
    uds: &mut apex_uds::UdsClient<T>,
    backup: &EcuBackup,
    unlock_type: Option<apex_common::UnlockType>,
    progress: Option<&dyn ProgressCallback>,
) -> Result<(), CanaryError> {
    if backup.data.is_empty() {
        return Err(CanaryError::InvalidTuneFile {
            reason: "backup data is empty — cannot restore an empty backup. \
                     The backup file may have been corrupted or improperly deserialized."
                .into(),
        });
    }
    let config = apex_flash::FlashConfig {
        ecu_id: backup.ecu_id.clone(),
        tune_data: backup.data.clone(),
        backup_verified: true,
        options: vec![],
        write_type: apex_tune_format::WriteType::StockMap,
        reset_after_flash: true,
        verify_after_flash: false,
        max_retries: 3,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: None,
        unlock_type,
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: None,
        xdf: None,
    };
    apex_flash::flash_ecu(uds, &config, progress).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use apex_common::EngineFamily;
    use apex_test_utils::{
        script_successful_backup, test_ecu_id, MockTransport, TestProgressCallback,
    };
    use apex_uds::UdsClient;

    #[test]
    fn verify_backup_exists_true() {
        let ecu_id = test_ecu_id(EngineFamily::B58);
        assert!(verify_backup_exists(&ecu_id, |_| true));
    }

    #[test]
    fn verify_backup_exists_false() {
        let ecu_id = test_ecu_id(EngineFamily::B58);
        assert!(!verify_backup_exists(&ecu_id, |_| false));
    }

    #[tokio::test]
    async fn create_backup_happy_path_b58() {
        let mock = MockTransport::new();
        script_successful_backup(&mock, EngineFamily::B58);

        let cb = TestProgressCallback::new();
        let uds = UdsClient::new(mock.clone());
        let ecu_id = test_ecu_id(EngineFamily::B58);

        let backup = create_backup(&uds, &ecu_id, Some(&cb)).await.unwrap();
        assert_eq!(backup.ecu_id, ecu_id);
        assert!(!backup.data.is_empty());
        assert!(backup.size > 0);
        assert_eq!(backup.checksum, apex_tune_format::crc32(&backup.data));
        assert!(cb.event_count() > 0, "should have progress events");
    }

    #[tokio::test]
    async fn create_backup_happy_path_n55() {
        let mock = MockTransport::new();
        script_successful_backup(&mock, EngineFamily::N55);

        let uds = UdsClient::new(mock);
        let ecu_id = test_ecu_id(EngineFamily::N55);

        let backup = create_backup(&uds, &ecu_id, None).await.unwrap();
        assert_eq!(backup.ecu_id.engine_family, EngineFamily::N55);
        assert!(!backup.data.is_empty());
    }

    #[test]
    fn ecu_backup_metadata_serde() {
        let backup = EcuBackup {
            ecu_id: test_ecu_id(EngineFamily::B58),
            created_at: Utc::now(),
            checksum: 0xDEADBEEF,
            size: 196608,
            data: vec![0xAB; 100], // skipped by serde
        };
        let json = serde_json::to_string(&backup).expect("serialize");
        let decoded: EcuBackup = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.checksum, 0xDEADBEEF);
        assert_eq!(decoded.size, 196608);
        assert!(decoded.data.is_empty(), "data should be skipped by serde");
    }

    #[tokio::test]
    async fn create_backup_nrc_error_propagates() {
        let mock = MockTransport::new();
        // Script NRC for request_upload
        mock.push_nrc(0x35, 0x22); // conditionsNotCorrect

        let uds = UdsClient::new(mock);
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let err = create_backup(&uds, &ecu_id, None).await.unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("negative response"), "got: {msg}");
    }
}
