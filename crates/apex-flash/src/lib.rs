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

pub mod options;
pub mod patch;
pub mod session;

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
    let warnings = Vec::new();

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

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Connecting,
            current_step: 0,
            total_steps: 0,
            message: Some("Entering programming session...".into()),
        });
    }

    uds.enter_session(DiagnosticSession::Programming).await?;

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Connecting,
            current_step: 0,
            total_steps: 0,
            message: Some("Security access...".into()),
        });
    }

    let key_derivation = key_derivation_for(config.ecu_id.engine_family);
    uds.security_access(SecurityLevel::Programming, key_derivation.as_ref())
        .await?;

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Writing,
            current_step: 0,
            total_steps: 0,
            message: Some("Requesting download...".into()),
        });
    }

    uds.request_download(cal.start, cal.size, 0x00).await?;

    let transfer_size = map.transfer_size as usize;
    let mut tune_data = config.tune_data.clone();
    if !config.options.is_empty() {
        patch::apply_options(&mut tune_data, &config.options, &config.ecu_id)?;
    }
    let data = &tune_data[..];
    let total_blocks = data.len().div_ceil(transfer_size);

    for (i, chunk) in data.chunks(transfer_size).enumerate() {
        if let Some(cb) = progress {
            cb.on_progress(ProgressEvent {
                phase: ProgressPhase::Writing,
                current_step: i as u32,
                total_steps: total_blocks as u32,
                message: Some(format!("Writing block {}/{}", i + 1, total_blocks)),
            });
        }
        let block_counter = ((i % 255) + 1) as u8;
        let mut block = chunk.to_vec();
        while block.len() < transfer_size {
            block.push(0xFF);
        }
        uds.transfer_data_write(block_counter, &block).await?;
    }

    uds.request_transfer_exit().await?;

    let checksum = apex_tune_format::crc32(&tune_data);
    let elapsed_ms = start.elapsed().as_millis() as u64;

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Complete,
            current_step: total_blocks as u32,
            total_steps: total_blocks as u32,
            message: Some("Flash complete.".into()),
        });
    }

    Ok(FlashResult {
        success: true,
        checksum,
        elapsed_ms,
        warnings,
    })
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
