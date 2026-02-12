//! ECU status codes returned during diagnostic communication.
//!
//! The ECU reports its current state as a single-byte status code.
//! These codes were discovered during reverse engineering of the flasher APK
//! (`ECU_STATUS_0x00` through `ECU_STATUS_0x10`, plus `0x80`).

use serde::{Deserialize, Serialize};

/// ECU operational status reported during diagnostic communication.
///
/// Returned by the ECU in response to status queries. The flasher app maps
/// these hex values to human-readable strings for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EcuStatus {
    /// 0x00 — ECU is idle / ready.
    Ready,
    /// 0x01 — ECU is in default session.
    DefaultSession,
    /// 0x02 — ECU is in programming session.
    ProgrammingSession,
    /// 0x03 — ECU is in extended diagnostic session.
    ExtendedSession,
    /// 0x04 — Security access granted.
    SecurityAccessGranted,
    /// 0x05 — Download (write) in progress.
    DownloadActive,
    /// 0x06 — Upload (read) in progress.
    UploadActive,
    /// 0x07 — Transfer data in progress.
    TransferActive,
    /// 0x08 — Erase in progress.
    EraseActive,
    /// 0x09 — Programming complete, pending reset.
    ProgrammingComplete,
    /// 0x0A — Verification in progress.
    Verifying,
    /// 0x0B — Verification passed.
    VerificationPassed,
    /// 0x0C — Verification failed.
    VerificationFailed,
    /// 0x0D — ECU locked (security access required).
    Locked,
    /// 0x0E — ECU in bootloader mode.
    BootloaderActive,
    /// 0x0F — ECU error / fault state.
    FaultState,
    /// 0x10 — ECU busy (general).
    Busy,
    /// 0x80 — Special status (vendor-specific).
    VendorSpecific,
    /// Unknown status code.
    Unknown(u8),
}

impl EcuStatus {
    /// Parse a status byte into an `EcuStatus`.
    pub fn from_byte(byte: u8) -> Self {
        match byte {
            0x00 => Self::Ready,
            0x01 => Self::DefaultSession,
            0x02 => Self::ProgrammingSession,
            0x03 => Self::ExtendedSession,
            0x04 => Self::SecurityAccessGranted,
            0x05 => Self::DownloadActive,
            0x06 => Self::UploadActive,
            0x07 => Self::TransferActive,
            0x08 => Self::EraseActive,
            0x09 => Self::ProgrammingComplete,
            0x0A => Self::Verifying,
            0x0B => Self::VerificationPassed,
            0x0C => Self::VerificationFailed,
            0x0D => Self::Locked,
            0x0E => Self::BootloaderActive,
            0x0F => Self::FaultState,
            0x10 => Self::Busy,
            0x80 => Self::VendorSpecific,
            other => Self::Unknown(other),
        }
    }

    /// Convert to the raw status byte.
    pub fn as_byte(self) -> u8 {
        match self {
            Self::Ready => 0x00,
            Self::DefaultSession => 0x01,
            Self::ProgrammingSession => 0x02,
            Self::ExtendedSession => 0x03,
            Self::SecurityAccessGranted => 0x04,
            Self::DownloadActive => 0x05,
            Self::UploadActive => 0x06,
            Self::TransferActive => 0x07,
            Self::EraseActive => 0x08,
            Self::ProgrammingComplete => 0x09,
            Self::Verifying => 0x0A,
            Self::VerificationPassed => 0x0B,
            Self::VerificationFailed => 0x0C,
            Self::Locked => 0x0D,
            Self::BootloaderActive => 0x0E,
            Self::FaultState => 0x0F,
            Self::Busy => 0x10,
            Self::VendorSpecific => 0x80,
            Self::Unknown(b) => b,
        }
    }

    /// Whether the ECU is in a state that allows flashing.
    pub fn is_flashable(&self) -> bool {
        matches!(self, Self::ProgrammingSession | Self::SecurityAccessGranted)
    }

    /// Whether the ECU is in an error/fault state.
    pub fn is_error(&self) -> bool {
        matches!(self, Self::VerificationFailed | Self::FaultState)
    }
}

impl std::fmt::Display for EcuStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready => write!(f, "Ready"),
            Self::DefaultSession => write!(f, "Default session"),
            Self::ProgrammingSession => write!(f, "Programming session"),
            Self::ExtendedSession => write!(f, "Extended session"),
            Self::SecurityAccessGranted => write!(f, "Security access granted"),
            Self::DownloadActive => write!(f, "Download active"),
            Self::UploadActive => write!(f, "Upload active"),
            Self::TransferActive => write!(f, "Transfer active"),
            Self::EraseActive => write!(f, "Erase active"),
            Self::ProgrammingComplete => write!(f, "Programming complete"),
            Self::Verifying => write!(f, "Verifying"),
            Self::VerificationPassed => write!(f, "Verification passed"),
            Self::VerificationFailed => write!(f, "Verification failed"),
            Self::Locked => write!(f, "Locked"),
            Self::BootloaderActive => write!(f, "Bootloader active"),
            Self::FaultState => write!(f, "Fault state"),
            Self::Busy => write!(f, "Busy"),
            Self::VendorSpecific => write!(f, "Vendor-specific (0x80)"),
            Self::Unknown(b) => write!(f, "Unknown (0x{b:02X})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_roundtrip_known() {
        let statuses = [
            EcuStatus::Ready,
            EcuStatus::ProgrammingSession,
            EcuStatus::SecurityAccessGranted,
            EcuStatus::EraseActive,
            EcuStatus::ProgrammingComplete,
            EcuStatus::VerificationFailed,
            EcuStatus::BootloaderActive,
            EcuStatus::Busy,
            EcuStatus::VendorSpecific,
        ];
        for s in &statuses {
            let byte = s.as_byte();
            let back = EcuStatus::from_byte(byte);
            assert_eq!(&back, s, "roundtrip failed for {s}");
        }
    }

    #[test]
    fn unknown_byte() {
        let s = EcuStatus::from_byte(0xFE);
        assert_eq!(s, EcuStatus::Unknown(0xFE));
        assert_eq!(s.as_byte(), 0xFE);
    }

    #[test]
    fn flashable_states() {
        assert!(EcuStatus::ProgrammingSession.is_flashable());
        assert!(EcuStatus::SecurityAccessGranted.is_flashable());
        assert!(!EcuStatus::Ready.is_flashable());
        assert!(!EcuStatus::Locked.is_flashable());
    }

    #[test]
    fn error_states() {
        assert!(EcuStatus::VerificationFailed.is_error());
        assert!(EcuStatus::FaultState.is_error());
        assert!(!EcuStatus::Ready.is_error());
    }

    #[test]
    fn display() {
        assert_eq!(format!("{}", EcuStatus::Ready), "Ready");
        assert_eq!(
            format!("{}", EcuStatus::VendorSpecific),
            "Vendor-specific (0x80)"
        );
        assert_eq!(format!("{}", EcuStatus::Unknown(0xAB)), "Unknown (0xAB)");
    }

    #[test]
    fn serde_roundtrip() {
        let statuses = [
            EcuStatus::Ready,
            EcuStatus::Busy,
            EcuStatus::VendorSpecific,
            EcuStatus::Unknown(0x42),
        ];
        for s in &statuses {
            let json = serde_json::to_string(s).expect("serialize");
            let decoded: EcuStatus = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, s);
        }
    }
}
