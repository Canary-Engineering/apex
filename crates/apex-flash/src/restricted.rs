//! Dangerous ECU operations: unlock/re-lock and bootloader installation.
//!
//! # Why This Module Exists
//!
//! Some commercial tools expose flows beyond "normal flashing" such as:
//!
//! - install/patch/validate bootloader
//! - unlock DME
//! - re-lock DME
//!
//! Those operations are **bootloader-adjacent** and can brick an ECU if misused.
//! For that reason, this module is:
//!
//! - compiled only when `apex-flash` feature `dangerous-unlock-ops` is enabled
//! - not used by `flash_ecu`
//! - gated at runtime by an explicit acknowledgement string
//!
//! # Safety Contract
//!
//! - Normal flashing (`flash_ecu`) must never call into this module.
//! - Callers must supply `unlock_type` explicitly (even if `UnlockType::None`).
//! - Bootloader writes require the `dangerous-bootloader-write` feature (pulled
//!   in automatically by `dangerous-unlock-ops`).

use apex_common::{
    unlock_requirement, CanaryError, EcuId, EcuType, ProgressCallback, ProgressEvent,
    ProgressPhase, UnlockType,
};
use apex_transport::Transport;
use apex_uds::security_access::SecurityLevel;
use apex_uds::{session::DiagnosticSession, UdsClient};

use crate::bootloader;

/// Runtime acknowledgement phrase required to execute dangerous operations.
///
/// This is intentionally obnoxious so it can't be triggered by accident.
pub const DANGEROUS_ACK_PHRASE: &str = "I_UNDERSTAND_THIS_CAN_BRICK_MY_ECU";

/// A dangerous ECU operation that touches the bootloader sector.
///
/// These operations are feature-gated and require explicit runtime
/// acknowledgement to execute. They are **not** part of the normal
/// flash surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DangerousOp {
    /// Install a provided bootloader image (full sector write).
    InstallBootloader,
    /// Apply an unlock by installing a patched bootloader image.
    ///
    /// Note: For bench-required ECUs (MG1/MD1), this still assumes you have
    /// the correct pre-patched bootloader image for that ECU.
    UnlockDme,
    /// Re-lock by installing a stock/unpatched bootloader image.
    RelockDme,
}

impl std::fmt::Display for DangerousOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InstallBootloader => write!(f, "InstallBootloader"),
            Self::UnlockDme => write!(f, "UnlockDme"),
            Self::RelockDme => write!(f, "RelockDme"),
        }
    }
}

/// Configuration for a dangerous bootloader-adjacent operation.
#[derive(Debug, Clone)]
pub struct DangerousConfig {
    pub ecu_id: EcuId,
    pub op: DangerousOp,
    /// The full bootloader sector image to write.
    pub bootloader_data: Vec<u8>,
    /// Caller-declared unlock state (must be provided explicitly).
    pub unlock_type: UnlockType,
    /// If true, hard reset the ECU after operation completes.
    pub reset_after: bool,
    /// If true, read back and CRC32-validate the bootloader after writing.
    pub verify_after: bool,
    /// Must equal [`DANGEROUS_ACK_PHRASE`].
    pub ack_phrase: String,
}

#[derive(Debug, Clone)]
pub struct DangerousResult {
    pub op: DangerousOp,
    /// CRC32 of the bootloader data written (what we attempted to install).
    pub intended_crc32: u32,
    /// CRC32 read back from ECU after write (only when `verify_after=true`).
    pub observed_crc32: Option<u32>,
}

fn validate_dangerous_config(config: &DangerousConfig) -> Result<(), CanaryError> {
    if config.ack_phrase != DANGEROUS_ACK_PHRASE {
        return Err(CanaryError::FlashWriteRejected {
            reason: format!(
                "dangerous op rejected: ack_phrase mismatch (must be exactly: {DANGEROUS_ACK_PHRASE})"
            ),
        });
    }

    if config.bootloader_data.is_empty() {
        return Err(CanaryError::InvalidTuneFile {
            reason: "bootloader_data is empty".into(),
        });
    }

    // Require that caller made an explicit statement about unlock state.
    // (Even UnlockType::None is an explicit statement.)
    if config.unlock_type.needs_recovery() {
        return Err(CanaryError::FlashInterrupted {
            reason: format!(
                "ECU unlock state requires recovery before dangerous operation: {}",
                config.unlock_type
            ),
        });
    }

    Ok(())
}

/// Execute a bootloader-adjacent operation.
///
/// This performs the standard setup steps (enter programming session + 0x27)
/// then writes the bootloader sector using UDS download/transfer.
///
/// **Note:** This does not (and should not) implement proprietary unlock patching.
/// The caller must supply the correct bootloader image bytes.
pub async fn run_dangerous_op<T: Transport>(
    uds: &mut UdsClient<T>,
    config: &DangerousConfig,
    progress: Option<&dyn ProgressCallback>,
) -> Result<DangerousResult, CanaryError> {
    validate_dangerous_config(config)?;

    let ecu_type = EcuType::from_engine_family(config.ecu_id.engine_family);
    let unlock_req = unlock_requirement(ecu_type);
    if unlock_req.required
        && matches!(
            unlock_req.method,
            apex_common::UnlockMethod::Bench | apex_common::UnlockMethod::BenchFull
        )
    {
        // We cannot guarantee this will work on a locked ECU. This is the same
        // class of operation that commercial tools label as "bench unlock / recovery".
        // Callers must decide when it is appropriate to attempt this.
        tracing::warn!(
            unlock_type = %config.unlock_type,
            ecu_type = %ecu_type,
            "dangerous op on bench-unlock-required ECU — caller accepted risk"
        );
    }

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Connecting,
            current_step: 0,
            total_steps: 0,
            message: Some(format!(
                "Dangerous op starting: {} (bootloader write)",
                config.op
            )),
        });
    }

    uds.enter_session(DiagnosticSession::Programming).await?;

    let key_derivation = crate::key_derivation_for(config.ecu_id.engine_family);
    uds.security_access(SecurityLevel::Programming, key_derivation.as_ref())
        .await?;

    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Erasing,
            current_step: 0,
            total_steps: 0,
            message: Some("Installing bootloader (2mins).".into()),
        });
    }

    let intended_crc32 = apex_tune_format::crc32(&config.bootloader_data);

    // Uses feature-gated bootloader write function.
    let prev_timeout = uds.timeout();
    uds.set_timeout(std::time::Duration::from_secs(180));
    let write_res =
        bootloader::write_bootloader(uds, &config.ecu_id, &config.bootloader_data, progress).await;
    uds.set_timeout(prev_timeout);
    write_res?;

    let observed_crc32 = if config.verify_after {
        Some(bootloader::validate_bootloader(uds, &config.ecu_id, progress).await?)
    } else {
        None
    };

    if let Some(obs) = observed_crc32 {
        if obs != intended_crc32 {
            return Err(CanaryError::FlashInterrupted {
                reason: format!(
                    "bootloader CRC mismatch after write: intended=0x{intended_crc32:08X}, observed=0x{obs:08X}"
                ),
            });
        }
    }

    if config.reset_after {
        if let Some(cb) = progress {
            cb.on_progress(ProgressEvent {
                phase: ProgressPhase::Resetting,
                current_step: 0,
                total_steps: 0,
                message: Some("Restarting the ECU...".into()),
            });
        }
        uds.ecu_reset(apex_uds::session::ResetType::HardReset)
            .await?;
    }

    Ok(DangerousResult {
        op: config.op,
        intended_crc32,
        observed_crc32,
    })
}
