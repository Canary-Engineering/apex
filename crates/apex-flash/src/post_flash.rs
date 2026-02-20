//! Post-flash sequence matching MHD behavior.
//!
//! After a successful flash transfer, MHD performs:
//! 1. Switch ECU back to default diagnostic session
//! 2. Clear all DTCs
//! 3. Restore previously saved ECU coding data
//!
//! The ECU reset is handled separately by the caller (flash_ecu already
//! does this via `config.reset_after_flash`).

use apex_common::{CanaryError, ProgressCallback, ProgressEvent, ProgressPhase};
use apex_transport::Transport;
use apex_uds::coding;
use apex_uds::session::DiagnosticSession;
use apex_uds::UdsClient;

/// Execute the post-flash sequence.
///
/// After a successful flash transfer, this function:
/// 1. Switches the ECU back to the default diagnostic session
/// 2. Clears all DTCs (group 0xFFFFFF)
/// 3. Restores previously saved ECU coding data (if provided)
///
/// Returns a list of informational messages about what was performed.
/// The ECU reset is NOT done here — the caller handles that separately.
pub async fn post_flash_sequence<T: Transport>(
    uds: &mut UdsClient<T>,
    saved_coding: Option<&coding::CodingData>,
    progress: Option<&dyn ProgressCallback>,
) -> Result<Vec<String>, CanaryError> {
    let mut messages = Vec::new();

    emit(progress, "Returning to default session...");
    uds.enter_session(DiagnosticSession::Default).await?;
    messages.push("Switched to default diagnostic session".into());

    emit(progress, "Clearing DTCs...");
    uds.clear_diagnostic_information(0xFFFFFF).await?;
    messages.push("Cleared all DTCs".into());

    if let Some(coding_data) = saved_coding {
        if coding_data.present && !coding_data.raw.is_empty() {
            emit(progress, "Restoring ECU coding...");
            let status = uds.write_coding(&coding_data.raw).await?;
            messages.push(format!("Coding restore: {status}"));
        } else {
            messages.push("Coding restore skipped: no coding data was present".into());
        }
    }

    Ok(messages)
}

/// Read a simple DID to confirm the adapter and ECU are communicating.
///
/// Attempts to read the active diagnostic session DID (0xF186). If the
/// ECU responds, the connection is healthy. Any UDS or transport error
/// is propagated to the caller.
pub async fn verify_connection<T: Transport>(
    uds: &mut UdsClient<T>,
) -> Result<(), CanaryError> {
    uds.read_data_by_identifier(0xF186).await?;
    Ok(())
}

fn emit(progress: Option<&dyn ProgressCallback>, message: &str) {
    if let Some(cb) = progress {
        cb.on_progress(ProgressEvent {
            phase: ProgressPhase::Connecting,
            current_step: 0,
            total_steps: 0,
            message: Some(message.into()),
        });
    }
}
