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

/// Bootloader operation type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootloaderOp {
    /// Read the bootloader sector (non-destructive).
    Read,
    /// Write the bootloader sector (DANGEROUS — bench only).
    Write,
    /// Verify bootloader CRC integrity.
    Verify,
}

/// Known MHD+ unlock patch signature bytes.
///
/// From RE: CheckUnlock_detectedMHDplus — "with MHD+ v {0} detected."
/// The patch writes a recognizable marker at a fixed offset within the
/// bootloader sector to indicate the ECU has been OBD-unlocked.
const MHD_PLUS_UNLOCK_MARKER: &[u8] = b"MHD+";

/// Offset within the bootloader sector where the unlock marker is written.
/// This is platform-specific; the value here is for MG1CS003 (B58 Gen1).
const UNLOCK_MARKER_OFFSET: usize = 0x1F0;

/// Known BM3 unlock signature prefix (from RE: "bootmod3 OBD Agent").
const BM3_UNLOCK_MARKER: &[u8] = b"BM3\x00";

/// Check if the ECU's OBD unlock status allows flash.
///
/// Inspects the bootloader data for known unlock patch signatures from
/// MHD and bootmod3 reverse engineering.
///
/// Detection order:
/// 1. MHD+ unlock marker at known offset
/// 2. BM3 unlock marker at known offset
/// 3. Corrupted (all 0xFF) bootloader — needs recovery
/// 4. Virgin (all zeros at marker region) — never unlocked
/// 5. Unknown — unrecognized pattern
pub fn check_unlock_status(bootloader_data: &[u8]) -> OBDUnlockStatus {
    if bootloader_data.len() < UNLOCK_MARKER_OFFSET + 8 {
        return OBDUnlockStatus::Unknown;
    }

    let marker_region = &bootloader_data[UNLOCK_MARKER_OFFSET..UNLOCK_MARKER_OFFSET + 8];

    if marker_region.starts_with(MHD_PLUS_UNLOCK_MARKER) {
        return OBDUnlockStatus::Unlocked;
    }

    if marker_region.starts_with(BM3_UNLOCK_MARKER) {
        return OBDUnlockStatus::Unlocked;
    }

    // Corrupted bootloader: marker region is all 0xFF (erased flash).
    if marker_region.iter().all(|&b| b == 0xFF) {
        return OBDUnlockStatus::NeedsRecovery;
    }

    // Virgin ECU: marker region is all zeros (never written).
    if marker_region.iter().all(|&b| b == 0x00) {
        return OBDUnlockStatus::Virgin;
    }

    OBDUnlockStatus::Unknown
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

    let uds_addr = PFLASH_BASE + bl.start;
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
    let uds_addr = PFLASH_BASE + bl.start;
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
    fn check_unlock_status_detects_mhd_plus() {
        let mut data = vec![0x00u8; 0x200];
        data[UNLOCK_MARKER_OFFSET..UNLOCK_MARKER_OFFSET + 4].copy_from_slice(b"MHD+");
        assert_eq!(check_unlock_status(&data), OBDUnlockStatus::Unlocked);
    }

    #[test]
    fn check_unlock_status_detects_bm3() {
        let mut data = vec![0x00u8; 0x200];
        data[UNLOCK_MARKER_OFFSET..UNLOCK_MARKER_OFFSET + 4].copy_from_slice(b"BM3\x00");
        assert_eq!(check_unlock_status(&data), OBDUnlockStatus::Unlocked);
    }

    #[test]
    fn check_unlock_status_detects_erased_flash() {
        let mut data = vec![0x00u8; 0x200];
        data[UNLOCK_MARKER_OFFSET..UNLOCK_MARKER_OFFSET + 8].fill(0xFF);
        assert_eq!(check_unlock_status(&data), OBDUnlockStatus::NeedsRecovery);
    }

    #[test]
    fn check_unlock_status_detects_virgin() {
        let data = vec![0x00u8; 0x200];
        assert_eq!(check_unlock_status(&data), OBDUnlockStatus::Virgin);
    }

    #[test]
    fn check_unlock_status_returns_unknown_for_unrecognized() {
        let mut data = vec![0x00u8; 0x200];
        data[UNLOCK_MARKER_OFFSET..UNLOCK_MARKER_OFFSET + 4].copy_from_slice(b"XYZW");
        assert_eq!(check_unlock_status(&data), OBDUnlockStatus::Unknown);
    }

    #[test]
    fn bootloader_op_equality() {
        assert_eq!(BootloaderOp::Read, BootloaderOp::Read);
        assert_ne!(BootloaderOp::Read, BootloaderOp::Write);
        assert_ne!(BootloaderOp::Write, BootloaderOp::Verify);
    }
}
