//! ECU coding (configuration) read/write services.
//!
//! "Coding" in BMW parlance refers to the ECU's software configuration
//! parameters (not to be confused with calibration/tune data). Coding
//! controls feature activation, variant configuration, and hardware
//! adaptation.
//!
//! Operations use UDS ReadDataByIdentifier (0x22) and
//! WriteDataByIdentifier (0x2E) with coding-specific DIDs.
//!
//! From RE:
//! - `"Coding data is missing."` — Coding_Nodata
//! - `"Coding the DME."` — Active coding operation
//! - `"Coding_Start"` / `"Coding_Success"` — Status messages

use serde::{Deserialize, Serialize};

/// DID for reading ECU coding data (BMW-specific).
pub const CODING_DATA_DID: u16 = 0x3FFF;

/// DID for reading coding variant.
pub const CODING_VARIANT_DID: u16 = 0xF199;

/// ECU coding data read from the DME.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodingData {
    /// Raw coding bytes read from the ECU.
    pub raw: Vec<u8>,
    /// Whether coding data was present (vs. empty/missing).
    pub present: bool,
}

/// Status of a coding write operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodingStatus {
    /// Coding write completed successfully.
    Success,
    /// Coding data was missing — no coding to write.
    NoData,
    /// Coding write failed (reserved for ECU-side rejection handling).
    Failed,
}

impl std::fmt::Display for CodingStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Success => write!(f, "Coding success"),
            Self::NoData => write!(f, "Coding data is missing"),
            Self::Failed => write!(f, "Coding failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coding_status_display() {
        assert_eq!(format!("{}", CodingStatus::Success), "Coding success");
        assert_eq!(
            format!("{}", CodingStatus::NoData),
            "Coding data is missing"
        );
    }

    #[test]
    fn coding_data_serde() {
        let data = CodingData {
            raw: vec![0x01, 0x02, 0x03],
            present: true,
        };
        let json = serde_json::to_string(&data).expect("serialize");
        let decoded: CodingData = serde_json::from_str(&json).expect("deserialize");
        assert!(decoded.present);
        assert_eq!(decoded.raw, vec![0x01, 0x02, 0x03]);
    }

    #[test]
    fn coding_status_serde() {
        for status in [
            CodingStatus::Success,
            CodingStatus::NoData,
            CodingStatus::Failed,
        ] {
            let json = serde_json::to_string(&status).expect("serialize");
            let decoded: CodingStatus = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, status);
        }
    }
}
