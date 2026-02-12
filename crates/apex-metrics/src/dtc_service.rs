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
/// Resets all or selected adaptations based on the provided configuration.
/// Each adaptation type is reset individually via UDS WriteDataByIdentifier
/// (0x2E) with the appropriate DID and reset value.
///
/// From RE — 12 adaptation categories:
/// Idle, Intake, KnockReg, Lambdareg, Lambdasensors, Loadctrl,
/// Throttle, Batterychange, LTFT, Octane, Rail, VANOS.
pub async fn reset_adaptations<T: Transport>(
    uds: &apex_uds::UdsClient<T>,
    config: &apex_common::AdaptationResetConfig,
) -> Result<apex_common::AdaptationResetResult, CanaryError> {
    use apex_common::AdaptationType;

    let types_to_reset = if config.reset_all {
        AdaptationType::ALL.to_vec()
    } else {
        config.types.clone()
    };

    let mut reset = Vec::new();
    let mut failed = Vec::new();

    for adaptation in &types_to_reset {
        let did = adaptation_did(*adaptation);
        // Write a zero/reset value to the adaptation DID.
        // The exact reset payload varies by ECU; for now we write 4 zero bytes
        // as a generic reset command. ROM-specific payloads should be looked
        // up from a database in a production implementation.
        match uds
            .write_data_by_identifier(did, &[0x00, 0x00, 0x00, 0x00])
            .await
        {
            Ok(()) => reset.push(*adaptation),
            Err(e) => failed.push((*adaptation, e.to_string())),
        }
    }

    Ok(apex_common::AdaptationResetResult { reset, failed })
}

/// Map an adaptation type to its UDS DID.
///
/// These DIDs are placeholders — actual values are ECU/ROM-specific
/// and will be populated from the ROM database.
fn adaptation_did(adaptation: apex_common::AdaptationType) -> u16 {
    use apex_common::AdaptationType;
    match adaptation {
        AdaptationType::Idle => 0x1000,
        AdaptationType::Intake => 0x1001,
        AdaptationType::KnockRegulation => 0x1002,
        AdaptationType::LambdaRegulation => 0x1003,
        AdaptationType::LambdaSensors => 0x1004,
        AdaptationType::LoadControl => 0x1005,
        AdaptationType::Throttle => 0x1006,
        AdaptationType::BatteryChange => 0x1007,
        AdaptationType::LongTermFuelTrim => 0x1008,
        AdaptationType::Octane => 0x1009,
        AdaptationType::RailPressure => 0x100A,
        AdaptationType::Vanos => 0x100B,
    }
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
    async fn reset_adaptations_all() {
        let mock = MockTransport::new();
        // 12 adaptations × 1 write response each
        for _ in 0..12 {
            mock.push_ok(&[0x6E, 0x10, 0x00]); // WriteDataByIdentifier positive response
        }

        let uds = UdsClient::new(mock);
        let config = apex_common::AdaptationResetConfig::default();
        let result = reset_adaptations(&uds, &config).await.unwrap();
        assert_eq!(result.reset.len(), 12);
        assert!(result.failed.is_empty());
    }

    #[tokio::test]
    async fn reset_adaptations_partial_failure() {
        let mock = MockTransport::new();
        // First 6 succeed, next 6 fail with NRC
        for _ in 0..6 {
            mock.push_ok(&[0x6E, 0x10, 0x00]);
        }
        for _ in 0..6 {
            mock.push_nrc(0x2E, 0x31); // requestOutOfRange
        }

        let uds = UdsClient::new(mock);
        let config = apex_common::AdaptationResetConfig::default();
        let result = reset_adaptations(&uds, &config).await.unwrap();
        assert_eq!(result.reset.len(), 6);
        assert_eq!(result.failed.len(), 6);
    }
}
