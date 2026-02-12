//! DTC (Diagnostic Trouble Code) read/clear service.
//!
//! Wraps the UDS DTC services from `apex-uds::dtc` with higher-level
//! operations: read all DTCs, clear all DTCs, and adaptations reset.

use apex_common::CanaryError;
use apex_transport::Transport;
use apex_uds::dtc::{self, Dtc};

/// Group-of-DTC value meaning "all DTCs" for clear (0x14).
const CLEAR_ALL_DTCS_GROUP: u32 = 0xFFFFFF;

/// Read all stored DTCs from the ECU.
///
/// Returns a list of DTCs with their status bytes. An empty list
/// means no faults are stored.
pub async fn read_all_dtcs<T: Transport>(
    uds: &apex_uds::UdsClient<T>,
) -> Result<Vec<Dtc>, CanaryError> {
    let resp = uds
        .read_dtc_information(dtc::DtcReportType::ByStatusMask, 0xFF)
        .await?;
    dtc::parse_read_dtc_response(&resp)
        .map_err(|e| CanaryError::Internal(format!("DTC response parse error: {:?}", e)))
}

/// Clear all stored DTCs from the ECU.
///
/// Sends ClearDiagnosticInformation (0x14) with the "all groups" parameter.
pub async fn clear_all_dtcs<T: Transport>(uds: &apex_uds::UdsClient<T>) -> Result<(), CanaryError> {
    uds.clear_diagnostic_information(CLEAR_ALL_DTCS_GROUP)
        .await?;
    Ok(())
}

/// Reset ECU adaptations (learned values).
///
/// The exact procedure varies by engine family. Typically involves
/// writing specific values via WriteDataByIdentifier (0x2E).
pub async fn reset_adaptations<T: Transport>(
    _uds: &apex_uds::UdsClient<T>,
) -> Result<(), CanaryError> {
    // TODO: Implement after UDS data write and ECU-specific procedures are known.
    Err(CanaryError::Internal(
        "Adaptations reset not yet implemented".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use apex_test_utils::MockTransport;
    use apex_uds::UdsClient;

    #[tokio::test]
    async fn read_all_dtcs_no_faults() {
        let mock = MockTransport::new();
        // ReadDTCInformation positive response: no DTCs
        mock.push_ok(&[0x59, 0x02, 0xFF]);

        let uds = UdsClient::new(mock);
        let dtcs = read_all_dtcs(&uds).await.unwrap();
        assert!(dtcs.is_empty());
    }

    #[tokio::test]
    async fn read_all_dtcs_with_faults() {
        let mock = MockTransport::new();
        // One DTC: 0x012345 with status 0x0C (confirmed + pending)
        mock.push_ok(&[0x59, 0x02, 0xFF, 0x01, 0x23, 0x45, 0x0C]);

        let uds = UdsClient::new(mock);
        let dtcs = read_all_dtcs(&uds).await.unwrap();
        assert_eq!(dtcs.len(), 1);
        assert_eq!(dtcs[0].code, 0x012345);
        assert!(dtcs[0].is_confirmed());
    }

    #[tokio::test]
    async fn clear_all_dtcs_success() {
        let mock = MockTransport::new();
        // ClearDiagnosticInformation positive response
        mock.push_ok(&[0x54]);

        let uds = UdsClient::new(mock);
        let result = clear_all_dtcs(&uds).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn reset_adaptations_not_implemented() {
        let mock = MockTransport::new();
        let uds = UdsClient::new(mock);
        let err = reset_adaptations(&uds).await.unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("not yet implemented"), "got: {msg}");
    }
}
