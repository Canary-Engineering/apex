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
pub use bootloader::{full_unlock_assessment, FullUnlockAssessment};
pub mod checksum_fix;
#[cfg(feature = "dangerous-unlock-ops")]
#[path = "restricted.rs"]
pub mod dangerous;
pub mod mapswitch_base;
pub mod mapswitch_gen;
pub mod multimap_compose;
pub mod option_meta;
pub mod options;
pub mod patch;
pub mod post_flash;
pub mod recovery;
pub mod session;
pub mod stock;

use apex_common::{
    ecu_type::PFLASH_BASE, unlock_requirement, validate_preflash, CanaryError, EcuId, EcuMemoryMap,
    EcuType, PreFlashCondition, ProgressCallback, ProgressEvent, ProgressPhase, UnlockMethod,
    UnlockType,
};
use apex_transport::Transport;
use apex_tune_format::WriteType;
use apex_uds::security_access::SecurityLevel;
use apex_uds::{keys, session::DiagnosticSession};
use std::path::PathBuf;
use std::time::Instant;
use std::time::{SystemTime, UNIX_EPOCH};

/// Configuration for a flash operation.
#[derive(Debug, Clone)]
pub struct FlashConfig {
    /// The ECU being flashed.
    pub ecu_id: EcuId,
    /// Raw tune/calibration data to write.
    ///
    /// Note: `flash_ecu` clones this data internally because it needs to
    /// mutate it (apply option patches, fix checksums). On memory-constrained
    /// targets (mobile), callers should construct `FlashConfig` with the
    /// data moved in (not cloned beforehand) to minimize peak memory.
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
    /// If true, read back the written region and verify CRC-32 matches.
    ///
    /// This adds significant time to the operation but reduces the chance of
    /// silent corruption due to transport/ECU issues.
    ///
    /// Currently supported only for calibration-only write types.
    pub verify_after_flash: bool,
    /// Maximum number of retry attempts on transfer errors.
    pub max_retries: u8,
    /// Force a specific DME software version (use only if instructed).
    /// When `Some`, the flash process will skip SW version validation.
    pub force_sw_version: Option<String>,
    /// Allow flashing even when the ECU HW/SW combination is not present in the ROM DB.
    ///
    /// If `false` (recommended), MG1/MD1 flashes will be refused unless the caller has
    /// added a whitelist entry to `apex-common` ROM DB for the exact ECU identifiers.
    ///
    /// If `true`, the flasher will fall back to engine-family defaults (higher risk).
    pub allow_unknown_rom: bool,
    /// Optional pre-flash condition list (PPC_01..PPC_0C equivalent).
    /// If provided, all must pass before flashing.
    pub preflash_conditions: Option<Vec<PreFlashCondition>>,
    /// Optional detected unlock state from app-side checks.
    /// If provided, flash flow validates it against ECU requirements.
    pub unlock_type: Option<UnlockType>,
    /// Optional recovery directory for recovery checkpoint behavior.
    pub recovery_base_dir: Option<PathBuf>,
    /// Optional stable ECU instance id for recovery file naming.
    pub recovery_ecu_id: Option<String>,
    /// Optional stock backup firmware data for SGBM sub-variant detection.
    ///
    /// If provided, the flash pipeline will analyze SGBM headers to verify
    /// the ECU sub-variant matches the expected ECU type before flashing.
    /// This is a critical safety check for MG1/MD1 ECUs where multiple
    /// processor variants exist (MG1CS003 vs MG1CS024 vs MG1CS201).
    pub stock_backup_firmware: Option<Vec<u8>>,
    /// Optional XDF ROM for table-based option patching.
    /// Required when `options` is non-empty.
    pub xdf: Option<std::sync::Arc<apex_xdf::XdfRom>>,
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

#[derive(Debug, Clone, Copy)]
struct WritePlan {
    start: u32,
    size: u32,
    expected_len: usize,
}

fn ranges_overlap(a_start: u32, a_size: u32, b_start: u32, b_size: u32) -> bool {
    let a0 = a_start as u64;
    let a1 = a0.saturating_add(a_size as u64);
    let b0 = b_start as u64;
    let b1 = b0.saturating_add(b_size as u64);
    a0 < b1 && b0 < a1
}

fn validate_write_plan_safety(map: &EcuMemoryMap, plan: &WritePlan) -> Result<(), CanaryError> {
    if plan.size == 0 {
        return Err(CanaryError::FlashWriteRejected {
            reason: "invalid write plan: size is 0".into(),
        });
    }

    // Never allow writes outside the ECU flash region.
    let flash_start = map.flash_start as u64;
    let flash_end = flash_start.saturating_add(map.flash_size as u64);
    let plan_start = plan.start as u64;
    let plan_end = plan_start.saturating_add(plan.size as u64);
    if plan_start < flash_start || plan_end > flash_end {
        return Err(CanaryError::FlashWriteRejected {
            reason: format!(
                "write plan out of flash bounds: plan=0x{plan_start:08X}..0x{plan_end:08X}, flash=0x{flash_start:08X}..0x{flash_end:08X}"
            ),
        });
    }

    // Never allow any flow to overlap the bootloader sector.
    if let Some(bl) = map.bootloader_sector() {
        if ranges_overlap(plan.start, plan.size, bl.start, bl.size) {
            return Err(CanaryError::FlashWriteRejected {
                reason: format!(
                    "write plan overlaps bootloader sector (forbidden): plan=0x{:08X}..0x{:08X}, bootloader=0x{:08X}..0x{:08X}",
                    plan.start,
                    plan.start.saturating_add(plan.size),
                    bl.start,
                    bl.start.saturating_add(bl.size)
                ),
            });
        }
    }

    Ok(())
}

fn make_recovery_ecu_id(config: &FlashConfig) -> String {
    if let Some(id) = &config.recovery_ecu_id {
        return id.clone();
    }
    format!(
        "{}-{}-{}",
        config.ecu_id.engine_family, config.ecu_id.hw_part_number, config.ecu_id.sw_version
    )
}

fn update_recovery_point(
    config: &FlashConfig,
    session_id: &str,
    phase: session::FlashPhase,
    last_written_block: u32,
    total_blocks: u32,
    checksum: u32,
) -> Result<(), CanaryError> {
    let Some(base_dir) = config.recovery_base_dir.as_deref() else {
        return Ok(());
    };
    let ecu_id = make_recovery_ecu_id(config);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| CanaryError::Internal(format!("system clock error: {e}")))?;
    let now = format!("{}", ts.as_secs());
    let state = session::FlashSessionState {
        session_id: session_id.to_owned(),
        ecu_id,
        phase,
        last_written_block,
        total_blocks,
        tune_checksum: checksum,
        started_at: now.clone(),
        updated_at: now,
    };
    recovery::save_recovery_point(base_dir, &state)?;
    Ok(())
}

/// Detect the appropriate write type based on the tune data size
/// and ECU memory map.
///
/// - **Map Write**: tune data matches calibration sector size only.
/// - **Long Write**: tune data matches calibration + program sector.
/// - **Full Write**: tune data matches full flash extent.
///
/// Returns `None` if the tune data size doesn't match any known layout.
pub fn detect_write_type(tune_data_len: usize, memory_map: &EcuMemoryMap) -> Option<WriteType> {
    let cal = memory_map.calibration_sector()?;

    if tune_data_len == cal.size as usize {
        return Some(WriteType::Map);
    }

    if let Some(program) = memory_map.program_sector() {
        let long_size = cal.size.checked_add(program.size)? as usize;
        if tune_data_len == long_size {
            return Some(WriteType::Long);
        }
    }

    // Full write covers everything from calibration start to end of flash,
    // excluding the protected bootloader sector.
    let flash_end = memory_map.flash_start.checked_add(memory_map.flash_size)?;
    let full_writable = flash_end.checked_sub(cal.start)? as usize;
    if tune_data_len == full_writable {
        return Some(WriteType::Full);
    }
    // Also accept data sized to the entire flash (legacy format) —
    // the bootloader portion will be stripped during write.
    if tune_data_len == memory_map.flash_size as usize && tune_data_len != full_writable {
        return Some(WriteType::Full);
    }

    None
}

/// Check if a battery charger is recommended for the given write type.
///
/// Full and Long writes take significantly longer and risk voltage drop.
/// Map writes are short enough to be safe without a charger.
pub fn battery_charger_recommended(write_type: WriteType) -> bool {
    matches!(
        write_type,
        WriteType::Full | WriteType::Long | WriteType::StockEraseUnlock | WriteType::StockKeepUnlock
    )
}

/// Generate pre-flash warnings for the user based on write type.
///
/// Returns estimated duration, user instructions, and whether a battery
/// charger is recommended. The app should display these before flashing.
pub fn pre_flash_warnings(write_type: WriteType) -> apex_common::PreFlashWarnings {
    let charger = battery_charger_recommended(write_type);
    let duration = match write_type {
        WriteType::Map | WriteType::StockMap => "1-3 minutes",
        WriteType::Long => "5-10 minutes",
        WriteType::Full => "10-20 minutes",
        WriteType::StockEraseUnlock | WriteType::StockKeepUnlock => "5-15 minutes",
    };

    let mut instructions = vec![
        "Ignition ON, Engine OFF".to_string(),
        "All cabin accessories and climate OFF".to_string(),
        "Headlights OFF".to_string(),
    ];

    if charger {
        instructions.push("Battery charger connected (recommended for this write type)".to_string());
    }

    instructions.push("Device in Airplane Mode + WiFi enabled (if using WiFi adapter)".to_string());

    apex_common::PreFlashWarnings {
        charger_recommended: charger,
        estimated_duration: duration.to_string(),
        user_instructions: instructions,
    }
}

fn write_plan_for(map: &EcuMemoryMap, write_type: WriteType) -> Result<WritePlan, CanaryError> {
    let cal = map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector".into()))?;

    match write_type {
        WriteType::Map
        | WriteType::StockMap
        | WriteType::StockEraseUnlock
        | WriteType::StockKeepUnlock => Ok(WritePlan {
            start: cal.start,
            size: cal.size,
            expected_len: cal.size as usize,
        }),
        WriteType::Full | WriteType::Long => {
            if let Some(program) = map.program_sector() {
                let expected_program_start = cal.start.checked_add(cal.size)
                    .ok_or_else(|| CanaryError::Internal("calibration extent overflow in write plan".into()))?;
                if program.start != expected_program_start {
                    return Err(CanaryError::Internal(
                        "calibration/program sectors are not contiguous for full write"
                            .into(),
                    ));
                }
                let combined_size = cal.size.checked_add(program.size)
                    .ok_or_else(|| CanaryError::Internal("write plan size overflow".into()))?;
                Ok(WritePlan {
                    start: cal.start,
                    size: combined_size,
                    expected_len: combined_size as usize,
                })
            } else {
                let flash_end = map.flash_start.checked_add(map.flash_size)
                    .ok_or_else(|| CanaryError::Internal("flash extent overflow".into()))?;
                let full_size = flash_end.checked_sub(cal.start)
                    .ok_or_else(|| CanaryError::Internal("cal_start exceeds flash extent".into()))?;
                Ok(WritePlan {
                    start: cal.start,
                    size: full_size,
                    expected_len: full_size as usize,
                })
            }
        }
    }
}

/// Select key derivation for the given engine family.
fn key_derivation_for(
    engine_family: apex_common::EngineFamily,
) -> Box<dyn apex_uds::security_access::KeyDerivation> {
    match engine_family {
        apex_common::EngineFamily::N54 => Box::new(keys::Msd80KeyDerivation),
        apex_common::EngineFamily::N55 | apex_common::EngineFamily::S55 => {
            Box::new(keys::mevd172_key_derivation())
        }
        apex_common::EngineFamily::B58
        | apex_common::EngineFamily::B48Gen2
        | apex_common::EngineFamily::S63 => Box::new(keys::mg1_key_derivation()),
        apex_common::EngineFamily::S58 => Box::new(keys::md1_key_derivation()),
        apex_common::EngineFamily::N13 => Box::new(keys::mevd172_key_derivation()),
    }
}

/// Environment variable pointing at a user-supplied MG1/MD1 supplier L3 key
/// table CSV. apex does not ship this BMW-recovered material; see `keys.rs`.
const MG1_L3_KEY_TABLE_ENV: &str = "APEX_MG1_L3_KEY_TABLE_PATH";

/// Perform UDS SecurityAccess (0x27) for a flash, routed by ECU type.
///
/// MG1/MD1 use **supplier-level** (0x11/0x12) access, unlike the other BMW
/// families which use programming-level (0x01/0x02). The MG1/MD1 unlock story
/// has two legitimate shapes, and apex implements both:
///
/// - **Already-unlocked ECU** (early non-RSA bootloader, FEMTO/bench unlock, or
///   MHD-unlocked): the ECU grants access without the secret key, answering
///   `RequestSeed` with a zero seed. This is the common case and needs no key
///   material. Handled by [`UdsClient::security_access_assume_unlocked`].
/// - **Supplier key held by the operator**: if `APEX_MG1_L3_KEY_TABLE_PATH` is
///   set, apex derives the real supplier key and completes the full seed/key
///   exchange. apex does not ship the table and cannot extract it.
///
/// apex deliberately does **not** implement bootloader unlock bypasses, so a
/// still-locked ECU (which returns a non-zero seed and for which no key table
/// is configured) fails with a clear, honest error.
async fn perform_security_access<T: Transport>(
    uds: &apex_uds::UdsClient<T>,
    ecu_type: EcuType,
    engine_family: apex_common::EngineFamily,
    warnings: &mut Vec<String>,
) -> Result<(), CanaryError> {
    if matches!(ecu_type, EcuType::Mg1 | EcuType::Md1) {
        let level = SecurityLevel::Supplier;
        // Supplier RequestSeed carries the tester ID as payload (FF FF FF FF).
        let tester_id = [0xFFu8, 0xFF, 0xFF, 0xFF];

        if std::env::var_os(MG1_L3_KEY_TABLE_ENV).is_some() {
            // Operator supplied a supplier key table: do the full seed/key
            // exchange. `Mg1SupplierRsaKeyDerivation` needs the bootloader
            // SGBM id; sourcing it over UDS is a separate, ECU-specific step
            // not yet wired, so this path is gated on that id being available.
            return Err(CanaryError::Internal(format!(
                "{MG1_L3_KEY_TABLE_ENV} is set, but supplier-key flashing needs the \
                 bootloader SGBM id, whose UDS sourcing is not yet implemented. \
                 Unlock the ECU externally (FEMTO/bench or MHD) and retry without \
                 the key table to use the already-unlocked path."
            )));
        }

        uds.security_access_assume_unlocked(level, Some(&tester_id))
            .await
            .map_err(|e| {
                CanaryError::Internal(format!(
                    "MG1/MD1 security access failed on the already-unlocked path: {e}"
                ))
            })?;
        warnings
            .push("MG1/MD1 security access: ECU already unlocked; no key sent.".to_string());
        return Ok(());
    }

    // All other BMW families: programming-level key derivation.
    let key_derivation = key_derivation_for(engine_family);
    uds.security_access(SecurityLevel::Programming, key_derivation.as_ref())
        .await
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
    let session_id = format!(
        "flash-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    );
    let mut warnings = Vec::new();

    let mut ecu_type = EcuType::from_engine_family(config.ecu_id.engine_family);
    let mut map = ecu_type.memory_map();
    if let Some(rom) = apex_common::rom_lookup(&config.ecu_id) {
        ecu_type = rom.ecu_type;
        map = rom.memory_map;
    } else if matches!(ecu_type, EcuType::Mg1 | EcuType::Md1) && !config.allow_unknown_rom {
        return Err(CanaryError::UnknownRom {
            ecu_type: ecu_type.to_string(),
            hw_part_number: config.ecu_id.hw_part_number.clone(),
            sw_version: config.ecu_id.sw_version.clone(),
        });
    }
    // SGBM sub-variant safety check: if stock backup firmware is available,
    // verify that the detected ECU sub-variant is compatible with the ECU type
    // we resolved above. This catches cases where an MG1CS003 (MPC5777M) ECU
    // is being flashed with data intended for MG1CS024 (TC298), which have
    // different flash architectures.
    // Also used below for checksum endianness detection.
    let detected_subvariant = config
        .stock_backup_firmware
        .as_ref()
        .and_then(|fw| apex_common::EcuSubVariant::from_firmware(fw));

    if config.stock_backup_firmware.is_some() {
        if let Some(subvariant) = detected_subvariant {
            let expected_ecu_type = subvariant.ecu_type();
            if expected_ecu_type != ecu_type {
                return Err(CanaryError::FlashWriteRejected {
                    reason: format!(
                        "SGBM sub-variant mismatch: firmware identifies as {} (ECU type {}), \
                         but flash target resolved to {}. This likely means the wrong memory map \
                         would be used. Aborting for safety.",
                        subvariant, expected_ecu_type, ecu_type
                    ),
                });
            }
            warnings.push(format!(
                "SGBM verified: ECU sub-variant {} (processor: {})",
                subvariant,
                subvariant.processor()
            ));
        } else {
            warnings.push(
                "SGBM: no recognized headers found in backup firmware; \
                 sub-variant verification skipped"
                    .to_string(),
            );
        }
    }

    let plan = write_plan_for(&map, config.write_type)?;
    validate_write_plan_safety(&map, &plan)?;

    if config.verify_after_flash && matches!(config.write_type, WriteType::Full | WriteType::Long) {
        return Err(CanaryError::FlashWriteRejected {
            reason: "verify_after_flash is not supported for Full/Long writes (readback is ROM/ECU dependent)".into(),
        });
    }

    if config.tune_data.len() != plan.expected_len {
        // For Full writes where the data includes the bootloader region (legacy
        // format sized to flash_size), strip the leading bootloader portion so
        // the data aligns with the writable region starting at cal.start.
        if config.write_type == WriteType::Full
            && config.tune_data.len() == map.flash_size as usize
            && config.tune_data.len() > plan.expected_len
        {
            let offset = (plan.start - map.flash_start) as usize;
            if offset <= config.tune_data.len()
                && config.tune_data.len() - offset >= plan.expected_len
            {
                tracing::info!(
                    "Legacy full-flash file detected: trimming bootloader region \
                     (offset 0x{offset:X}, keeping {} bytes)",
                    plan.expected_len
                );
                // tune_data is cloned later; we modify config interpretation
                // by adjusting the plan expectation check — actual trimming
                // happens below when we clone tune_data.
            } else {
                return Err(CanaryError::InvalidTuneFile {
                    reason: format!(
                        "tune size {} does not match expected size {} for {:?}",
                        config.tune_data.len(),
                        plan.expected_len,
                        config.write_type
                    ),
                });
            }
        } else {
            return Err(CanaryError::InvalidTuneFile {
                reason: format!(
                    "tune size {} does not match expected size {} for {:?}",
                    config.tune_data.len(),
                    plan.expected_len,
                    config.write_type
                ),
            });
        }
    }

    if let Some(conditions) = &config.preflash_conditions {
        let pre = validate_preflash(conditions);
        if !pre.all_met {
            return Err(CanaryError::FlashWriteRejected {
                reason: pre
                    .failure_summary()
                    .unwrap_or_else(|| "pre-flash conditions not met".into()),
            });
        }
    }

    let unlock_req = unlock_requirement(ecu_type);
    if unlock_req.required {
        if let Some(state) = config.unlock_type.clone() {
            if state.needs_recovery() {
                return Err(CanaryError::FlashInterrupted {
                    reason: format!("ECU unlock state requires recovery: {state}"),
                });
            }
            if !state.can_flash() {
                return Err(CanaryError::FlashWriteRejected {
                    reason: format!("ECU unlock state does not allow flash: {state}"),
                });
            }
        } else {
            // Bench-unlock-required ECUs should not proceed without an explicit unlock-state
            // decision from the caller.
            if matches!(
                unlock_req.method,
                UnlockMethod::Bench | UnlockMethod::BenchFull
            ) {
                return Err(CanaryError::FlashWriteRejected {
                    reason: format!(
                        "unlock state not provided; required for {ecu_type}: {}",
                        unlock_req.description
                    ),
                });
            }
            warnings.push(
                "Unlock state not provided; proceeding without unlock-state parity checks.".into(),
            );
        }
    }

    // -- Early: Apply options and compute checksum before recovery check --
    // Options patch the calibration buffer in memory and don't need an ECU
    // session, so we can compute the checksum early to compare with any
    // existing recovery point.
    let cal_start = map.calibration_sector().map(|s| s.start).unwrap_or(0);
    // For Full writes where the file includes the bootloader (legacy format),
    // extract only the writable region.
    let mut tune_data = if config.write_type == WriteType::Full
        && config.tune_data.len() != plan.expected_len
        && config.tune_data.len() == map.flash_size as usize
    {
        let offset = (plan.start - map.flash_start) as usize;
        config.tune_data[offset..offset + plan.expected_len].to_vec()
    } else {
        config.tune_data.clone()
    };
    if !config.options.is_empty() {
        options::check_option_conflicts(&config.options)?;
        match &config.xdf {
            Some(xdf) => {
                patch::apply_options_with_xdf(
                    &mut tune_data,
                    &config.options,
                    &config.ecu_id,
                    xdf,
                    cal_start,
                )?;
            }
            None => {
                return Err(CanaryError::OptionPatchNotImplemented {
                    option_name: "XDF required: set FlashConfig.xdf when options are provided"
                        .into(),
                });
            }
        }
    }
    // Determine checksum endianness from the SGBM-detected sub-variant when
    // available. MG1CS003 runs on NXP MPC5777M (PowerPC, big-endian) while
    // MG1CS024/MG1CS201 run on AURIX TC298 (TriCore, little-endian).
    // Without sub-variant detection, fall back to EcuType: MD1 is always LE
    // (TC387), and MG1 defaults to LE (most common; MG1CS003 owners MUST
    // provide stock_backup_firmware for correct detection).
    // MG1CS003 on MPC5777M has no ERCOSEK records; its DST block is
    // protected by an SGBM CRC-32 trailer instead. Required whenever the
    // resolved map or the stock backup says this is that hardware.
    let mpc5777m_map = map == apex_common::MG1CS003_MPC5777M_MEMORY_MAP;
    let needs_sgbm_crc = mpc5777m_map
        || detected_subvariant == Some(apex_common::EcuSubVariant::Mg1cs003);
    let checksum_big_endian = if let Some(sv) = detected_subvariant {
        sv.is_big_endian()
    } else if mpc5777m_map {
        true
    } else {
        if matches!(ecu_type, EcuType::Mg1) {
            tracing::warn!(
                "MG1 ECU without SGBM sub-variant detection: defaulting to little-endian \
                 checksums. If this is an MG1CS003 (MPC5777M), provide stock_backup_firmware \
                 in FlashConfig for correct big-endian checksum handling."
            );
        }
        false
    };
    let mut checksums_fixed = checksum_fix::fix_checksums(&mut tune_data, checksum_big_endian, cal_start);
    if needs_sgbm_crc {
        let block = checksum_fix::fix_sgbm_calibration_crc(&mut tune_data, cal_start)?;
        tracing::info!(
            "SGBM calibration CRC set to 0x{:08X} at 0x{:X}",
            block.computed,
            block.crc_slot
        );
        checksums_fixed += 1;
    }
    tracing::info!("Checksum correction: {} checksums fixed", checksums_fixed);
    if checksums_fixed == 0 {
        tracing::warn!("No checksums were corrected — tune data may have invalid checksums");
    }
    let expected_checksum = apex_tune_format::crc32(&tune_data);

    // Compress tune data if the ECU type supports compressed transfers.
    // MG1/MD1 ECUs use NRV2B compression for faster OBD transfers.
    let (flash_data, compressed) = if ecu_type.supports_compressed_transfer() {
        match apex_compress::compress(&tune_data) {
            Ok(compressed_data) => {
                match apex_compress::decompress(&compressed_data, tune_data.len()) {
                    Ok(decompressed) if decompressed == tune_data => {
                        tracing::info!(
                            "Compressed {} -> {} bytes ({:.0}%)",
                            tune_data.len(),
                            compressed_data.len(),
                            (compressed_data.len() as f64 / tune_data.len() as f64) * 100.0
                        );
                        (compressed_data, true)
                    }
                    Ok(_) => {
                        return Err(CanaryError::Internal(
                            "compression roundtrip verification failed: decompressed data differs from original".into(),
                        ));
                    }
                    Err(e) => {
                        return Err(CanaryError::Internal(
                            format!("compression roundtrip verification failed: decompression error: {e}"),
                        ));
                    }
                }
            }
            Err(e) => {
                tracing::warn!("Compression failed, using uncompressed transfer: {e}");
                (tune_data.clone(), false)
            }
        }
    } else {
        (tune_data.clone(), false)
    };

    // -- Recovery check: detect interrupted flash and determine resume --
    let mut skip_erase = false;
    if let Some(base_dir) = config.recovery_base_dir.as_deref() {
        let recovery_ecu_id = make_recovery_ecu_id(config);
        emit_progress(
            progress,
            ProgressPhase::Connecting,
            0,
            0,
            "Checking Recovery Point",
        );
        if let Some(point) = recovery::load_recovery_point(base_dir, &recovery_ecu_id)? {
            if recovery::can_resume(&point, expected_checksum) {
                // The previous flash reached the Writing/Verifying phase
                // (erase completed) and the tune data matches. We can safely
                // skip the erase and re-transfer all blocks.
                skip_erase = true;
                warnings.push(format!(
                    "Resuming interrupted flash (erase already completed, \
                     re-transferring all blocks from block 0; \
                     previous progress: {}/{} blocks).",
                    point.session.last_written_block, point.session.total_blocks
                ));
            } else if recovery::is_interrupted(&point) {
                warnings.push("Retry a failed map flash".into());
            }
        }
        emit_progress(
            progress,
            ProgressPhase::Connecting,
            0,
            0,
            "Saving Recovery Point",
        );
        update_recovery_point(config, &session_id, session::FlashPhase::Setup, 0, 0, expected_checksum)?;
    }

    emit_progress(
        progress,
        ProgressPhase::Connecting,
        0,
        0,
        "Contacting the DME...",
    );
    emit_progress(
        progress,
        ProgressPhase::Connecting,
        0,
        0,
        "Communicating with the DME...",
    );

    // -- Save ECU coding before entering programming session --
    emit_progress(
        progress,
        ProgressPhase::Connecting,
        0,
        0,
        "Reading ECU coding...",
    );
    let saved_coding = match uds.read_coding().await {
        Ok(coding) => Some(coding),
        Err(e) => {
            tracing::warn!("Failed to read coding (non-fatal): {e}");
            warnings.push(format!("Could not read ECU coding: {e}"));
            None
        }
    };

    // -- Phase 1: Enter programming session --
    emit_progress(
        progress,
        ProgressPhase::Connecting,
        0,
        0,
        "Preparing the DME.",
    );
    uds.enter_session(DiagnosticSession::Programming).await?;

    // -- Phase 2: Security access --
    emit_progress(progress, ProgressPhase::Connecting, 0, 0, "Accessing DME");
    perform_security_access(uds, ecu_type, config.ecu_id.engine_family, &mut warnings).await?;

    emit_progress(
        progress,
        ProgressPhase::Connecting,
        0,
        0,
        "Preparing the flash data.",
    );

    // -- Phase 3: Erase target sector(s) (if ECU requires and not resuming) --
    if map.erase_required && !skip_erase {
        update_recovery_point(
            config,
            &session_id,
            session::FlashPhase::Erasing,
            0,
            0,
            expected_checksum,
        )?;
        emit_progress(progress, ProgressPhase::Erasing, 0, 0, "Flashing the ECU.");
        let uds_erase_addr = PFLASH_BASE
            .checked_add(plan.start)
            .ok_or_else(|| CanaryError::Internal("erase address overflow".into()))?;
        let erase_params = vec![
            (uds_erase_addr >> 24) as u8,
            (uds_erase_addr >> 16) as u8,
            (uds_erase_addr >> 8) as u8,
            uds_erase_addr as u8,
            (plan.size >> 24) as u8,
            (plan.size >> 16) as u8,
            (plan.size >> 8) as u8,
            plan.size as u8,
        ];
        // Mass erase routines can take a long time on real ECUs. Use a longer
        // timeout for this specific operation to reduce the chance of aborting
        // while the ECU is still erasing flash.
        let prev_timeout = uds.timeout();
        uds.set_timeout(std::time::Duration::from_secs(120));
        let erase_res = uds
            .start_routine(apex_common::ecu_type::routines::ERASE_MEMORY, &erase_params)
            .await;
        uds.set_timeout(prev_timeout);
        erase_res?;
    }

    // -- Phase 5: Request download --
    emit_progress(progress, ProgressPhase::Writing, 0, 0, "Flashing the ECU.");
    let uds_download_addr = PFLASH_BASE
        .checked_add(plan.start)
        .ok_or_else(|| CanaryError::Internal("download address overflow".into()))?;
    let ecu_max_payload = uds
        .request_download(uds_download_addr, flash_data.len() as u32, if compressed { 0x01 } else { 0x00 })
        .await?;

    // -- Phase 6: Transfer data blocks (with retry) --
    // Use the ECU-provided max payload size (from 0x74 response) as the hard ceiling,
    // and clamp to our ECU map's known-safe transfer size.
    let transfer_size = (map.transfer_size as usize).min(ecu_max_payload);
    if transfer_size == 0 {
        return Err(CanaryError::Internal(
            "negotiated transfer size is 0".into(),
        ));
    }
    let data = &flash_data[..];
    let total_blocks = data.len().div_ceil(transfer_size);
    let total_blocks_u32: u32 = total_blocks.try_into().map_err(|_| {
        CanaryError::Internal(format!("block count {} exceeds u32 range", total_blocks))
    })?;
    update_recovery_point(
        config,
        &session_id,
        session::FlashPhase::Writing,
        0,
        total_blocks_u32,
        expected_checksum,
    )?;

    let mut last_keepalive = Instant::now();
    for (i, chunk) in data.chunks(transfer_size).enumerate() {
        emit_progress(
            progress,
            ProgressPhase::Writing,
            i as u32,
            total_blocks_u32,
            &format!("Writing block {}/{}", i + 1, total_blocks),
        );

        // ISO 14229: block counter starts at 1, increments, wraps 0xFF → 0x00.
        let block_counter = ((i + 1) % 256) as u8;

        let mut attempts = 0u8;
        let max = config.max_retries.max(1);
        loop {
            match uds.transfer_data_write(block_counter, chunk).await {
                Ok(()) => break,
                Err(e) if attempts + 1 < max => {
                    attempts += 1;
                    warnings.push(format!(
                        "Block {}/{} failed (attempt {}): {e}. Retrying...",
                        i + 1,
                        total_blocks,
                        attempts
                    ));
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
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

        // Keep the diagnostic session alive during long transfers.
        if last_keepalive.elapsed() >= std::time::Duration::from_secs(2) {
            if let Err(e) = uds.tester_present_silent().await {
                tracing::warn!("tester_present keepalive failed: {e}");
            }
            last_keepalive = Instant::now();
        }

        if i % 16 == 0 || i + 1 == total_blocks {
            update_recovery_point(
                config,
                &session_id,
                session::FlashPhase::Writing,
                i as u32 + 1,
                total_blocks_u32,
                expected_checksum,
            )?;
        }
    }

    // -- Phase 7: Request transfer exit --
    uds.request_transfer_exit().await?;

    // -- Optional: Readback CRC verification (calibration-only writes) --
    if config.verify_after_flash {
        emit_progress(
            progress,
            ProgressPhase::Verifying,
            0,
            0,
            "Verifying written data (readback)...",
        );

        let uds_verify_addr = PFLASH_BASE
            .checked_add(plan.start)
            .ok_or_else(|| CanaryError::Internal("verify address overflow".into()))?;
        let ecu_max_payload = uds.request_upload(uds_verify_addr, plan.size).await?;

        // For progress estimation, use the ECU-provided max upload payload length as a hint.
        // The ECU may send smaller blocks, so the loop also breaks on `remaining == 0`.
        let total_verify_blocks = (plan.size as usize).div_ceil(ecu_max_payload.max(1));
        let mut remaining = plan.size as usize;
        let mut hasher = apex_tune_format::Crc32::new();

        for i in 0..total_verify_blocks {
            emit_progress(
                progress,
                ProgressPhase::Verifying,
                i as u32,
                total_verify_blocks as u32,
                &format!("Verifying block {}/{}", i + 1, total_verify_blocks),
            );
            // ISO 14229: block counter starts at 1, increments, wraps 0xFF → 0x00.
            let block_counter = ((i + 1) % 256) as u8;
            let chunk = uds.transfer_data_read(block_counter).await?;
            let take = remaining.min(chunk.len());
            hasher.update(&chunk[..take]);
            remaining = remaining.saturating_sub(take);
            if remaining == 0 {
                break;
            }
        }

        uds.request_transfer_exit().await?;

        let actual = hasher.finalize();
        if actual != expected_checksum {
            return Err(CanaryError::ChecksumMismatch {
                expected: expected_checksum,
                actual,
            });
        }
    }

    // -- Post-flash sequence: default session, clear DTCs, restore coding --
    emit_progress(
        progress,
        ProgressPhase::Connecting,
        0,
        0,
        "Post-flash cleanup...",
    );
    match post_flash::post_flash_sequence(uds, saved_coding.as_ref(), progress).await {
        Ok(msgs) => warnings.extend(msgs),
        Err(e) => {
            tracing::warn!("Post-flash sequence failed (non-fatal): {e}");
            warnings.push(format!("Post-flash sequence failed: {e}"));
        }
    }

    if matches!(config.write_type, WriteType::StockEraseUnlock) {
        warnings.push(
            "Stock erase-unlock flow selected; unlock patch erase sequence is pending exact reference-flow parity implementation.".into(),
        );
    }

    // -- Phase 8: ECU reset (optional) --
    if config.reset_after_flash {
        emit_progress(
            progress,
            ProgressPhase::Resetting,
            0,
            0,
            "Restarting the ECU...",
        );
        uds.ecu_reset(apex_uds::session::ResetType::HardReset)
            .await?;
    }

    let checksum = expected_checksum;
    let elapsed_ms = start.elapsed().as_millis() as u64;

    emit_progress(
        progress,
        ProgressPhase::Complete,
        total_blocks_u32,
        total_blocks_u32,
        "SUCCESS! Turn off ignition and wait 30 seconds.",
    );

    if let Some(base_dir) = config.recovery_base_dir.as_deref() {
        let recovery_ecu_id = make_recovery_ecu_id(config);
        if let Err(e) = recovery::clear_recovery_point(base_dir, &recovery_ecu_id) {
            tracing::warn!("failed to clear recovery point: {e}");
        }
    }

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

    #[test]
    fn validate_write_plan_safety_rejects_bootloader_overlap() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::B58);
        let map = ecu_type.memory_map();
        let bl = map.bootloader_sector().expect("bootloader sector");

        let plan = WritePlan {
            start: bl.start,
            size: bl.size,
            expected_len: bl.size as usize,
        };

        let err = validate_write_plan_safety(&map, &plan).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("bootloader"), "got: {msg}");
    }

    #[test]
    fn validate_write_plan_safety_all_write_types_avoid_bootloader() {
        let families = [
            EngineFamily::N54,
            EngineFamily::N55,
            EngineFamily::S55,
            EngineFamily::B58,
            EngineFamily::B48Gen2,
            EngineFamily::S58,
            EngineFamily::S63,
            EngineFamily::N13,
        ];
        let write_types = [
            WriteType::Map,
            WriteType::StockMap,
            WriteType::StockEraseUnlock,
            WriteType::StockKeepUnlock,
            WriteType::Full,
            WriteType::Long,
        ];
        for family in families {
            let ecu_type = EcuType::from_engine_family(family);
            let map = ecu_type.memory_map();
            for wt in write_types {
                let plan = write_plan_for(&map, wt).expect("write plan");
                validate_write_plan_safety(&map, &plan).expect("safe plan");
            }
        }
    }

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
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: None,
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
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
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: None,
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
        };
        let err = flash_ecu(&mut uds, &config, None).await.unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("does not match"),
            "expected size mismatch error, got: {msg}"
        );
    }

    #[tokio::test]
    async fn flash_rejects_full_write_with_wrong_sized_data() {
        let mock = MockTransport::new();
        let mut uds = UdsClient::new(mock);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::B58),
            tune_data: vec![0x00; 1024], // obviously wrong size
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Full,
            reset_after_flash: false,
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: Some(apex_common::UnlockType::Bench),
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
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
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: Some(UnlockType::Bench),
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
        };
        let result = flash_ecu(&mut uds, &config, Some(&cb)).await.unwrap();
        assert!(result.success);
        assert_eq!(result.checksum, apex_tune_format::crc32(&cal));
        assert!(result.elapsed_ms < 5000, "flash should be fast in mock");
        assert!(cb.event_count() > 0, "should have progress events");
        let messages: Vec<String> = cb
            .events()
            .iter()
            .filter_map(|e| e.message.clone())
            .collect();
        assert!(
            messages
                .iter()
                .any(|m| m == "Contacting the DME..." || m == "Communicating with the DME..."),
            "missing expected pre-flash stage messages: {messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|m| m == "SUCCESS! Turn off ignition and wait 30 seconds."),
            "missing expected completion message: {messages:?}"
        );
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
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: None,
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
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
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: None,
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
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
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: Some(UnlockType::Bench),
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
        };
        let result = flash_ecu(&mut uds, &config, None).await.unwrap();
        assert!(result.success);
    }

    #[tokio::test]
    async fn flash_resume_skips_erase_on_interrupted_write() {
        use apex_test_utils::{script_successful_flash_resume, uds_trace_steps};
        use tempfile::TempDir;

        let tmp = TempDir::new().unwrap();

        // Compute the checksum of the tune data we'll flash.
        let cal = test_calibration_data(EngineFamily::B58, 0xAA);
        let expected_checksum = apex_tune_format::crc32(&cal);

        // Simulate an interrupted flash: create a recovery point showing
        // the Writing phase was reached (erase completed, some blocks written).
        let recovery_session = session::FlashSessionState {
            session_id: "interrupted-001".into(),
            ecu_id: "resume-test-ecu".into(),
            phase: session::FlashPhase::Writing,
            last_written_block: 42,
            total_blocks: 192,
            tune_checksum: expected_checksum,
            started_at: "2026-02-12T12:00:00Z".into(),
            updated_at: "2026-02-12T12:01:30Z".into(),
        };
        recovery::save_recovery_point(tmp.path(), &recovery_session).unwrap();

        // Script mock WITHOUT erase response — erase should be skipped.
        let mock = MockTransport::new();
        script_successful_flash_resume(&mock, EngineFamily::B58);

        let mut uds = UdsClient::new(mock.clone());
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::B58),
            tune_data: cal.clone(),
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: Some(UnlockType::Bench),
            recovery_base_dir: Some(tmp.path().to_path_buf()),
            recovery_ecu_id: Some("resume-test-ecu".into()),
            stock_backup_firmware: None,
            xdf: None,
        };

        let result = flash_ecu(&mut uds, &config, None).await.unwrap();
        assert!(result.success, "resumed flash should succeed");
        assert_eq!(result.checksum, expected_checksum);

        // Verify the UDS trace does NOT contain an erase routine call.
        let reqs = mock.requests();
        let trace = uds_trace_steps(&reqs);
        assert!(
            !trace.iter().any(|s| s.starts_with("31:")),
            "erase routine (0x31) should be skipped on resume, trace: {trace:?}"
        );
        // But should still have session, security, download, transfer, exit.
        assert!(trace.iter().any(|s| s == "10:02"), "missing session enter");
        // B58 = MG1 → supplier-level (0x11) RequestSeed via the already-unlocked path.
        assert!(trace.iter().any(|s| s == "27:11"), "missing security seed");
        assert!(
            trace.iter().any(|s| s.starts_with("34:")),
            "missing request download"
        );
        assert!(trace.iter().any(|s| s == "36"), "missing transfer data");
        assert!(trace.iter().any(|s| s == "37"), "missing transfer exit");

        // Verify recovery point was cleared after success.
        assert!(
            !recovery::has_recovery_point(tmp.path(), "resume-test-ecu"),
            "recovery point should be cleared after successful flash"
        );

        // All mock responses should be consumed.
        assert_eq!(mock.remaining_responses(), 0);

        // Result should contain a resume warning.
        assert!(
            result.warnings.iter().any(|w| w.contains("Resuming")),
            "should have resume warning, got: {:?}",
            result.warnings
        );
    }

    #[tokio::test]
    async fn flash_no_resume_when_checksum_differs() {
        use tempfile::TempDir;

        let tmp = TempDir::new().unwrap();

        // Create a recovery point with a DIFFERENT checksum.
        let recovery_session = session::FlashSessionState {
            session_id: "interrupted-002".into(),
            ecu_id: "checksum-test-ecu".into(),
            phase: session::FlashPhase::Writing,
            last_written_block: 10,
            total_blocks: 192,
            tune_checksum: 0xDEADDEAD, // Won't match actual tune
            started_at: "2026-02-12T12:00:00Z".into(),
            updated_at: "2026-02-12T12:01:30Z".into(),
        };
        recovery::save_recovery_point(tmp.path(), &recovery_session).unwrap();

        // Script mock WITH erase — full flow expected since checksums differ.
        let mock = MockTransport::new();
        script_successful_flash(&mock, EngineFamily::B58);

        let mut uds = UdsClient::new(mock.clone());
        let cal = test_calibration_data(EngineFamily::B58, 0xBB);
        let config = FlashConfig {
            ecu_id: test_ecu_id(EngineFamily::B58),
            tune_data: cal,
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: Some(UnlockType::Bench),
            recovery_base_dir: Some(tmp.path().to_path_buf()),
            recovery_ecu_id: Some("checksum-test-ecu".into()),
            stock_backup_firmware: None,
            xdf: None,
        };

        let result = flash_ecu(&mut uds, &config, None).await.unwrap();
        assert!(result.success, "full flash should succeed");

        // Should NOT have a "Resuming" warning — checksums differ, so full flow.
        assert!(
            !result.warnings.iter().any(|w| w.contains("Resuming")),
            "should NOT resume when checksums differ, got: {:?}",
            result.warnings
        );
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
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: Some(UnlockType::Bench),
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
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
        // Pre-flash coding read (NRC 0x31 = no coding data)
        mock.push_nrc(0x22, 0x31);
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
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type: Some(UnlockType::Bench),
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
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

    // -- detect_write_type tests ------------------------------------------------

    #[test]
    fn detect_write_type_b58_map() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::B58);
        let map = ecu_type.memory_map();
        let cal_size = map.calibration_sector().unwrap().size as usize;
        assert_eq!(
            detect_write_type(cal_size, &map),
            Some(WriteType::Map),
        );
    }

    #[test]
    fn detect_write_type_b58_full() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::B58);
        let map = ecu_type.memory_map();
        let full_size = map.flash_size as usize;
        assert_eq!(
            detect_write_type(full_size, &map),
            Some(WriteType::Full),
        );
    }

    #[test]
    fn detect_write_type_b58_unknown() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::B58);
        let map = ecu_type.memory_map();
        assert_eq!(detect_write_type(42, &map), None);
    }

    #[test]
    fn detect_write_type_n55_map() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::N55);
        let map = ecu_type.memory_map();
        let cal_size = map.calibration_sector().unwrap().size as usize;
        assert_eq!(
            detect_write_type(cal_size, &map),
            Some(WriteType::Map),
        );
    }

    #[test]
    fn detect_write_type_n55_full() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::N55);
        let map = ecu_type.memory_map();
        let full_size = map.flash_size as usize;
        assert_eq!(
            detect_write_type(full_size, &map),
            Some(WriteType::Full),
        );
    }

    #[test]
    fn detect_write_type_n55_unknown() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::N55);
        let map = ecu_type.memory_map();
        assert_eq!(detect_write_type(999, &map), None);
    }

    #[test]
    fn detect_write_type_long_with_program_sector() {
        use apex_common::MemorySector;

        static SECTORS: &[MemorySector] = &[
            MemorySector { name: "Bootloader", start: 0, size: 0x10000, protected: true },
            MemorySector { name: "Calibration", start: 0x10000, size: 0x30000, protected: false },
            MemorySector { name: "Program", start: 0x40000, size: 0x20000, protected: true },
        ];
        let map = EcuMemoryMap {
            flash_start: 0,
            flash_size: 0x60000,
            block_size: 0x4000,
            transfer_size: 0x200,
            erase_required: true,
            sectors: SECTORS,
        };

        let cal_size = 0x30000_usize;
        let long_size = 0x30000 + 0x20000;
        assert_eq!(detect_write_type(cal_size, &map), Some(WriteType::Map));
        assert_eq!(detect_write_type(long_size, &map), Some(WriteType::Long));
        assert_eq!(detect_write_type(0x60000, &map), Some(WriteType::Full));
        assert_eq!(detect_write_type(0x45000, &map), None);
    }

    // -- battery_charger_recommended tests --------------------------------------

    #[test]
    fn charger_recommended_for_full_and_long() {
        assert!(battery_charger_recommended(WriteType::Full));
        assert!(battery_charger_recommended(WriteType::Long));
    }

    #[test]
    fn charger_not_recommended_for_map_writes() {
        assert!(!battery_charger_recommended(WriteType::Map));
        assert!(!battery_charger_recommended(WriteType::StockMap));
    }

    #[test]
    fn charger_recommended_for_stock_unlock_writes() {
        assert!(battery_charger_recommended(WriteType::StockEraseUnlock));
        assert!(battery_charger_recommended(WriteType::StockKeepUnlock));
    }

    // -- pre_flash_warnings tests -----------------------------------------------

    #[test]
    fn pre_flash_warnings_map_write() {
        let w = pre_flash_warnings(WriteType::Map);
        assert!(!w.charger_recommended);
        assert_eq!(w.estimated_duration, "1-3 minutes");
        assert!(!w.user_instructions.iter().any(|i| i.contains("charger")));
    }

    #[test]
    fn pre_flash_warnings_full_write() {
        let w = pre_flash_warnings(WriteType::Full);
        assert!(w.charger_recommended);
        assert_eq!(w.estimated_duration, "10-20 minutes");
        assert!(w.user_instructions.iter().any(|i| i.contains("charger")));
    }

    #[test]
    fn pre_flash_warnings_long_write() {
        let w = pre_flash_warnings(WriteType::Long);
        assert!(w.charger_recommended);
        assert_eq!(w.estimated_duration, "5-10 minutes");
        assert!(w.user_instructions.iter().any(|i| i.contains("charger")));
    }

    #[test]
    fn pre_flash_warnings_stock_map() {
        let w = pre_flash_warnings(WriteType::StockMap);
        assert!(!w.charger_recommended);
        assert_eq!(w.estimated_duration, "1-3 minutes");
    }

    #[test]
    fn pre_flash_warnings_stock_erase_unlock() {
        let w = pre_flash_warnings(WriteType::StockEraseUnlock);
        assert!(w.charger_recommended);
        assert_eq!(w.estimated_duration, "5-15 minutes");
    }

    #[test]
    fn pre_flash_warnings_stock_keep_unlock() {
        let w = pre_flash_warnings(WriteType::StockKeepUnlock);
        assert!(w.charger_recommended);
        assert_eq!(w.estimated_duration, "5-15 minutes");
    }

    #[test]
    fn pre_flash_warnings_always_include_basics() {
        for wt in [WriteType::Map, WriteType::Full, WriteType::Long] {
            let w = pre_flash_warnings(wt);
            assert!(w.user_instructions.iter().any(|i| i.contains("Ignition ON")));
            assert!(w.user_instructions.iter().any(|i| i.contains("Headlights OFF")));
            assert!(w.user_instructions.iter().any(|i| i.contains("Airplane Mode")));
        }
    }
}
