//! ECU identification helpers (read standard DIDs like VIN / HW / SW).
//!
//! This is the same basic mechanism commercial tools use during "contacting ECU":
//! UDS ReadDataByIdentifier (0x22) for a small set of standard (0xF1xx) DIDs.

use apex_common::CanaryError;
use apex_transport::Transport;
use bytes::Bytes;

use crate::UdsClient;

/// Standard ECU identification strings read via UDS 0x22.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EcuIdStrings {
    /// Vehicle Identification Number (17 ASCII chars).
    pub vin: Option<String>,
    /// Currently running application software version (DID 0xF189).
    pub sw_version: Option<String>,
    /// ECU hardware version / part number (DID 0xF191).
    pub hw_version: Option<String>,
    /// BMW spare part number (DID 0xF187).
    pub spare_part_number: Option<String>,
    /// ECU software number / application SW ID (DID 0xF188).
    pub ecu_sw_number: Option<String>,
    /// Boot software identification (DID 0xF180).
    pub boot_sw_id: Option<String>,
    /// System supplier identifier (DID 0xF18A, raw bytes).
    pub system_supplier_id: Option<Vec<u8>>,
    /// Factory/delivery OEM software version (DID 0xF188).
    ///
    /// This is the application software identification — the SW version
    /// the ECU shipped with from the factory, as opposed to `sw_version`
    /// which reflects any post-factory updates.
    pub factory_sw_version: Option<String>,
}

impl EcuIdStrings {
    /// Suggested `hw_part_number` key for ROM DB lookups.
    ///
    /// Prefers `spare_part_number` (F187) when available.
    pub fn suggested_hw_part_number(&self) -> Option<&str> {
        self.spare_part_number
            .as_deref()
            .or(self.hw_version.as_deref())
    }

    /// Suggested `sw_version` key for ROM DB lookups.
    pub fn suggested_sw_version(&self) -> Option<&str> {
        self.sw_version.as_deref()
    }

    /// Parse the boot software ID (DID 0xF180) into a [`BootloaderInfo`]
    /// for security wave classification and unlock requirement detection.
    ///
    /// Returns `None` if `boot_sw_id` was not read.
    pub fn bootloader_info(&self) -> Option<apex_common::BootloaderInfo> {
        self.boot_sw_id
            .as_deref()
            .map(apex_common::identify_bootloader)
    }
}

fn is_plausible_vin(vin: &[u8]) -> bool {
    if vin.len() != 17 {
        return false;
    }
    for &b in vin {
        let c = b as char;
        let is_digit = c.is_ascii_digit();
        let is_letter = c.is_ascii_uppercase();
        if !(is_digit || is_letter) {
            return false;
        }
        // VINs exclude I, O, Q.
        if matches!(c, 'I' | 'O' | 'Q') {
            return false;
        }
    }
    true
}

fn decode_asciiish(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let s = &bytes[..end];
    if s.is_empty() {
        return None;
    }
    if s.iter()
        .all(|&b| (b as char).is_ascii_graphic() || b == b' ')
    {
        return Some(String::from_utf8_lossy(s).to_string());
    }
    None
}

fn to_string_lossy_or_hex(bytes: &[u8]) -> Option<String> {
    decode_asciiish(bytes).or_else(|| {
        if bytes.is_empty() {
            return None;
        }
        Some(format!("{:02X?}", bytes))
    })
}

async fn read_did_optional<T: Transport>(
    uds: &UdsClient<T>,
    did: u16,
) -> Result<Option<Bytes>, CanaryError> {
    match uds.read_data_by_identifier(did).await {
        Ok(b) => Ok(Some(b)),
        Err(CanaryError::UdsNegativeResponse { service, nrc, .. })
            if service == crate::data::READ_DATA_BY_ID && nrc == 0x31 =>
        {
            // requestOutOfRange -> DID not supported by this ECU/ROM.
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn parse_vin(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 17 {
        return None;
    }
    let vin = &bytes[..17];
    if !is_plausible_vin(vin) {
        return None;
    }
    Some(String::from_utf8_lossy(vin).to_string())
}

/// Read standard ID strings (VIN/HW/SW) from the currently-targeted ECU.
///
/// This assumes the transport is already pointed at the correct ECU/module
/// (e.g. correct HSFZ logical `dst` for ENET/WiFi transports).
pub async fn read_ecu_id_strings<T: Transport>(
    uds: &UdsClient<T>,
) -> Result<EcuIdStrings, CanaryError> {
    use apex_common::ecu_type::dids;

    let vin = read_did_optional(uds, dids::VIN).await?;
    let sw = read_did_optional(uds, dids::SW_VERSION).await?;
    let hw = read_did_optional(uds, dids::HW_VERSION).await?;
    let spn = read_did_optional(uds, dids::SPARE_PART_NUMBER).await?;
    let swn = read_did_optional(uds, dids::ECU_SW_NUMBER).await?;
    let boot = read_did_optional(uds, dids::BOOT_SW_ID).await?;
    let supplier = read_did_optional(uds, dids::SYSTEM_SUPPLIER_ID).await?;
    let factory_sw = read_did_optional(uds, crate::data::DID_APPLICATION_SW_ID).await?;

    Ok(EcuIdStrings {
        vin: vin.as_deref().and_then(parse_vin),
        sw_version: sw.as_deref().and_then(to_string_lossy_or_hex),
        hw_version: hw.as_deref().and_then(to_string_lossy_or_hex),
        spare_part_number: spn.as_deref().and_then(to_string_lossy_or_hex),
        ecu_sw_number: swn.as_deref().and_then(to_string_lossy_or_hex),
        boot_sw_id: boot.as_deref().and_then(to_string_lossy_or_hex),
        system_supplier_id: supplier.as_deref().map(|b| b.to_vec()),
        factory_sw_version: factory_sw.as_deref().and_then(to_string_lossy_or_hex),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use apex_test_utils::MockTransport;

    #[tokio::test]
    async fn read_ecu_id_strings_decodes_common_dids() {
        let mock = MockTransport::new();

        // VIN (payload only because UdsClient slices the DID echo)
        mock.push_ok(b"\x62\xF1\x90WBA12345678901234");
        // SW version
        mock.push_ok(b"\x62\xF1\x89R1C9J8B3BCPLX2");
        // HW version
        mock.push_ok(b"\x62\xF1\x918631711");
        // Spare part number (BMW PN)
        mock.push_ok(b"\x62\xF1\x8712148692964");
        // ECU SW number
        mock.push_ok(b"\x62\xF1\x888611_123");
        // Boot SW ID
        mock.push_ok(b"\x62\xF1\x8012345678");
        // Supplier ID (raw bytes, not ASCII)
        mock.push_ok(b"\x62\xF1\x8A\x12\x34\x56\x78");
        // Factory SW version (DID 0xF188)
        mock.push_ok(b"\x62\xF1\x88OEM_SW_V1");

        let uds = UdsClient::new(mock);
        let ids = read_ecu_id_strings(&uds).await.unwrap();

        assert_eq!(ids.vin.as_deref(), Some("WBA12345678901234"));
        assert_eq!(ids.sw_version.as_deref(), Some("R1C9J8B3BCPLX2"));
        assert_eq!(ids.hw_version.as_deref(), Some("8631711"));
        assert_eq!(ids.spare_part_number.as_deref(), Some("12148692964"));
        assert_eq!(ids.ecu_sw_number.as_deref(), Some("8611_123"));
        assert_eq!(ids.boot_sw_id.as_deref(), Some("12345678"));
        assert_eq!(ids.system_supplier_id, Some(vec![0x12, 0x34, 0x56, 0x78]));
        assert_eq!(ids.factory_sw_version.as_deref(), Some("OEM_SW_V1"));
    }

    #[tokio::test]
    async fn read_ecu_id_strings_treats_unsupported_dids_as_none() {
        let mock = MockTransport::new();

        // VIN ok.
        mock.push_ok(b"\x62\xF1\x90WBA12345678901234");
        // SW ok.
        mock.push_ok(b"\x62\xF1\x89R1C9J8B3BCPLX2");
        // HW ok.
        mock.push_ok(b"\x62\xF1\x918631711");
        // Spare part number unsupported.
        mock.push_nrc(0x22, 0x31);
        // ECU SW number unsupported.
        mock.push_nrc(0x22, 0x31);
        // Boot SW ID unsupported.
        mock.push_nrc(0x22, 0x31);
        // Supplier ID unsupported.
        mock.push_nrc(0x22, 0x31);
        // Factory SW version unsupported.
        mock.push_nrc(0x22, 0x31);

        let uds = UdsClient::new(mock);
        let ids = read_ecu_id_strings(&uds).await.unwrap();

        assert_eq!(ids.vin.as_deref(), Some("WBA12345678901234"));
        assert_eq!(ids.sw_version.as_deref(), Some("R1C9J8B3BCPLX2"));
        assert_eq!(ids.hw_version.as_deref(), Some("8631711"));
        assert_eq!(ids.spare_part_number, None);
        assert_eq!(ids.ecu_sw_number, None);
        assert_eq!(ids.boot_sw_id, None);
        assert_eq!(ids.system_supplier_id, None);
        assert_eq!(ids.factory_sw_version, None);
    }
}
