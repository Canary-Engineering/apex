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

/// Battery voltage (BMW DID).
///
/// Response is 2 bytes big-endian; multiply raw value by 0.1 to get volts.
pub const DID_BATTERY_VOLTAGE: u16 = 0xDD5C;

/// ECU programming counter / flash counter (BMW DID).
///
/// Response is 2 bytes big-endian representing the number of times
/// the ECU has been reprogrammed.
pub const DID_PROGRAMMING_COUNTER: u16 = 0x2504;

/// Application Software Identification — factory/delivery SW version (ISO 14229).
///
/// Returns the OEM software version the ECU shipped with, as opposed to
/// the currently running version (DID 0xF189).
pub const DID_APPLICATION_SW_ID: u16 = 0xF188;

/// OBD-II readiness monitor status (BMW DID).
///
/// Returns raw readiness bytes indicating which emission monitors
/// have completed their self-tests.
pub const DID_OBD_READINESS: u16 = 0xF40B;
