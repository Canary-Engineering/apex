//! Progress reporting for long-running ECU operations.
//!
//! Flash, backup, and erase operations can take 30 seconds to several minutes.
//! The open core reports progress via an async channel so the app can drive
//! a progress UI (e.g., "Writing block 42/100 — 42%").
//!
//! # Usage
//!
//! ```rust
//! use apex_common::progress::{ProgressEvent, ProgressPhase};
//!
//! let event = ProgressEvent {
//!     phase: ProgressPhase::Writing,
//!     current_step: 42,
//!     total_steps: 100,
//!     message: Some("Writing calibration block 42".into()),
//! };
//! assert_eq!(event.percentage(), 42);
//! ```

use serde::{Deserialize, Serialize};

/// The current phase of a long-running ECU operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgressPhase {
    /// Establishing diagnostic session and performing security access.
    Connecting,
    /// Reading ECU memory (used during backup).
    Reading,
    /// Erasing flash memory before writing.
    Erasing,
    /// Writing tune/calibration data to ECU flash.
    Writing,
    /// Verifying written data against expected checksums.
    Verifying,
    /// Resetting the ECU after a successful operation.
    Resetting,
    /// Operation completed successfully.
    Complete,
    /// Operation failed — see the associated error.
    Failed,
}

impl std::fmt::Display for ProgressPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connecting => write!(f, "Connecting"),
            Self::Reading => write!(f, "Reading"),
            Self::Erasing => write!(f, "Erasing"),
            Self::Writing => write!(f, "Writing"),
            Self::Verifying => write!(f, "Verifying"),
            Self::Resetting => write!(f, "Resetting"),
            Self::Complete => write!(f, "Complete"),
            Self::Failed => write!(f, "Failed"),
        }
    }
}

/// A single progress update for a long-running operation.
///
/// Sent via the progress channel so the app can display real-time feedback.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEvent {
    /// Current phase of the operation.
    pub phase: ProgressPhase,
    /// Current step number (1-indexed). Zero if not applicable.
    pub current_step: u32,
    /// Total number of steps in the current phase. Zero if unknown.
    pub total_steps: u32,
    /// Optional human-readable message for the UI.
    pub message: Option<String>,
}

impl ProgressEvent {
    /// Calculate the completion percentage (0–100).
    ///
    /// Returns 0 if `total_steps` is zero (unknown total).
    /// Returns 100 if the phase is [`ProgressPhase::Complete`].
    pub fn percentage(&self) -> u8 {
        if self.phase == ProgressPhase::Complete {
            return 100;
        }
        if self.total_steps == 0 {
            return 0;
        }
        ((self.current_step as u64 * 100) / self.total_steps as u64).min(100) as u8
    }
}

/// Callback trait for receiving progress updates.
///
/// Implement this trait in the FFI layer to bridge progress events
/// from the Rust core to the mobile app's UI thread.
pub trait ProgressCallback: Send + Sync {
    /// Called when a progress event is emitted.
    ///
    /// Implementations should be non-blocking. If the UI needs to be
    /// updated, queue the event for the main thread.
    fn on_progress(&self, event: ProgressEvent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentage_calculation() {
        let event = ProgressEvent {
            phase: ProgressPhase::Writing,
            current_step: 50,
            total_steps: 200,
            message: None,
        };
        assert_eq!(event.percentage(), 25);
    }

    #[test]
    fn percentage_complete_always_100() {
        let event = ProgressEvent {
            phase: ProgressPhase::Complete,
            current_step: 0,
            total_steps: 0,
            message: None,
        };
        assert_eq!(event.percentage(), 100);
    }

    #[test]
    fn percentage_zero_total() {
        let event = ProgressEvent {
            phase: ProgressPhase::Erasing,
            current_step: 5,
            total_steps: 0,
            message: None,
        };
        assert_eq!(event.percentage(), 0);
    }
}
