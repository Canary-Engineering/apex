//! DTC (Diagnostic Trouble Code) read/clear service.
//!
//! Wraps the UDS DTC services from `apex-uds::dtc` with higher-level
//! operations: read all DTCs, clear all DTCs, and adaptations reset.

use apex_common::CanaryError;
use apex_transport::Transport;
use apex_uds::dtc::{self, Dtc};
use serde::{Deserialize, Serialize};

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

/// A single DTC entry for serialization in [`DmeInfo`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DtcEntry {
    /// 3-byte DTC number (e.g. 0x012345).
    pub code: u32,
    /// DTC status byte.
    pub status: u8,
    /// Whether the DTC is currently confirmed/active.
    pub confirmed: bool,
}

impl From<Dtc> for DtcEntry {
    fn from(dtc: Dtc) -> Self {
        Self {
            code: dtc.code,
            status: dtc.status,
            confirmed: dtc.is_confirmed(),
        }
    }
}

/// Comprehensive DME information matching MHD's "Read DME Codes" screen.
///
/// Aggregates VIN, SW versions, hardware ID, battery voltage, flash counter,
/// OBD readiness, and active DTCs into a single struct for display or export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmeInfo {
    /// Vehicle Identification Number (17 chars).
    pub vin: String,
    /// Currently running software version.
    pub sw_version: String,
    /// Factory/delivery OEM software version.
    pub factory_sw_version: String,
    /// ECU hardware part number.
    pub hw_part_number: String,
    /// Battery voltage in volts.
    pub battery_voltage: f32,
    /// Number of times the ECU has been flashed.
    pub flash_counter: u16,
    /// Raw OBD-II readiness monitor bytes.
    pub obd_readiness: Vec<u8>,
    /// Number of stored DTCs.
    pub dtc_count: u16,
    /// Individual DTC entries.
    pub dtcs: Vec<DtcEntry>,
}

/// Read all diagnostic info from the ECU in one call.
///
/// Combines ECU identification, battery voltage, flash counter, OBD readiness,
/// and DTC reads into a single [`DmeInfo`] result — the data needed for
/// MHD-style "Read DME Codes" screens.
///
/// Fields that the ECU does not support are returned as empty/zero defaults
/// rather than failing the entire read.
pub async fn read_dme_info<T: Transport>(
    uds: &apex_uds::UdsClient<T>,
) -> Result<DmeInfo, CanaryError> {
    let ids = apex_uds::identify::read_ecu_id_strings(uds).await?;
    let dtcs = read_all_dtcs(uds).await.unwrap_or_default();

    let battery_voltage = uds.read_battery_voltage().await.unwrap_or(0.0);
    let flash_counter = uds.read_flash_counter().await.unwrap_or(0);
    let obd_readiness = uds
        .read_obd_readiness()
        .await
        .map(|b| b.to_vec())
        .unwrap_or_default();

    let dtc_entries: Vec<DtcEntry> = dtcs.into_iter().map(DtcEntry::from).collect();
    let dtc_count = u16::try_from(dtc_entries.len()).unwrap_or(u16::MAX);
    let hw_part_number = ids.suggested_hw_part_number().unwrap_or_default().to_owned();

    Ok(DmeInfo {
        vin: ids.vin.unwrap_or_default(),
        sw_version: ids.sw_version.unwrap_or_default(),
        factory_sw_version: ids.factory_sw_version.unwrap_or_default(),
        hw_part_number,
        battery_voltage,
        flash_counter,
        obd_readiness,
        dtc_count,
        dtcs: dtc_entries,
    })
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

    #[tokio::test]
    async fn read_dme_info_aggregates_all_fields() {
        let mock = MockTransport::new();

        // --- ECU ID reads (8 DIDs) ---
        // VIN
        mock.push_ok(b"\x62\xF1\x90WBA12345678901234");
        // SW version
        mock.push_ok(b"\x62\xF1\x89TUNE_V2");
        // HW version
        mock.push_ok(b"\x62\xF1\x918631711");
        // Spare part number
        mock.push_ok(b"\x62\xF1\x87861335302");
        // ECU SW number
        mock.push_ok(b"\x62\xF1\x888611_123");
        // Boot SW ID
        mock.push_ok(b"\x62\xF1\x80BOOT01");
        // Supplier ID
        mock.push_ok(b"\x62\xF1\x8A\x01\x02");
        // Factory SW version (DID 0xF188)
        mock.push_ok(b"\x62\xF1\x88OEM_V1");

        // --- DTC read (no faults) ---
        mock.push_ok(&[0x59, 0x02, 0xFF]);

        // --- Battery voltage: 0x007C = 124 → 12.4 V ---
        mock.push_ok(&[0x62, 0xDD, 0x5C, 0x00, 0x7C]);

        // --- Flash counter: 0x0003 = 3 ---
        mock.push_ok(&[0x62, 0x25, 0x04, 0x00, 0x03]);

        // --- OBD readiness ---
        mock.push_ok(&[0x62, 0xF4, 0x0B, 0xFF, 0x00]);

        let uds = UdsClient::new(mock);
        let info = read_dme_info(&uds).await.unwrap();

        assert_eq!(info.vin, "WBA12345678901234");
        assert_eq!(info.sw_version, "TUNE_V2");
        assert_eq!(info.factory_sw_version, "OEM_V1");
        assert_eq!(info.hw_part_number, "861335302");
        assert!((info.battery_voltage - 12.4).abs() < 0.01);
        assert_eq!(info.flash_counter, 3);
        assert_eq!(info.obd_readiness, vec![0xFF, 0x00]);
        assert_eq!(info.dtc_count, 0);
        assert!(info.dtcs.is_empty());
    }

    #[test]
    fn dme_info_serde_roundtrip() {
        let info = DmeInfo {
            vin: "WBA12345678901234".to_string(),
            sw_version: "V2.0".to_string(),
            factory_sw_version: "V1.0".to_string(),
            hw_part_number: "8631711".to_string(),
            battery_voltage: 12.4,
            flash_counter: 5,
            obd_readiness: vec![0xFF, 0x00],
            dtc_count: 1,
            dtcs: vec![DtcEntry {
                code: 0x012345,
                status: 0x0C,
                confirmed: true,
            }],
        };
        let json = serde_json::to_string(&info).unwrap();
        let decoded: DmeInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.vin, info.vin);
        assert_eq!(decoded.flash_counter, info.flash_counter);
        assert_eq!(decoded.dtc_count, info.dtc_count);
        assert_eq!(decoded.dtcs.len(), 1);
        assert_eq!(decoded.dtcs[0].code, 0x012345);
        assert!(decoded.dtcs[0].confirmed);
    }

    #[test]
    fn dtc_entry_from_dtc() {
        let dtc = Dtc {
            code: 0xABCDEF,
            status: 0x0C,
        };
        let entry = DtcEntry::from(dtc);
        assert_eq!(entry.code, 0xABCDEF);
        assert_eq!(entry.status, 0x0C);
        assert!(entry.confirmed);
    }
}
