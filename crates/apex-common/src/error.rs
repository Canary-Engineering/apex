//! Common error types shared across all Canary Apex crates.
//!
//! Each crate may define its own more specific error types, but all
//! can be converted into [`CanaryError`] for unified error handling
//! at the FFI boundary or in application code.

use thiserror::Error;

/// Top-level error type for the Canary Apex toolkit.
///
/// Every failure mode produces a distinct variant so that callers (including
/// the mobile app) can display actionable guidance to the user.
#[derive(Debug, Error)]
pub enum CanaryError {
    // -- Transport errors --
    /// Failed to discover any adapter on the network or USB bus.
    #[error("no adapter found: {reason}")]
    AdapterNotFound { reason: String },

    /// Connection to the adapter was lost during an operation.
    #[error("adapter connection lost: {reason}")]
    ConnectionLost { reason: String },

    /// The adapter did not respond within the expected timeout.
    #[error("adapter timeout after {timeout_ms}ms")]
    Timeout { timeout_ms: u64 },

    // -- UDS / protocol errors --
    /// The ECU returned a UDS negative response.
    #[error("UDS negative response: service 0x{service:02X}, NRC 0x{nrc:02X} ({description})")]
    UdsNegativeResponse {
        service: u8,
        nrc: u8,
        description: String,
    },

    /// Security access was denied by the ECU (wrong key, locked out, etc.).
    #[error("security access denied: {reason}")]
    SecurityAccessDenied { reason: String },

    /// The ECU is in an unexpected diagnostic session state.
    #[error("unexpected session state: expected {expected}, got {actual}")]
    UnexpectedSession { expected: String, actual: String },

    // -- Flash errors --
    /// Checksum verification failed before or after a flash write.
    #[error("checksum mismatch: expected 0x{expected:08X}, got 0x{actual:08X}")]
    ChecksumMismatch { expected: u32, actual: u32 },

    /// The ECU rejected the flash write request.
    #[error("flash write rejected by ECU: {reason}")]
    FlashWriteRejected { reason: String },

    /// A flash operation was interrupted (partial write detected).
    #[error("flash interrupted: {reason}")]
    FlashInterrupted { reason: String },

    /// No stock backup exists for this ECU — flashing is blocked until
    /// the user creates a backup.
    #[error("no stock backup exists for ECU {ecu_id} — backup required before flashing")]
    NoBackupExists { ecu_id: String },

    // -- Tune format errors --
    /// The tune file is structurally invalid (bad magic, wrong size, etc.).
    #[error("invalid tune file: {reason}")]
    InvalidTuneFile { reason: String },

    /// The tune file targets a different engine/ROM than the connected ECU.
    #[error("tune/ECU mismatch: tune targets {tune_target}, ECU is {ecu_id}")]
    TuneEcuMismatch { tune_target: String, ecu_id: String },

    /// A flash option (burble, vmax, etc.) is not implemented for this ROM — patch data missing.
    #[error("flash option not implemented for this ROM: {option_name}")]
    OptionPatchNotImplemented { option_name: String },

    // -- ROM DB errors --
    /// The ECU HW/SW identifiers are not present in the ROM database whitelist.
    ///
    /// For high-risk operations (MG1/MD1 flashing and backups), callers should refuse
    /// to proceed unless the exact identifiers are known and mapped to a memory layout.
    #[error(
        "unknown ROM for {ecu_type}: hw_part_number='{hw_part_number}', sw_version='{sw_version}'. Add a ROM DB whitelist entry for this ECU (recommended), or set allow_unknown_rom=true (unsafe)."
    )]
    UnknownRom {
        ecu_type: String,
        hw_part_number: String,
        sw_version: String,
    },

    // -- Backup errors --
    /// Failed to read ECU memory during backup.
    #[error("backup read failed at address 0x{address:08X}: {reason}")]
    BackupReadFailed { address: u32, reason: String },

    // -- Metrics / logging errors --
    /// A requested monitoring channel is not available on this ROM.
    #[error("channel '{channel}' not available on this ROM")]
    ChannelNotAvailable { channel: String },

    // -- Generic --
    /// An I/O error occurred in the underlying transport or file system.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// An internal error that should not occur in normal operation.
    #[error("internal error: {0}")]
    Internal(String),
}

/// Result type alias using [`CanaryError`].
pub type CanaryResult<T> = Result<T, CanaryError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_display_adapter_not_found() {
        let err = CanaryError::AdapterNotFound {
            reason: "WiFi off".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains("no adapter found"), "got: {msg}");
        assert!(msg.contains("WiFi off"), "got: {msg}");
    }

    #[test]
    fn error_display_timeout() {
        let err = CanaryError::Timeout { timeout_ms: 5000 };
        let msg = err.to_string();
        assert!(msg.contains("5000"), "got: {msg}");
    }

    #[test]
    fn error_display_uds_nrc() {
        let err = CanaryError::UdsNegativeResponse {
            service: 0x10,
            nrc: 0x22,
            description: "Conditions not correct".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains("0x10"), "got: {msg}");
        assert!(msg.contains("0x22"), "got: {msg}");
    }

    #[test]
    fn error_display_checksum_mismatch() {
        let err = CanaryError::ChecksumMismatch {
            expected: 0xDEADBEEF,
            actual: 0xCAFEBABE,
        };
        let msg = err.to_string();
        assert!(msg.contains("DEADBEEF"), "got: {msg}");
        assert!(msg.contains("CAFEBABE"), "got: {msg}");
    }

    #[test]
    fn error_display_no_backup() {
        let err = CanaryError::NoBackupExists {
            ecu_id: "B58".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains("backup"), "got: {msg}");
    }

    #[test]
    fn error_display_option_not_implemented() {
        let err = CanaryError::OptionPatchNotImplemented {
            option_name: "VmaxRemoval".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains("VmaxRemoval"), "got: {msg}");
    }

    #[test]
    fn io_error_conversion() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let canary_err: CanaryError = io_err.into();
        let msg = canary_err.to_string();
        assert!(msg.contains("file not found"), "got: {msg}");
    }

    #[test]
    fn error_is_debug() {
        let err = CanaryError::Internal("test".into());
        let debug = format!("{err:?}");
        assert!(debug.contains("Internal"), "got: {debug}");
    }
}
