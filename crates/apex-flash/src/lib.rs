//! # apex-flash
//!
//! ECU flash protocol: security access, erase, write, verify, and option patching.
//!
//! This crate orchestrates the full flash cycle:
//!
//! 1. **Pre-flight checks** — verify backup exists, validate tune, check battery (via app).
//! 2. **Session setup** — enter programming session, perform security access.
//! 3. **Write** — transfer tune data block-by-block via UDS TransferData.
//! 4. **Request transfer exit** — finalize the download.
//! 5. **Reset** (optional) — reset the ECU to apply the new calibration.
//!
//! Progress is reported via [`ProgressCallback`].
//!
//! # Safety
//!
//! **Flashing carries inherent risk.** This crate enforces mandatory stock
//! backup before first flash. The app must enforce wake lock, battery check,
//! and connection monitoring during the flash operation.

pub mod bootloader;
pub mod options;
pub mod patch;
pub mod recovery;
pub mod session;
pub mod stock;

use apex_common::{CanaryError, EcuId, EcuType, ProgressCallback, ProgressEvent, ProgressPhase};
use apex_transport::Transport;
use apex_uds::security_access::SecurityLevel;
use apex_uds::{keys, session::DiagnosticSession};
use std::time::Instant;

/// Configuration for a flash operation.
#[derive(Debug, Clone)]
pub struct FlashConfig {
    /// The ECU being flashed.
    pub ecu_id: EcuId,
    /// Raw tune/calibration data to write.
    pub tune_data: Vec<u8>,
    /// Whether a stock backup has been verified to exist.
    pub backup_verified: bool,
    /// Flash options to apply (burble, vmax removal, etc.).
    pub options: Vec<options::FlashOption>,
    /// Write mode — determines which ECU regions are written.
    /// Defaults to `WriteType::Map` (calibration only).
    pub write_type: apex_tune_format::WriteType,
    /// Whether to reset the ECU after a successful flash.
    pub reset_after_flash: bool,
    /// Maximum number of retry attempts on transfer errors.
    pub max_retries: u8,
    /// Force a specific DME software version (use only if instructed).
    /// When `Some`, the flash process will skip SW version validation.
    pub force_sw_version: Option<String>,
}

/// Result of a completed flash operation.
#[derive(Debug)]
pub struct FlashResult {
    /// Whether the flash completed successfully.
    pub success: bool,
    /// Checksum of the data written to the ECU.
    pub checksum: u32,
    /// Total time taken in milliseconds.
    pub elapsed_ms: u64,
    /// Any warnings (non-fatal issues detected during flash).
    pub warnings: Vec<String>,
}

/// Select key derivation for the given engine family.
fn key_derivation_for(
    engine_family: apex_common::EngineFamily,
) -> Box<dyn apex_uds::security_access::KeyDerivation> {
    match engine_family {
        apex_common::EngineFamily::N54 => Box::new(keys::Msd80KeyDerivation),
        apex_common::EngineFamily::N55 | apex_common::EngineFamily::S55 => {
            Box::new(keys::Mevd172KeyDerivation)
        }
        apex_common::EngineFamily::B58
        | apex_common::EngineFamily::B48Gen2
        | apex_common::EngineFamily::S63 => Box::new(keys::Mg1KeyDerivation),
        apex_common::EngineFamily::S58 => Box::new(keys::Md1KeyDerivation),
        apex_common::EngineFamily::N13 => Box::new(keys::Mevd172KeyDerivation),
    }
}

/// Orchestrate a full flash operation.
///
/// # Pre-conditions
///
/// - Transport must be connected.
/// - `config.backup_verified` must be `true`.
/// - Tune data length must match the ECU's calibration sector size.
///
/// # Progress
///
/// If `progress` is provided, progress events are emitted for each phase.
///
/// # Flash Flow (from RE)
///
/// 1. Verify backup exists
/// 2. Validate tune size
/// 3. Enter programming session
/// 4. Security access
/// 5. Erase calibration sector (if required)
/// 6. Request download + transfer data blocks
/// 7. Request transfer exit
/// 8. ECU reset (optional)
pub async fn flash_ecu<T: Transport>(
    uds: &mut apex_uds::UdsClient<T>,
    config: &FlashConfig,
    progress: Option<&dyn ProgressCallback>,
) -> Result<FlashResult, CanaryError> {
    if !config.backup_verified {
        return Err(CanaryError::NoBackupExists {
            ecu_id: format!("{}", config.ecu_id.engine_family),
        });
    }

    let start = Instant::now();
    let mut warnings = Vec::new();

    let ecu_type = EcuType::from_engine_family(config.ecu_id.engine_family);
    let map = ecu_type.memory_map();
    let cal = map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector".into()))?;

    if config.tune_data.len() as u32 != cal.size {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "tune size {} does not match calibration size {}",
                config.tune_data.len(),
                cal.size
            ),
        });
    }

    // -- Phase 1: Enter programming session --
    emit_progress(
        progress,
        ProgressPhase::Connecting,
        0,
        0,
        "Entering programming session...",
    );
    uds.enter_session(DiagnosticSession::Programming).await?;

    // -- Phase 2: Security access --
    emit_progress(
        progress,
        ProgressPhase::Connecting,
        0,
        0,
        "Security access...",
    );
    let key_derivation = key_derivation_for(config.ecu_id.engine_family);
    uds.security_access(SecurityLevel::Programming, key_derivation.as_ref())
        .await?;

    // -- Phase 3: Apply options to calibration data --
    let mut tune_data = config.tune_data.clone();
    if !config.options.is_empty() {
        patch::apply_options(&mut tune_data, &config.options, &config.ecu_id)?;
    }

    // -- Phase 4: Erase calibration sector (if ECU requires it) --
    if map.erase_required {
        emit_progress(
            progress,
            ProgressPhase::Erasing,
            0,
            0,
            "Erasing calibration sector...",
        );
        let erase_params = vec![
            (cal.start >> 24) as u8,
            (cal.start >> 16) as u8,
            (cal.start >> 8) as u8,
            cal.start as u8,
            (cal.size >> 24) as u8,
            (cal.size >> 16) as u8,
            (cal.size >> 8) as u8,
            cal.size as u8,
        ];
        uds.start_routine(apex_common::ecu_type::routines::ERASE_MEMORY, &erase_params)
            .await?;
    }

    // -- Phase 5: Request download --
    emit_progress(
        progress,
        ProgressPhase::Writing,
        0,
        0,
        "Requesting download...",
    );
    uds.request_download(cal.start, cal.size, 0x00).await?;

    // -- Phase 6: Transfer data blocks (with retry) --
    let transfer_size = map.transfer_size as usize;
    let data = &tune_data[..];
    let total_blocks = data.len().div_ceil(transfer_size);

    for (i, chunk) in data.chunks(transfer_size).enumerate() {
        emit_progress(
            progress,
            ProgressPhase::Writing,
            i as u32,
            total_blocks as u32,
            &format!("Writing block {}/{}", i + 1, total_blocks),
        );

        let block_counter = ((i % 255) + 1) as u8;
        let mut block = chunk.to_vec();
        while block.len() < transfer_size {
            block.push(0xFF);
        }

        let mut attempts = 0u8;
        let max = config.max_retries.max(1);
        loop {
            match uds.transfer_data_write(block_counter, &block).await {
                Ok(()) => break,
                Err(e) if attempts + 1 < max => {
                    attempts += 1;
                    warnings.push(format!(
                        "Block {}/{} failed (attempt {}): {e}. Retrying...",
                        i + 1,
                        total_blocks,
                        attempts
                    ));
                }
                Err(e) => {
                    return Err(CanaryError::FlashInterrupted {
                        reason: format!(
                            "Failed to write block {}/{} after {} attempts: {e}",
                            i + 1,
                            total_blocks,
                            attempts + 1
                        ),
                    });
                }
            }
        }
    }

    // -- Phase 7: Request transfer exit --
    uds.request_transfer_exit().await?;

    // -- Phase 8: ECU reset (optional) --
    if config.reset_after_flash {
        emit_progress(progress, ProgressPhase::Resetting, 0, 0, "Resetting ECU...");
        uds.ecu_reset(apex_uds::session::ResetType::HardReset)
            .await?;
    }

    let checksum = apex_tune_format::crc32(&tune_data);
    let elapsed_ms = start.elapsed().as_millis() as u64;

    emit_progress(
        progress,
        ProgressPhase::Complete,
        total_blocks as u32,
        total_blocks as u32,
        "Flash complete.",
    );

    Ok(FlashResult {
        success: true,
        checksum,
        elapsed_ms,
        warnings,
    })
}

/// Helper to emit a progress event if a callback is provided.
fn emit_progress(
    progress: Option<&dyn ProgressCallback>,
    phase: ProgressPhase,
    current: u32,
    total: u32,
    message: &str,
) {
    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase,
            current_step: current,
            total_steps: total,
            message: Some(message.into()),
        });
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use apex_common::EngineFamily;
    use apex_test_utils::{
        script_successful_flash, test_calibration_data, test_ecu_id, MockTransport,
        TestProgressCallback,
    };
    use apex_uds::UdsClient;

    // -- FlashConfig validation -------------------------------------------------

    #[tokio::test]
    async fn flash_rejects_without_backup() {
        let mock = MockTransport::new();
        let mut uds = UdsClient::new(mock);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::B58),
            tune_data: test_calibration_data(EngineFamily::B58, 0x00),
            backup_verified: false,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
        };
        let err = flash_ecu(&mut uds, &config, None).await.unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("no stock backup"), "got: {msg}");
    }

    #[tokio::test]
    async fn flash_rejects_wrong_tune_size() {
        let mock = MockTransport::new();
        let mut uds = UdsClient::new(mock);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::B58),
            tune_data: vec![0u8; 100], // wrong size
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
        };
        let err = flash_ecu(&mut uds, &config, None).await.unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("does not match"),
            "expected size mismatch error, got: {msg}"
        );
    }

    #[tokio::test]
    async fn flash_happy_path_b58() {
        let mock = MockTransport::new();
        script_successful_flash(&mock, EngineFamily::B58);

        let cb = TestProgressCallback::new();
        let mut uds = UdsClient::new(mock.clone());
        let cal = test_calibration_data(EngineFamily::B58, 0xAA);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::B58),
            tune_data: cal.clone(),
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
        };
        let result = flash_ecu(&mut uds, &config, Some(&cb)).await.unwrap();
        assert!(result.success);
        assert_eq!(result.checksum, apex_tune_format::crc32(&cal));
        assert!(result.elapsed_ms < 5000, "flash should be fast in mock");
        assert!(cb.event_count() > 0, "should have progress events");
        assert!(mock.remaining_responses() == 0, "all responses consumed");
    }

    #[tokio::test]
    async fn flash_happy_path_n54() {
        let mock = MockTransport::new();
        script_successful_flash(&mock, EngineFamily::N54);

        let mut uds = UdsClient::new(mock.clone());
        let cal = test_calibration_data(EngineFamily::N54, 0xBB);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::N54),
            tune_data: cal,
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
        };
        let result = flash_ecu(&mut uds, &config, None).await.unwrap();
        assert!(result.success);
    }

    #[tokio::test]
    async fn flash_happy_path_n55() {
        let mock = MockTransport::new();
        script_successful_flash(&mock, EngineFamily::N55);

        let mut uds = UdsClient::new(mock.clone());
        let cal = test_calibration_data(EngineFamily::N55, 0xCC);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::N55),
            tune_data: cal,
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
        };
        let result = flash_ecu(&mut uds, &config, None).await.unwrap();
        assert!(result.success);
    }

    #[tokio::test]
    async fn flash_happy_path_s58() {
        let mock = MockTransport::new();
        script_successful_flash(&mock, EngineFamily::S58);

        let mut uds = UdsClient::new(mock.clone());
        let cal = test_calibration_data(EngineFamily::S58, 0xDD);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::S58),
            tune_data: cal,
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
        };
        let result = flash_ecu(&mut uds, &config, None).await.unwrap();
        assert!(result.success);
    }

    #[tokio::test]
    async fn flash_with_option_returns_stub_error() {
        let mock = MockTransport::new();
        script_successful_flash(&mock, EngineFamily::B58);

        let mut uds = UdsClient::new(mock);
        let cal = test_calibration_data(EngineFamily::B58, 0x00);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::B58),
            tune_data: cal,
            backup_verified: true,
            options: vec![options::FlashOption::VmaxRemoval { enabled: true }],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
        };
        // Options are applied AFTER session+security, so we need to get past those
        let err = flash_ecu(&mut uds, &config, None).await.unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("not implemented") || msg.contains("VmaxRemoval"),
            "expected stub error, got: {msg}"
        );
    }

    #[tokio::test]
    async fn flash_nrc_during_session_enter() {
        let mock = MockTransport::new();
        // Script a NRC (conditions not correct) for DiagnosticSessionControl
        mock.push_nrc(0x10, 0x22);

        let mut uds = UdsClient::new(mock);
        let cal = test_calibration_data(EngineFamily::B58, 0x00);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::B58),
            tune_data: cal,
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
        };
        let err = flash_ecu(&mut uds, &config, None).await.unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("negative response"), "got: {msg}");
    }

    // -- key_derivation_for coverage -------------------------------------------

    #[test]
    fn key_derivation_covers_all_families() {
        // Verify that key_derivation_for returns the correct algorithm
        // for every engine family (no panic, correct type).
        let families = [
            (EngineFamily::N54, "Xor"),
            (EngineFamily::N55, "Crc"),
            (EngineFamily::S55, "Crc"),
            (EngineFamily::B58, "Crc"),
            (EngineFamily::B48Gen2, "Crc"),
            (EngineFamily::S58, "Crc"),
            (EngineFamily::S63, "Crc"),
            (EngineFamily::N13, "Crc"),
        ];
        for (family, expected_algo) in families {
            let kd = key_derivation_for(family);
            let algo = format!("{:?}", kd.algorithm());
            assert_eq!(algo, expected_algo, "wrong algo for {family}");
        }
    }

    // -- FlashOption serialization roundtrip ------------------------------------

    #[test]
    fn flash_option_serde_roundtrip() {
        let opts = vec![
            options::FlashOption::VmaxRemoval { enabled: true },
            options::FlashOption::Burble(options::BurbleConfig {
                enabled: true,
                level: options::BurbleLevel::Medium,
                duration: 5,
                duration_sport: 8,
                min_rpm: 2000,
                max_rpm: 6000,
                min_speed: 20,
                max_speed: 200,
            }),
            options::FlashOption::FlexFuel(options::FlexFuelConfig {
                enabled: true,
                eca_type: options::FlexFuelEcaType::CanBus,
                max_ethanol_percent: 85,
                use_blend_maps: true,
            }),
            options::FlashOption::ActiveMapSlot { slot: 2 },
        ];
        for opt in &opts {
            let json = serde_json::to_string(opt).expect("serialize");
            let decoded: options::FlashOption = serde_json::from_str(&json).expect("deserialize");
            let json2 = serde_json::to_string(&decoded).expect("re-serialize");
            assert_eq!(json, json2, "roundtrip mismatch for {opt:?}");
        }
    }
}
