//! KWP2000 protocol support for N54 (MSD80/MSD81) ECUs.
//!
//! N54 ECUs use KWP2000-on-CAN (ISO 14230) rather than UDS (ISO 14229).
//! The wire format is similar but session management, security access,
//! and transfer services use different service IDs and sub-functions.
//!
//! # Status
//!
//! This module provides type definitions and protocol constants.
//! The actual KWP2000 client implementation is not yet complete.
//! See ROADMAP.md for timeline.

/// KWP2000 service IDs (ISO 14230).
pub mod services {
    /// Start a diagnostic session (0x10).
    pub const START_DIAGNOSTIC_SESSION: u8 = 0x10;
    /// Reset the ECU (0x11).
    pub const ECU_RESET: u8 = 0x11;
    /// Security access seed/key exchange (0x27).
    pub const SECURITY_ACCESS: u8 = 0x27;
    /// Request download (write to ECU flash) (0x34).
    pub const REQUEST_DOWNLOAD: u8 = 0x34;
    /// Transfer a data block (0x36).
    pub const TRANSFER_DATA: u8 = 0x36;
    /// Signal end of transfer (0x37).
    pub const REQUEST_TRANSFER_EXIT: u8 = 0x37;
    /// Read data by local identifier (0x21).
    pub const READ_DATA_BY_LOCAL_ID: u8 = 0x21;
    /// Read data by common identifier (0x22).
    pub const READ_DATA_BY_COMMON_ID: u8 = 0x22;
    /// Write data by local identifier (0x3B).
    pub const WRITE_DATA_BY_LOCAL_ID: u8 = 0x3B;
    /// Tester present keepalive (0x3E).
    pub const TESTER_PRESENT: u8 = 0x3E;
    /// Clear stored DTCs (0x14).
    pub const CLEAR_DTC: u8 = 0x14;
    /// Read DTC information (0x18).
    pub const READ_DTC: u8 = 0x18;
    /// Read ECU identification block (0x1A).
    pub const READ_ECU_IDENTIFICATION: u8 = 0x1A;
    /// Read memory by address (0x23).
    pub const READ_MEMORY_BY_ADDRESS: u8 = 0x23;
    /// Write memory by address (0x3D).
    pub const WRITE_MEMORY_BY_ADDRESS: u8 = 0x3D;
    /// Start a routine by local ID (0x31).
    pub const START_ROUTINE_BY_LOCAL_ID: u8 = 0x31;
    /// Stop a routine by local ID (0x32).
    pub const STOP_ROUTINE_BY_LOCAL_ID: u8 = 0x32;
    /// Request results of a previously started routine (0x33).
    pub const REQUEST_ROUTINE_RESULTS: u8 = 0x33;
}

/// KWP2000 diagnostic session types for MSD80/MSD81.
///
/// Unlike UDS where session sub-functions start at 0x01, KWP2000
/// diagnostic sessions use high-byte sub-functions (0x81+).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kwp2000Session {
    /// Standard diagnostic session (0x81).
    Standard,
    /// Flash programming session (0x85).
    Programming,
    /// Extended session for data reading (0x89).
    Extended,
    /// Development session — bench use only (0x86).
    Development,
}

impl Kwp2000Session {
    /// Return the KWP2000 sub-function byte for `StartDiagnosticSession`.
    pub fn sub_function(&self) -> u8 {
        match self {
            Self::Standard => 0x81,
            Self::Programming => 0x85,
            Self::Extended => 0x89,
            Self::Development => 0x86,
        }
    }
}

impl std::fmt::Display for Kwp2000Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Standard => write!(f, "Standard (0x81)"),
            Self::Programming => write!(f, "Programming (0x85)"),
            Self::Extended => write!(f, "Extended (0x89)"),
            Self::Development => write!(f, "Development (0x86)"),
        }
    }
}

/// KWP2000 negative response codes (ISO 14230).
///
/// Many codes overlap with UDS NRCs but the numbering diverges for
/// protocol-specific conditions.
pub mod nrc {
    /// General reject — ECU refuses without further detail.
    pub const GENERAL_REJECT: u8 = 0x10;
    /// Requested service is not implemented on this ECU.
    pub const SERVICE_NOT_SUPPORTED: u8 = 0x11;
    /// Requested sub-function is not implemented.
    pub const SUB_FUNCTION_NOT_SUPPORTED: u8 = 0x12;
    /// ECU is busy; tester should retry after a short delay.
    pub const BUSY_REPEAT_REQUEST: u8 = 0x21;
    /// Preconditions for the service are not met.
    pub const CONDITIONS_NOT_CORRECT: u8 = 0x22;
    /// Parameter value is outside the ECU's accepted range.
    pub const REQUEST_OUT_OF_RANGE: u8 = 0x31;
    /// Security access has not been granted for this service.
    pub const SECURITY_ACCESS_DENIED: u8 = 0x33;
    /// Key sent for security access does not match expected value.
    pub const INVALID_KEY: u8 = 0x35;
    /// Too many failed security access attempts — ECU is locked.
    pub const EXCEEDED_ATTEMPTS: u8 = 0x36;
    /// ECU accepted the request but needs more processing time.
    pub const RESPONSE_PENDING: u8 = 0x78;
    /// Upload/download request was rejected by the bootloader.
    pub const UPLOAD_DOWNLOAD_NOT_ACCEPTED: u8 = 0x70;
}

/// MSD80/MSD81 specific constants.
///
/// These addresses and parameters are specific to the Bosch MSD80 and
/// MSD81 DMEs used in N54 (and some N52/N53) applications.
pub mod msd80 {
    /// Flash memory base address for MSD80/MSD81.
    pub const FLASH_BASE: u32 = 0x0000_0000;
    /// Calibration sector start address.
    pub const CAL_START: u32 = 0x0007_0000;
    /// Calibration sector size (typical).
    pub const CAL_SIZE: u32 = 0x0010_0000;
    /// Default security access level for MSD80/MSD81 programming.
    pub const SECURITY_LEVEL: u8 = 0x01;
}

/// Placeholder for the KWP2000 client (not yet implemented).
///
/// When implemented, this will mirror the [`UdsClient`](crate::UdsClient) API
/// but use KWP2000 service IDs and session management. The transport
/// abstraction is the same — only the protocol bytes differ.
pub struct Kwp2000Client<T> {
    _transport: T,
}

impl<T> Kwp2000Client<T> {
    /// Create a new KWP2000 client wrapping the given transport.
    ///
    /// The client is currently a stub. Calling any protocol method will
    /// require the full implementation (see ROADMAP.md).
    pub fn new(transport: T) -> Self {
        Self {
            _transport: transport,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_sub_functions() {
        assert_eq!(Kwp2000Session::Standard.sub_function(), 0x81);
        assert_eq!(Kwp2000Session::Programming.sub_function(), 0x85);
        assert_eq!(Kwp2000Session::Extended.sub_function(), 0x89);
        assert_eq!(Kwp2000Session::Development.sub_function(), 0x86);
    }

    #[test]
    fn session_display() {
        assert_eq!(format!("{}", Kwp2000Session::Standard), "Standard (0x81)");
        assert_eq!(
            format!("{}", Kwp2000Session::Programming),
            "Programming (0x85)"
        );
    }

    #[test]
    fn session_equality() {
        assert_eq!(Kwp2000Session::Standard, Kwp2000Session::Standard);
        assert_ne!(Kwp2000Session::Standard, Kwp2000Session::Programming);
    }

    #[test]
    fn service_ids_differ_from_uds_where_expected() {
        // KWP2000 uses 0x21 for ReadDataByLocalIdentifier;
        // UDS uses 0x22 for ReadDataByIdentifier. Verify the KWP2000
        // local-ID variant is correctly defined.
        assert_eq!(services::READ_DATA_BY_LOCAL_ID, 0x21);
        assert_eq!(services::READ_DATA_BY_COMMON_ID, 0x22);
    }

    #[test]
    fn nrc_response_pending_matches_uds() {
        assert_eq!(nrc::RESPONSE_PENDING, 0x78);
    }

    #[test]
    fn msd80_cal_region_is_sane() {
        assert!(msd80::CAL_START < msd80::CAL_START + msd80::CAL_SIZE);
        assert!(msd80::CAL_SIZE > 0);
    }

    #[test]
    fn kwp2000_client_can_be_constructed() {
        let client = Kwp2000Client::new(42u8);
        let _ = client;
    }
}
