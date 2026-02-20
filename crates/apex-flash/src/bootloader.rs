//! Bootloader operations — read, write (feature-gated), patch, and validate the ECU bootloader.
//!
//! The bootloader is the first code that runs when the ECU powers on. It is
//! responsible for initializing hardware and launching the application firmware.
//!
//! Bootloader operations are critical and carry high risk. A failed bootloader
//! write can permanently brick the ECU (requiring bench recovery or replacement).
//!
//! ## Safety Contract
//!
//! - `flash_ecu` does **not** use any bootloader write routines.
//! - Bootloader *writes* are compiled only when the `dangerous-bootloader-write`
//!   Cargo feature is enabled.
//!
//! From RE:
//! - `"Installing bootloader (2mins)."` — Full bootloader install
//! - `"Patching - Already Patched"` — Bootloader already has the unlock patch
//! - `"Patching - General Error"` / `"Patching - Unknown Error"` — Patch failures
//! - `OPS_WIP_READING_BTLD` — Reading bootloader
//! - `OPS_WIP_FIXING_BTLD` — Fixing/patching bootloader
//! - `OPS_WIP_WRITING_BTLD` — Writing bootloader
//! - `OPS_WIP_VALIDATING_BTLD` — Validating bootloader
//! - `OPS_WIP_COPYING_BTLD` — Copying bootloader

use apex_common::{
    ecu_type::PFLASH_BASE, CanaryError, EcuId, EcuType, ProgressCallback, ProgressEvent,
    ProgressPhase,
};
use apex_transport::Transport;
use serde::{Deserialize, Serialize};

/// Actual MG1/MD1 bootloader binary size in bytes.
///
/// Verified from 11 stock bootloader binaries shipped in MG Flasher v478 APK.
/// All 11 binaries are exactly this size — fully packed with no padding (last
/// 4 bytes are a per-binary CRC/checksum).
///
/// This is the size of the bootloader **executable**, which is smaller than the
/// full "Bootloader" sector in `EcuMemoryMap` (which covers the entire protected
/// region including program code up to `cal_start`).
pub const MG1_BOOTLOADER_BINARY_SIZE: usize = 0x37EE0; // 229,088 bytes

/// OBD unlock status for first-time flash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OBDUnlockStatus {
    /// ECU has never been unlocked — requires first-time unlock procedure.
    Virgin,
    /// ECU was previously unlocked and is ready for OBD flash.
    Unlocked,
    /// ECU was unlocked but the unlock patch was corrupted.
    NeedsRecovery,
    /// Unknown state — could not determine.
    Unknown,
}

/// Which tool performed the unlock (if detectable).
///
/// From MHD RE (CheckUnlock_* string table) and BM3 RE (`isPatched`,
/// `patchFlashWithMarker`, `patchLoaderWithMarker`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockTool {
    /// MHD basic OBD unlock (RSA bypass only, no MHD+ features).
    /// MHD RE: `CheckUnlock_detectedBasic`
    MhdBasic,
    /// MHD+ unlock with live-adjustment feature suite.
    /// MHD RE: `CheckUnlock_detectedMHDplus` — "with MHD+ v {0} detected."
    MhdPlus { version: String },
    /// Bootmod3 unlock.
    /// BM3 RE: `patchFlashWithMarker` / `patchLoaderWithMarker`
    Bm3,
    /// Physical bench unlock (FEMTO, AutoTuner, etc.).
    /// MHD RE: `CheckUnlock_detectedBench`
    Bench,
    /// 1769 unlock (added in MHD v4.86).
    Unlock1769,
    /// Unknown third-party unlock tool.
    ThirdParty,
}

impl std::fmt::Display for UnlockTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MhdBasic => write!(f, "MHD (basic)"),
            Self::MhdPlus { version } => write!(f, "MHD+ v{version}"),
            Self::Bm3 => write!(f, "bootmod3"),
            Self::Bench => write!(f, "bench unlock"),
            Self::Unlock1769 => write!(f, "1769"),
            Self::ThirdParty => write!(f, "unknown third-party"),
        }
    }
}

/// Detailed result from bootloader unlock status detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockDetection {
    /// Overall status.
    pub status: OBDUnlockStatus,
    /// Which tool performed the unlock (if detected).
    pub tool: Option<UnlockTool>,
    /// Human-readable description matching MHD's CheckUnlock messages.
    pub description: String,
}

// ---------------------------------------------------------------------------
// Known unlock tool markers
//
// Each tool writes a recognizable byte pattern into the bootloader sector
// when it patches the RSA verification routine. The marker location and
// content varies per tool.
//
// Sources:
// - MHD RE: CheckUnlock_detectedMHDplus, CheckUnlock_detectedBasic, etc.
// - BM3 RE: fl298.patchFlashWithMarker, fl298.patchLoaderWithMarker,
//   fl5777.isPatched, "Btld already patched"
// ---------------------------------------------------------------------------

struct MarkerDef {
    /// Byte pattern to match.
    pattern: &'static [u8],
    /// Which tool this marker identifies.
    tool: fn(&[u8]) -> UnlockTool,
}

/// MHD+ writes "MHD+" followed by a version byte/string.
const MARKER_MHD_PLUS: &[u8] = b"MHD+";
/// MHD basic OBD unlock writes "MHD\x00" (no plus features).
const MARKER_MHD_BASIC: &[u8] = b"MHD\x00";
/// BM3 writes a marker during patchFlashWithMarker / patchLoaderWithMarker.
const MARKER_BM3: &[u8] = b"BM3\x00";
/// 1769 unlock detection (added MHD v4.86).
const MARKER_1769: &[u8] = b"1769";

/// Candidate offsets where unlock tool markers may be written.
///
/// Verified against 11 stock bootloader binaries from MG Flasher APK v478:
/// the 0x100-0x1FF region is zeroed across ALL stock bootloaders (reserved
/// space between the SGBM block header and the segment descriptor table).
///
/// Offsets 0x200, 0x3F0, 0x400 contain active segment descriptor data in
/// stock bootloaders and are NOT valid marker locations.
const MARKER_SCAN_OFFSETS: &[usize] = &[
    0x1F0,     // primary marker location (confirmed zeroed in all 11 stock BTLDs)
    0x1E0,     // within the 0x100-0x1FF reserved zone
    0x100,     // start of the 0x100-0x1FF reserved zone
    0x020,     // secondary reserved zone (0x020-0x03F, zeroed in all 11)
    0x2F0,     // segment table end padding (zeroed in all 11)
];

/// Maximum extent to scan for markers in the full-sector fallback.
/// Scans beyond the actual bootloader binary would search program code,
/// producing false positives for short patterns like "1769" or "MHD\x00".
const MAX_MARKER_SCAN_EXTENT: usize = MG1_BOOTLOADER_BINARY_SIZE;

/// Full RSA verification call-site context (stock).
/// From BM3 RE: `da0ee9ff` preamble + `00265ff20980` branch.
/// The preamble makes this pattern unique enough to avoid false positives.
const RSA_STOCK_CONTEXT: &[u8] = &[
    0xda, 0x0e, 0xe9, 0xff,  // preamble (always present)
    0x00, 0x26,              // MOV instruction prefix
    0x5f, 0xf2, 0x09, 0x80,  // branch to RSA verify (stock)
];

/// Full RSA verification call-site context (patched / unlocked).
/// The branch target is NOP'd out (replaced with zeros).
const RSA_PATCHED_CONTEXT: &[u8] = &[
    0xda, 0x0e, 0xe9, 0xff,  // preamble (always present)
    0x00, 0x26,              // MOV instruction prefix
    0x00, 0x00, 0x00, 0x00,  // NOP'd — RSA bypassed
];

const MARKER_DEFS: &[MarkerDef] = &[
    MarkerDef {
        pattern: MARKER_MHD_PLUS,
        tool: |region| {
            let version_bytes = &region[4..];
            let version_end = version_bytes
                .iter()
                .position(|&b| b == 0 || !b.is_ascii_graphic())
                .unwrap_or(version_bytes.len());
            let version = std::str::from_utf8(&version_bytes[..version_end])
                .unwrap_or("unknown")
                .to_string();
            UnlockTool::MhdPlus { version }
        },
    },
    MarkerDef {
        pattern: MARKER_MHD_BASIC,
        tool: |_| UnlockTool::MhdBasic,
    },
    MarkerDef {
        pattern: MARKER_BM3,
        tool: |_| UnlockTool::Bm3,
    },
    MarkerDef {
        pattern: MARKER_1769,
        tool: |_| UnlockTool::Unlock1769,
    },
];

/// Check the ECU's OBD unlock status by scanning bootloader data for known
/// unlock tool signatures.
///
/// This is an enhanced version that scans multiple offsets for multiple
/// tool signatures, matching MHD's `CheckUnlock_*` detection and BM3's
/// `isPatched` / `checkUnlockStatus` behavior.
///
/// Detection priority:
/// 1. Known tool markers (MHD+, MHD basic, BM3, 1769) at multiple offsets
/// 2. Entirely erased flash (all 0xFF) in first 1 KB — corrupted / needs recovery
/// 3. Entirely zeroed bootloader — virgin ECU
/// 4. Unknown pattern — possibly unlocked by an unrecognized tool
pub fn check_unlock_status(bootloader_data: &[u8]) -> OBDUnlockStatus {
    detect_unlock(bootloader_data).status
}

/// Detailed unlock status detection with tool identification.
pub fn detect_unlock(bootloader_data: &[u8]) -> UnlockDetection {
    if bootloader_data.len() < 256 {
        return UnlockDetection {
            status: OBDUnlockStatus::Unknown,
            tool: None,
            description: "Bootloader data too small for analysis.".into(),
        };
    }

    // Scan all candidate offsets for known tool markers.
    for offset in MARKER_SCAN_OFFSETS {
        if *offset + 16 > bootloader_data.len() {
            continue;
        }
        let region = &bootloader_data[*offset..*offset + 16];

        for def in MARKER_DEFS {
            if region.starts_with(def.pattern) {
                let tool = (def.tool)(region);
                let description = format!("Unlock detected: {tool}.");
                return UnlockDetection {
                    status: OBDUnlockStatus::Unlocked,
                    tool: Some(tool),
                    description,
                };
            }
        }
    }

    // Full-sector scan for markers that might be at non-standard offsets.
    // Only scan aligned 16-byte boundaries for performance.
    let scan_limit = bootloader_data.len().min(MAX_MARKER_SCAN_EXTENT);
    for offset in (0..scan_limit.saturating_sub(16)).step_by(16) {
        if MARKER_SCAN_OFFSETS.contains(&offset) {
            continue;
        }
        let region = &bootloader_data[offset..offset + 16];
        for def in MARKER_DEFS {
            if region.starts_with(def.pattern) {
                let tool = (def.tool)(region);
                let description = format!("Unlock detected at offset 0x{offset:04X}: {tool}.");
                return UnlockDetection {
                    status: OBDUnlockStatus::Unlocked,
                    tool: Some(tool),
                    description,
                };
            }
        }
    }

    // RSA verification routine patch detection (Gen 2 Aurix / TriCore only).
    //
    // These are TriCore instruction patterns. On Gen 1 SPC (MPC5777M / PowerPC),
    // the instruction encoding is completely different and this scan will produce
    // neither false positives nor true positives. Gen 1 detection would require
    // PowerPC-specific patterns from BM3's fl5777 module.
    if bootloader_data.len() >= 0x6000 {
        let code_section = &bootloader_data[0x4000..0x6000];
        let has_patched_rsa = code_section
            .windows(RSA_PATCHED_CONTEXT.len())
            .any(|w| w == RSA_PATCHED_CONTEXT);
        let has_stock_rsa = code_section
            .windows(RSA_STOCK_CONTEXT.len())
            .any(|w| w == RSA_STOCK_CONTEXT);

        if has_patched_rsa && !has_stock_rsa {
            return UnlockDetection {
                status: OBDUnlockStatus::Unlocked,
                tool: Some(UnlockTool::ThirdParty),
                description: "RSA verification routine is NOP'd (patched). \
                              Unlocked by tool that did not leave a marker."
                    .into(),
            };
        }
    }

    // Check for erased flash (corrupted bootloader).
    let check_range = bootloader_data.len().min(1024);
    if bootloader_data[..check_range].iter().all(|&b| b == 0xFF) {
        return UnlockDetection {
            status: OBDUnlockStatus::NeedsRecovery,
            tool: None,
            description: "Bootloader appears erased (all 0xFF). Recovery needed.".into(),
        };
    }

    // Check for virgin ECU (all zeros in the typical marker regions).
    let marker_regions_zeroed = MARKER_SCAN_OFFSETS.iter().all(|&off| {
        if off + 16 > bootloader_data.len() {
            return true;
        }
        bootloader_data[off..off + 16].iter().all(|&b| b == 0x00)
    });

    if marker_regions_zeroed {
        return UnlockDetection {
            status: OBDUnlockStatus::Virgin,
            tool: None,
            description: "No unlock detected. ECU appears to be in stock/virgin state.".into(),
        };
    }

    UnlockDetection {
        status: OBDUnlockStatus::Unknown,
        tool: None,
        description: "Unrecognized bootloader pattern. May be unlocked by an unsupported tool.".into(),
    }
}

/// Comprehensive unlock assessment combining bootloader version classification
/// with binary pattern detection.
///
/// This is the recommended entry point for determining an ECU's unlock status.
/// It correlates the DID 0xF180 BTLD version (security wave classification)
/// with the actual bootloader binary content (tool marker and RSA patch detection).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullUnlockAssessment {
    /// Bootloader version info from DID 0xF180 string.
    pub btld_info: apex_common::BootloaderInfo,
    /// Binary scan results (if bootloader data was provided).
    pub binary_detection: Option<UnlockDetection>,
    /// Security wave classification.
    pub security_wave: apex_common::SecurityWave,
    /// Overall unlock status (combines both signals).
    pub status: OBDUnlockStatus,
    /// Which tool performed the unlock (from binary detection).
    pub tool: Option<UnlockTool>,
    /// Human-readable summary.
    pub summary: String,
}

/// Perform a comprehensive unlock assessment.
///
/// # Arguments
///
/// - `boot_sw_id`: DID 0xF180 response string (e.g. "BTLD-001.007.001").
/// - `bootloader_data`: Optional raw bootloader sector bytes from `read_bootloader`.
///   If `None`, only BTLD version classification is performed.
/// - `boot_ctrl_version`: Optional boot control version string for Wave 3 detection.
pub fn full_unlock_assessment(
    boot_sw_id: &str,
    bootloader_data: Option<&[u8]>,
    boot_ctrl_version: Option<&str>,
) -> FullUnlockAssessment {
    let btld_info = apex_common::identify_bootloader(boot_sw_id);

    let bcv = boot_ctrl_version.and_then(apex_common::parse_boot_ctrl_version);
    let security_wave = btld_info.security_wave(bcv.as_ref());

    let binary_detection = bootloader_data.map(detect_unlock);

    let (status, tool, summary) = match &binary_detection {
        Some(det) => {
            let combined_status = det.status;
            let combined_tool = det.tool.clone();

            let wave_str = format!("{security_wave}");
            let btld_note = if btld_info.classification_uncertain {
                " (BTLD version not in known database — wave classification is estimated)"
            } else {
                ""
            };

            let summary = format!(
                "{} Security: {wave_str}{btld_note}.",
                det.description
            );

            (combined_status, combined_tool, summary)
        }
        None => {
            let uncertain_note = if btld_info.classification_uncertain {
                " (wave classification is estimated — BTLD version not in known database)"
            } else {
                ""
            };
            let summary = match security_wave {
                apex_common::SecurityWave::Wave1 => format!(
                    "BTLD classification only (no binary data). \
                     Wave 1 — OBD unlock should be available.{uncertain_note}"
                ),
                apex_common::SecurityWave::Wave2 => format!(
                    "BTLD classification only (no binary data). \
                     Wave 2 — bench unlock likely required.{uncertain_note}"
                ),
                apex_common::SecurityWave::Wave3 => format!(
                    "BTLD classification only (no binary data). \
                     Wave 3 — specialized unlock service required.{uncertain_note}"
                ),
            };
            (OBDUnlockStatus::Unknown, None, summary)
        }
    };

    FullUnlockAssessment {
        btld_info,
        binary_detection,
        security_wave,
        status,
        tool,
        summary,
    }
}

/// Current phase of a bootloader operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BootloaderPhase {
    /// Reading the current bootloader from the ECU.
    Reading,
    /// Validating the bootloader integrity.
    Validating,
    /// Patching the bootloader (applying unlock or fixes).
    Patching,
    /// Writing the patched bootloader back to the ECU.
    Writing,
    /// Copying bootloader data (internal ECU operation).
    Copying,
    /// Bootloader operation complete.
    Complete,
}

impl std::fmt::Display for BootloaderPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reading => write!(f, "Reading bootloader"),
            Self::Validating => write!(f, "Validating bootloader"),
            Self::Patching => write!(f, "Patching bootloader"),
            Self::Writing => write!(f, "Writing bootloader"),
            Self::Copying => write!(f, "Copying bootloader"),
            Self::Complete => write!(f, "Bootloader operation complete"),
        }
    }
}

/// Result of a bootloader patch attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatchResult {
    /// Patch applied successfully.
    Success,
    /// Bootloader was already patched — no action needed.
    AlreadyPatched,
    /// Patch failed with an error.
    Failed { reason: String },
}

/// Read the bootloader sector from the ECU.
///
/// Uses UDS RequestUpload to read the protected bootloader area.
/// Requires an active programming session with security access.
pub async fn read_bootloader<T: Transport>(
    uds: &apex_uds::UdsClient<T>,
    ecu_id: &EcuId,
    progress: Option<&dyn ProgressCallback>,
) -> Result<Vec<u8>, CanaryError> {
    let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);

    if ecu_type.protocol() == apex_common::ecu_type::DiagProtocol::Kwp2000 {
        return Err(CanaryError::Internal(
            "bootloader operations require UDS protocol (not supported on KWP2000 ECUs)".into(),
        ));
    }

    let map = ecu_type.memory_map();
    let bl = map
        .bootloader_sector()
        .ok_or_else(|| CanaryError::Internal("no bootloader sector for this ECU type".into()))?;

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Reading,
            current_step: 0,
            total_steps: 0,
            message: Some("Reading bootloader...".into()),
        });
    }

    let uds_addr = PFLASH_BASE.checked_add(bl.start)
        .ok_or_else(|| CanaryError::Internal("PFLASH address overflow".into()))?;
    let ecu_max_payload = uds.request_upload(uds_addr, bl.size).await?;

    // Clamp to our map's known-safe transfer size.
    let transfer_size = (map.transfer_size as usize).min(ecu_max_payload);
    if transfer_size == 0 {
        return Err(CanaryError::Internal(
            "negotiated transfer size is 0".into(),
        ));
    }
    let total_blocks = (bl.size as usize).div_ceil(transfer_size);
    let mut data = Vec::with_capacity(bl.size as usize);
    let mut remaining = bl.size as usize;

    for i in 0..total_blocks {
        if let Some(cb) = progress {
            cb.on_progress(ProgressEvent {
                phase: ProgressPhase::Reading,
                current_step: i as u32,
                total_steps: total_blocks as u32,
                message: Some(format!(
                    "Reading bootloader block {}/{}",
                    i + 1,
                    total_blocks
                )),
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

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Complete,
            current_step: total_blocks as u32,
            total_steps: total_blocks as u32,
            message: Some("Bootloader read complete.".into()),
        });
    }

    Ok(data)
}

/// Write a bootloader image to the ECU.
///
/// **DANGER:** Writing the bootloader incorrectly can permanently brick the ECU.
/// This operation should only be performed when absolutely necessary (e.g.,
/// applying an unlock patch or recovering from corruption).
///
/// The bootloader sector is normally protected. The ECU must be in a special
/// programming mode with elevated security access for this to succeed.
#[cfg(feature = "dangerous-bootloader-write")]
pub async fn write_bootloader<T: Transport>(
    uds: &apex_uds::UdsClient<T>,
    ecu_id: &EcuId,
    bootloader_data: &[u8],
    progress: Option<&dyn ProgressCallback>,
) -> Result<(), CanaryError> {
    let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);

    if ecu_type.protocol() == apex_common::ecu_type::DiagProtocol::Kwp2000 {
        return Err(CanaryError::Internal(
            "bootloader operations require UDS protocol (not supported on KWP2000 ECUs)".into(),
        ));
    }

    let map = ecu_type.memory_map();
    let bl = map
        .bootloader_sector()
        .ok_or_else(|| CanaryError::Internal("no bootloader sector for this ECU type".into()))?;

    if bootloader_data.len() as u32 != bl.size {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "Bootloader data size {} does not match sector size {}",
                bootloader_data.len(),
                bl.size
            ),
        });
    }

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Erasing,
            current_step: 0,
            total_steps: 0,
            message: Some("Erasing bootloader sector...".into()),
        });
    }

    // Erase bootloader sector
    let uds_addr = PFLASH_BASE.checked_add(bl.start)
        .ok_or_else(|| CanaryError::Internal("PFLASH address overflow".into()))?;
    let erase_params = vec![
        (uds_addr >> 24) as u8,
        (uds_addr >> 16) as u8,
        (uds_addr >> 8) as u8,
        uds_addr as u8,
        (bl.size >> 24) as u8,
        (bl.size >> 16) as u8,
        (bl.size >> 8) as u8,
        bl.size as u8,
    ];
    uds.start_routine(
        apex_common::ecu_type::routines::ERASE_MEMORY_SECTOR,
        &erase_params,
    )
    .await?;

    // Request download to bootloader area
    let ecu_max_payload = uds.request_download(uds_addr, bl.size, 0x00).await?;

    let transfer_size = (map.transfer_size as usize).min(ecu_max_payload);
    if transfer_size == 0 {
        return Err(CanaryError::Internal(
            "negotiated transfer size is 0".into(),
        ));
    }
    let total_blocks = bootloader_data.len().div_ceil(transfer_size);

    for (i, chunk) in bootloader_data.chunks(transfer_size).enumerate() {
        if let Some(cb) = progress {
            cb.on_progress(ProgressEvent {
                phase: ProgressPhase::Writing,
                current_step: i as u32,
                total_steps: total_blocks as u32,
                message: Some(format!(
                    "Writing bootloader block {}/{}",
                    i + 1,
                    total_blocks
                )),
            });
        }
        // ISO 14229: block counter starts at 1, increments, wraps 0xFF → 0x00.
        let block_counter = ((i + 1) % 256) as u8;
        uds.transfer_data_write(block_counter, chunk).await?;
    }

    uds.request_transfer_exit().await?;

    // Verification: read back and compare.
    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Verifying,
            current_step: 0,
            total_steps: 1,
            message: Some("Verifying bootloader write...".into()),
        });
    }

    let verify_data = read_bootloader(uds, ecu_id, None).await?;
    if verify_data.len() < bootloader_data.len() {
        return Err(CanaryError::Internal(format!(
            "Verification failed: read back {} bytes, expected {}",
            verify_data.len(),
            bootloader_data.len()
        )));
    }
    if verify_data[..bootloader_data.len()] != *bootloader_data {
        return Err(CanaryError::Internal(
            "Verification failed: read-back data does not match written data. \
             DO NOT power-cycle the ECU — retry the write operation."
                .into(),
        ));
    }

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Verifying,
            current_step: 1,
            total_steps: 1,
            message: Some("Bootloader verified successfully.".into()),
        });
    }

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Complete,
            current_step: total_blocks as u32,
            total_steps: total_blocks as u32,
            message: Some("Bootloader write complete.".into()),
        });
    }

    Ok(())
}

/// Validate the bootloader integrity by reading it and computing its CRC-32.
///
/// Returns the CRC-32 of the bootloader data.
pub async fn validate_bootloader<T: Transport>(
    uds: &apex_uds::UdsClient<T>,
    ecu_id: &EcuId,
    progress: Option<&dyn ProgressCallback>,
) -> Result<u32, CanaryError> {
    let data = read_bootloader(uds, ecu_id, progress).await?;
    Ok(apex_tune_format::crc32(&data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootloader_phase_display() {
        assert_eq!(
            format!("{}", BootloaderPhase::Reading),
            "Reading bootloader"
        );
        assert_eq!(
            format!("{}", BootloaderPhase::Writing),
            "Writing bootloader"
        );
        assert_eq!(
            format!("{}", BootloaderPhase::Complete),
            "Bootloader operation complete"
        );
    }

    #[test]
    fn patch_result_serde() {
        let results = [
            PatchResult::Success,
            PatchResult::AlreadyPatched,
            PatchResult::Failed {
                reason: "test error".into(),
            },
        ];
        for r in &results {
            let json = serde_json::to_string(r).expect("serialize");
            let decoded: PatchResult = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, r);
        }
    }

    #[test]
    fn bootloader_phase_serde() {
        let phases = [
            BootloaderPhase::Reading,
            BootloaderPhase::Validating,
            BootloaderPhase::Patching,
            BootloaderPhase::Writing,
            BootloaderPhase::Copying,
            BootloaderPhase::Complete,
        ];
        for p in &phases {
            let json = serde_json::to_string(p).expect("serialize");
            let decoded: BootloaderPhase = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, p);
        }
    }

    #[test]
    fn obd_unlock_status_serde() {
        let statuses = [
            OBDUnlockStatus::Virgin,
            OBDUnlockStatus::Unlocked,
            OBDUnlockStatus::NeedsRecovery,
            OBDUnlockStatus::Unknown,
        ];
        for s in &statuses {
            let json = serde_json::to_string(s).expect("serialize");
            let decoded: OBDUnlockStatus = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, s);
        }
    }

    #[test]
    fn check_unlock_status_returns_unknown_for_empty() {
        assert_eq!(check_unlock_status(&[]), OBDUnlockStatus::Unknown);
    }

    #[test]
    fn check_unlock_status_returns_unknown_for_small_data() {
        assert_eq!(check_unlock_status(&[0u8; 100]), OBDUnlockStatus::Unknown);
    }

    #[test]
    fn detect_mhd_plus_at_0x1f0() {
        let mut data = vec![0x00u8; 0x1000];
        data[0x1F0..0x1F4].copy_from_slice(b"MHD+");
        data[0x1F4..0x1F7].copy_from_slice(b"2.1");
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::Unlocked);
        assert_eq!(
            result.tool,
            Some(UnlockTool::MhdPlus { version: "2.1".into() })
        );
    }

    #[test]
    fn detect_mhd_basic_at_0x1f0() {
        let mut data = vec![0x00u8; 0x1000];
        data[0x1F0..0x1F4].copy_from_slice(b"MHD\x00");
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::Unlocked);
        assert_eq!(result.tool, Some(UnlockTool::MhdBasic));
    }

    #[test]
    fn detect_bm3_at_0x1e0() {
        let mut data = vec![0x00u8; 0x1000];
        data[0x1E0..0x1E4].copy_from_slice(b"BM3\x00");
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::Unlocked);
        assert_eq!(result.tool, Some(UnlockTool::Bm3));
    }

    #[test]
    fn detect_1769_at_0x100() {
        let mut data = vec![0x00u8; 0x1000];
        data[0x100..0x104].copy_from_slice(b"1769");
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::Unlocked);
        assert_eq!(result.tool, Some(UnlockTool::Unlock1769));
    }

    #[test]
    fn detect_rsa_patch_without_marker() {
        let mut data = vec![0x00u8; 0x6000];
        // Place stock-like preamble at 0x000 so it's not "virgin"
        data[0x000..0x004].copy_from_slice(&[0x50, 0x00, 0x00, 0x02]);
        // Place the full 10-byte NOP'd RSA context at ~0x4922 (realistic offset)
        data[0x4922..0x4922 + RSA_PATCHED_CONTEXT.len()]
            .copy_from_slice(RSA_PATCHED_CONTEXT);
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::Unlocked);
        assert_eq!(result.tool, Some(UnlockTool::ThirdParty));
        assert!(result.description.contains("RSA"));
    }

    #[test]
    fn stock_rsa_not_detected_as_unlocked() {
        let mut data = vec![0x00u8; 0x6000];
        data[0x000..0x004].copy_from_slice(&[0x50, 0x00, 0x00, 0x02]);
        // Place the full 10-byte stock RSA context
        data[0x4922..0x4922 + RSA_STOCK_CONTEXT.len()]
            .copy_from_slice(RSA_STOCK_CONTEXT);
        let result = detect_unlock(&data);
        assert_ne!(result.status, OBDUnlockStatus::Unlocked);
    }

    #[test]
    fn rsa_partial_pattern_no_false_positive() {
        let mut data = vec![0x00u8; 0x6000];
        data[0x000..0x004].copy_from_slice(&[0x50, 0x00, 0x00, 0x02]);
        // Place only the old 6-byte suffix WITHOUT the da0ee9ff preamble.
        // This must NOT trigger unlock detection with the full-context pattern.
        data[0x4922..0x4928].copy_from_slice(&[0x00, 0x26, 0x00, 0x00, 0x00, 0x00]);
        let result = detect_unlock(&data);
        assert_ne!(result.status, OBDUnlockStatus::Unlocked);
    }

    #[test]
    fn detect_marker_at_non_standard_offset() {
        let mut data = vec![0x00u8; 0x1000];
        // Place BM3 marker at a non-standard 16-byte-aligned offset.
        data[0x500..0x504].copy_from_slice(b"BM3\x00");
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::Unlocked);
        assert_eq!(result.tool, Some(UnlockTool::Bm3));
    }

    #[test]
    fn detect_erased_flash() {
        let data = vec![0xFFu8; 0x1000];
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::NeedsRecovery);
        assert_eq!(result.tool, None);
    }

    #[test]
    fn detect_virgin_ecu() {
        let data = vec![0x00u8; 0x1000];
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::Virgin);
        assert_eq!(result.tool, None);
    }

    #[test]
    fn detect_unknown_pattern() {
        let mut data = vec![0x00u8; 0x1000];
        data[0x1F0..0x1F4].copy_from_slice(b"XYZW");
        let result = detect_unlock(&data);
        assert_eq!(result.status, OBDUnlockStatus::Unknown);
        assert_eq!(result.tool, None);
    }

    #[test]
    fn check_unlock_status_backwards_compat() {
        let mut data = vec![0x00u8; 0x1000];
        data[0x1F0..0x1F4].copy_from_slice(b"MHD+");
        assert_eq!(check_unlock_status(&data), OBDUnlockStatus::Unlocked);

        let data2 = vec![0x00u8; 0x1000];
        assert_eq!(check_unlock_status(&data2), OBDUnlockStatus::Virgin);
    }

    #[test]
    fn unlock_tool_display() {
        assert_eq!(format!("{}", UnlockTool::MhdBasic), "MHD (basic)");
        assert_eq!(
            format!("{}", UnlockTool::MhdPlus { version: "3.0".into() }),
            "MHD+ v3.0"
        );
        assert_eq!(format!("{}", UnlockTool::Bm3), "bootmod3");
        assert_eq!(format!("{}", UnlockTool::Unlock1769), "1769");
    }

    #[test]
    fn unlock_detection_serde() {
        let det = UnlockDetection {
            status: OBDUnlockStatus::Unlocked,
            tool: Some(UnlockTool::MhdPlus { version: "2.0".into() }),
            description: "test".into(),
        };
        let json = serde_json::to_string(&det).expect("serialize");
        let decoded: UnlockDetection = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(det, decoded);
    }

    #[test]
    fn full_assessment_btld_only() {
        let result = full_unlock_assessment("BTLD-000.001.030", None, None);
        assert_eq!(result.security_wave, apex_common::SecurityWave::Wave1);
        assert_eq!(result.status, OBDUnlockStatus::Unknown);
        assert!(result.binary_detection.is_none());
        assert!(result.summary.contains("Wave 1"));
    }

    #[test]
    fn full_assessment_with_binary_mhd_plus() {
        let mut data = vec![0x00u8; 0x6000];
        data[0x1F0..0x1F4].copy_from_slice(b"MHD+");
        data[0x1F4..0x1F7].copy_from_slice(b"2.1");
        let result = full_unlock_assessment("BTLD-001.007.001", Some(&data), None);
        assert_eq!(result.status, OBDUnlockStatus::Unlocked);
        assert_eq!(result.tool, Some(UnlockTool::MhdPlus { version: "2.1".into() }));
        assert_eq!(result.security_wave, apex_common::SecurityWave::Wave1);
    }

    #[test]
    fn full_assessment_wave3_with_boot_ctrl() {
        let mut data = vec![0x00u8; 0x1000];
        data[0x1F0..0x1F4].copy_from_slice(b"MHD+");
        data[0x1F4..0x1F7].copy_from_slice(b"3.0");
        let result = full_unlock_assessment(
            "BTLD-000.001.030",
            Some(&data),
            Some("v03.00.81"),
        );
        assert_eq!(result.status, OBDUnlockStatus::Unlocked);
        assert_eq!(result.security_wave, apex_common::SecurityWave::Wave3);
    }

    #[test]
    fn full_assessment_uncertain_btld() {
        let result = full_unlock_assessment("BTLD-099.099.099", None, None);
        assert!(result.btld_info.classification_uncertain);
        assert!(result.summary.contains("estimated"));
    }

}
