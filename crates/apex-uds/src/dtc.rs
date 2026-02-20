//! UDS Diagnostic Trouble Code (DTC) services.
//!
//! - **ReadDTCInformation (0x19)** — read stored/active DTCs from the ECU.
//! - **ClearDiagnosticInformation (0x14)** — clear stored DTCs.

/// UDS service ID: ReadDTCInformation.
pub const READ_DTC_INFO: u8 = 0x19;

/// UDS service ID: ClearDiagnosticInformation.
pub const CLEAR_DTC: u8 = 0x14;

/// A single Diagnostic Trouble Code read from the ECU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dtc {
    /// 3-byte DTC number (e.g., 0x012345).
    pub code: u32,
    /// DTC status byte (bits indicate confirmed, pending, etc.).
    pub status: u8,
}

impl Dtc {
    /// Whether this DTC is currently confirmed/active.
    pub fn is_confirmed(&self) -> bool {
        // Bit 3 of the status byte = confirmedDTC
        self.status & 0x08 != 0
    }

    /// Whether this DTC is pending (intermittent).
    pub fn is_pending(&self) -> bool {
        // Bit 2 = pendingDTC
        self.status & 0x04 != 0
    }
}

/// Sub-functions for ReadDTCInformation (0x19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DtcReportType {
    /// Report number of DTCs by status mask.
    NumberByStatusMask,
    /// Report DTCs by status mask (returns list of DTCs).
    ByStatusMask,
    /// Report supported DTCs.
    SupportedDtcs,
}

impl DtcReportType {
    /// Return the UDS sub-function byte.
    pub fn sub_function(&self) -> u8 {
        match self {
            Self::NumberByStatusMask => 0x01,
            Self::ByStatusMask => 0x02,
            Self::SupportedDtcs => 0x0A,
        }
    }
}

/// Error when parsing a ReadDTCInformation response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseDtcError {
    /// Response payload too short.
    ResponseTooShort,
    /// Unexpected response format (wrong SID/sub or record length).
    InvalidFormat,
}

impl std::fmt::Display for ParseDtcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ResponseTooShort => write!(f, "DTC response payload too short"),
            Self::InvalidFormat => write!(f, "unexpected DTC response format"),
        }
    }
}

impl std::error::Error for ParseDtcError {}

/// Parse ReadDTCInformation (0x19 0x02) response into a list of DTCs.
///
/// Response format: `0x59 0x02 <statusAvailabilityMask> <DTC1_high, DTC1_mid, DTC1_low, status1> ...`
/// Each DTC record is 4 bytes (3-byte DTC number + 1 status byte).
pub fn parse_read_dtc_response(response: &[u8]) -> Result<Vec<Dtc>, ParseDtcError> {
    if response.len() < 3 {
        return Err(ParseDtcError::ResponseTooShort);
    }
    if response[0] != 0x59 || response[1] != 0x02 {
        return Err(ParseDtcError::InvalidFormat);
    }
    let data = &response[3..]; // after echo and availability mask
    if data.len() % 4 != 0 {
        return Err(ParseDtcError::InvalidFormat);
    }
    let mut dtcs = Vec::with_capacity(data.len() / 4);
    for chunk in data.chunks_exact(4) {
        let code = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        let status = chunk[3];
        dtcs.push(Dtc { code, status });
    }
    Ok(dtcs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dtc_status_flags() {
        let dtc = Dtc {
            code: 0x012345,
            status: 0x0C, // confirmed + pending
        };
        assert!(dtc.is_confirmed());
        assert!(dtc.is_pending());

        let dtc2 = Dtc {
            code: 0x067890,
            status: 0x00,
        };
        assert!(!dtc2.is_confirmed());
        assert!(!dtc2.is_pending());
    }

    #[test]
    fn parse_read_dtc_response_empty() {
        let resp = [0x59, 0x02, 0xFF]; // no DTCs
        let dtcs = parse_read_dtc_response(&resp).unwrap();
        assert!(dtcs.is_empty());
    }

    #[test]
    fn parse_read_dtc_response_one_dtc() {
        let resp = [
            0x59, 0x02, 0xFF, // echo + availability
            0x01, 0x23, 0x45, 0x0C, // DTC 0x012345, status 0x0C
        ];
        let dtcs = parse_read_dtc_response(&resp).unwrap();
        assert_eq!(dtcs.len(), 1);
        assert_eq!(dtcs[0].code, 0x012345);
        assert_eq!(dtcs[0].status, 0x0C);
    }
}
