//! UDS Diagnostic Session Control (0x10), ECU Reset (0x11), and
//! TesterPresent (0x3E) services.

/// UDS service ID: DiagnosticSessionControl.
pub const UDS_DIAGNOSTIC_SESSION_CONTROL: u8 = 0x10;

/// UDS diagnostic session types (service 0x10 sub-functions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSession {
    /// Default session (0x01) — limited diagnostic access.
    Default,
    /// Programming session (0x02) — required for flash operations.
    Programming,
    /// Extended diagnostic session (0x03) — full read/write access.
    Extended,
}

impl DiagnosticSession {
    /// Return the UDS sub-function byte for this session type.
    pub fn sub_function(&self) -> u8 {
        match self {
            Self::Default => 0x01,
            Self::Programming => 0x02,
            Self::Extended => 0x03,
        }
    }
}

/// UDS ECU reset types (service 0x11 sub-functions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetType {
    /// Hard reset (0x01) — full ECU power cycle.
    HardReset,
    /// Key off / on reset (0x02).
    KeyOffOn,
    /// Soft reset (0x03) — application restart without power cycle.
    SoftReset,
}

impl ResetType {
    /// Return the UDS sub-function byte for this reset type.
    pub fn sub_function(&self) -> u8 {
        match self {
            Self::HardReset => 0x01,
            Self::KeyOffOn => 0x02,
            Self::SoftReset => 0x03,
        }
    }
}
