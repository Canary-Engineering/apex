//! Flash session state management.
//!
//! Tracks the current state of a flash operation so that interrupted
//! flashes can be detected and recovered on the next connection.

use serde::{Deserialize, Serialize};

/// Persistent state of a flash session, saved to disk so that interrupted
/// flashes can be detected on the next connection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashSessionState {
    /// Unique session identifier.
    pub session_id: String,
    /// ECU identifier string (for matching on reconnect).
    pub ecu_id: String,
    /// Current phase when the session was last saved.
    pub phase: FlashPhase,
    /// Block index of the last successfully written block.
    pub last_written_block: u32,
    /// Total blocks to write.
    pub total_blocks: u32,
    /// Checksum of the tune data being written.
    pub tune_checksum: u32,
    /// Timestamp (ISO 8601) when the session was started.
    pub started_at: String,
    /// Timestamp when the session was last updated.
    pub updated_at: String,
}

/// Phase of a flash operation (for session persistence / recovery).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlashPhase {
    /// Session setup — not yet writing.
    Setup,
    /// Erase in progress.
    Erasing,
    /// Writing data blocks.
    Writing,
    /// Post-write verification.
    Verifying,
    /// Completed successfully.
    Complete,
    /// Failed — see error details.
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_session_state_serde_roundtrip() {
        let state = FlashSessionState {
            session_id: "test-session-001".into(),
            ecu_id: "B58-MG1-8631711".into(),
            phase: FlashPhase::Writing,
            last_written_block: 42,
            total_blocks: 192,
            tune_checksum: 0xDEADBEEF,
            started_at: "2026-02-11T12:00:00Z".into(),
            updated_at: "2026-02-11T12:01:30Z".into(),
        };
        let json = serde_json::to_string(&state).expect("serialize");
        let decoded: FlashSessionState = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.session_id, state.session_id);
        assert_eq!(decoded.phase, FlashPhase::Writing);
        assert_eq!(decoded.last_written_block, 42);
        assert_eq!(decoded.total_blocks, 192);
        assert_eq!(decoded.tune_checksum, 0xDEADBEEF);
    }

    #[test]
    fn flash_phase_all_variants_serde() {
        let phases = [
            FlashPhase::Setup,
            FlashPhase::Erasing,
            FlashPhase::Writing,
            FlashPhase::Verifying,
            FlashPhase::Complete,
            FlashPhase::Failed,
        ];
        for phase in &phases {
            let json = serde_json::to_string(phase).expect("serialize phase");
            let decoded: FlashPhase = serde_json::from_str(&json).expect("deserialize phase");
            assert_eq!(&decoded, phase);
        }
    }
}
