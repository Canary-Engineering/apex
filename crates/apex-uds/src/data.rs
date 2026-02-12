//! UDS ReadDataByIdentifier (0x22) and WriteDataByIdentifier (0x2E) services.
//!
//! Used for reading ECU identification, calibration values, live data,
//! and writing configuration parameters.

/// UDS service IDs for data read/write.
pub const READ_DATA_BY_ID: u8 = 0x22;
/// UDS service ID for writing data by identifier.
pub const WRITE_DATA_BY_ID: u8 = 0x2E;

/// Common BMW Data Identifiers (DIDs) used across ECU families.
///
/// These are 16-bit identifiers passed to ReadDataByIdentifier (0x22).
/// Engine-specific DIDs are defined in the ROM support modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommonDid {
    /// ECU hardware part number.
    HardwarePartNumber,
    /// ECU software version.
    SoftwareVersion,
    /// ECU serial number.
    SerialNumber,
    /// Vehicle Identification Number (VIN).
    Vin,
    /// Calibration / ROM identifier.
    CalibrationId,
}

impl CommonDid {
    /// Return the 16-bit DID value.
    pub fn did(&self) -> u16 {
        match self {
            // These are typical BMW DID assignments; exact values will be
            // confirmed during RE. Placeholder values for now.
            Self::HardwarePartNumber => 0xF191,
            Self::SoftwareVersion => 0xF195,
            Self::SerialNumber => 0xF18C,
            Self::Vin => 0xF190,
            Self::CalibrationId => 0xF197,
        }
    }
}
