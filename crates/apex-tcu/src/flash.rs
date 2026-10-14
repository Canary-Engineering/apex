//! TCU flash flow (skeleton).
//!
//! Reconstructs xHP's transmission flash pipeline on top of apex's existing UDS
//! client + FTDI transport. The transport and UDS layers are complete and
//! reusable; the TCU-specific middle (map edits + checksums) is gated behind
//! clear errors until the ZF TCU memory maps and checksum algorithm are
//! recovered. See `dev/xHP/XHP_FLASHTOOL_RE.md` §1 (flash flow) and §3 (gaps).

use apex_common::{CanaryError, ProgressCallback, ProgressEvent, ProgressPhase};
use apex_transport::Transport;
use apex_uds::session::DiagnosticSession;
use apex_uds::UdsClient;

use crate::checksum::{self, ChecksumKind};
use crate::features::TcuTune;
use crate::transmission::VgsModuleInfo;

/// Configuration for a TCU flash.
#[derive(Debug, Clone)]
pub struct TcuFlashConfig {
    /// Identified transmission module.
    pub vgs: VgsModuleInfo,
    /// Stock TCU base calibration this tune is applied on top of
    /// (xHP `TCU_BASE_FILE`). apex has no backend, so the caller supplies it
    /// from an owned dump.
    pub base_file: Vec<u8>,
    /// The features to apply.
    pub tune: TcuTune,
}

/// Apply a [`TcuTune`] onto a TCU base calibration, returning the edited image.
///
/// **Not yet implemented.** This is the core TCU-specific gap: it needs the
/// per-module table map (which calibration addresses each feature edits). Those
/// maps do not ship in any tool — build them from owned TCU dumps + an
/// XDF-equivalent, as apex's engine ROM DB was built. Returns a clear error.
pub fn apply_tune(_base: &[u8], tune: &TcuTune) -> Result<Vec<u8>, CanaryError> {
    if tune.is_empty() {
        return Err(CanaryError::InvalidTuneFile {
            reason: "no transmission features enabled".into(),
        });
    }
    Err(CanaryError::OptionPatchNotImplemented {
        option_name: "TCU map edits — ZF/Aisin table addresses not yet mapped \
                      (needs TCU dumps; see dev/xHP/XHP_FLASHTOOL_RE.md §3)"
            .into(),
    })
}

/// Flash a transmission tune to the EGS/VGS module.
///
/// The flow mirrors xHP: programming session → security access → apply tune →
/// recompute checksums → download/transfer → adaptation reset. Today it runs the
/// session/security-access setup (which reuse apex's verified UDS paths), then
/// stops at [`apply_tune`] with a clear error, so the skeleton is exercised
/// end-to-end without ever emitting an unsafe write.
pub async fn flash_tcu<T: Transport>(
    uds: &mut UdsClient<T>,
    config: &TcuFlashConfig,
    progress: Option<&dyn ProgressCallback>,
) -> Result<(), CanaryError> {
    report(progress, ProgressPhase::Connecting, "Entering programming session...");
    uds.enter_session(DiagnosticSession::Programming).await?;

    report(progress, ProgressPhase::Connecting, "Security access...");
    // Reuse the engine-side assume-unlocked path; EGS security level/seed
    // behaviour still needs hardware confirmation.
    uds.security_access_assume_unlocked(
        apex_uds::security_access::SecurityLevel::Programming,
        None,
    )
    .await?;

    report(progress, ProgressPhase::Writing, "Applying transmission tune...");
    let edited = apply_tune(&config.base_file, &config.tune)?;

    // The remainder is wired but unreachable until apply_tune is implemented.
    let _tcu_cs = checksum::compute(ChecksumKind::Tcu, &edited)?;
    let _coding_cs = checksum::compute(ChecksumKind::Coding, &edited)?;

    Err(CanaryError::Internal(
        "TCU flash download/transfer not yet implemented".into(),
    ))
}

fn report(progress: Option<&dyn ProgressCallback>, phase: ProgressPhase, msg: &str) {
    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase,
            current_step: 0,
            total_steps: 0,
            message: Some(msg.to_string()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transmission::VgsModuleInfo;

    fn empty_vgs() -> VgsModuleInfo {
        VgsModuleInfo {
            family: None,
            hw_number: "TEST".into(),
            sw_version: "0".into(),
            raw_ident: vec![],
        }
    }

    #[test]
    fn apply_tune_rejects_empty() {
        let err = apply_tune(&[0u8; 8], &TcuTune::default()).unwrap_err();
        assert!(err.to_string().to_lowercase().contains("no transmission features"));
    }

    #[test]
    fn apply_tune_reports_unmapped() {
        let tune = TcuTune {
            max_rpm: Some(7200),
            ..Default::default()
        };
        let err = apply_tune(&[0u8; 8], &tune).unwrap_err();
        assert!(err.to_string().contains("not yet mapped"));
    }

    #[test]
    fn config_constructs() {
        let cfg = TcuFlashConfig {
            vgs: empty_vgs(),
            base_file: vec![0u8; 16],
            tune: TcuTune::default(),
        };
        assert_eq!(cfg.base_file.len(), 16);
    }
}
