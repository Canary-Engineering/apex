//! Flash recovery — save and restore recovery points for interrupted flashes.
//!
//! If a flash is interrupted (power loss, adapter disconnect, etc.), the ECU
//! may be left in a partially-written state. Recovery points allow detecting
//! this situation and retrying the flash.
//!
//! From RE:
//! - `"Checking Recovery Point"` — Verify recovery data exists
//! - `"Saving Recovery Point"` — Save recovery before flash
//! - `"Recovery - Error"` — Recovery failed
//! - `"Retry a failed map flash"` — FLASH_RETRY

use crate::session::{FlashPhase, FlashSessionState};
use apex_common::CanaryError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Directory name for storing recovery data.
const RECOVERY_DIR: &str = "recovery";

/// File extension for recovery point files.
const RECOVERY_EXT: &str = "json";

/// A recovery point containing the session state and original tune data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryPoint {
    /// The session state at the time of the recovery point.
    pub session: FlashSessionState,
    /// Path to the backup of the tune data being flashed.
    pub tune_data_path: Option<PathBuf>,
}

/// Get the recovery file path for an ECU identifier.
pub fn recovery_path(base_dir: &Path, ecu_id: &str) -> PathBuf {
    base_dir
        .join(RECOVERY_DIR)
        .join(format!("{ecu_id}.{RECOVERY_EXT}"))
}

/// Save a recovery point to disk.
///
/// Called before starting a flash so that interrupted flashes can be detected.
pub fn save_recovery_point(
    base_dir: &Path,
    session: &FlashSessionState,
) -> Result<PathBuf, CanaryError> {
    let dir = base_dir.join(RECOVERY_DIR);
    std::fs::create_dir_all(&dir)
        .map_err(|e| CanaryError::Internal(format!("Failed to create recovery dir: {e}")))?;

    let path = recovery_path(base_dir, &session.ecu_id);
    let point = RecoveryPoint {
        session: session.clone(),
        tune_data_path: None,
    };
    let json = serde_json::to_string_pretty(&point)
        .map_err(|e| CanaryError::Internal(format!("Failed to serialize recovery point: {e}")))?;
    std::fs::write(&path, json)
        .map_err(|e| CanaryError::Internal(format!("Failed to write recovery point: {e}")))?;

    Ok(path)
}

/// Load a recovery point from disk, if one exists.
pub fn load_recovery_point(
    base_dir: &Path,
    ecu_id: &str,
) -> Result<Option<RecoveryPoint>, CanaryError> {
    let path = recovery_path(base_dir, ecu_id);
    if !path.exists() {
        return Ok(None);
    }
    let json = std::fs::read_to_string(&path)
        .map_err(|e| CanaryError::Internal(format!("Failed to read recovery point: {e}")))?;
    let point: RecoveryPoint = serde_json::from_str(&json)
        .map_err(|e| CanaryError::Internal(format!("Failed to parse recovery point: {e}")))?;
    Ok(Some(point))
}

/// Delete a recovery point after a successful flash.
pub fn clear_recovery_point(base_dir: &Path, ecu_id: &str) -> Result<(), CanaryError> {
    let path = recovery_path(base_dir, ecu_id);
    if path.exists() {
        std::fs::remove_file(&path)
            .map_err(|e| CanaryError::Internal(format!("Failed to remove recovery point: {e}")))?;
    }
    Ok(())
}

/// Check if a recovery point exists for the given ECU.
pub fn has_recovery_point(base_dir: &Path, ecu_id: &str) -> bool {
    recovery_path(base_dir, ecu_id).exists()
}

/// Check if a recovery point indicates an interrupted flash.
pub fn is_interrupted(point: &RecoveryPoint) -> bool {
    !matches!(
        point.session.phase,
        FlashPhase::Complete | FlashPhase::Setup
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn test_session() -> FlashSessionState {
        FlashSessionState {
            session_id: "test-001".into(),
            ecu_id: "B58-MG1-8631711".into(),
            phase: FlashPhase::Writing,
            last_written_block: 42,
            total_blocks: 192,
            tune_checksum: 0xDEADBEEF,
            started_at: "2026-02-11T12:00:00Z".into(),
            updated_at: "2026-02-11T12:01:30Z".into(),
        }
    }

    #[test]
    fn save_and_load_recovery_point() {
        let tmp = TempDir::new().unwrap();
        let session = test_session();

        let path = save_recovery_point(tmp.path(), &session).unwrap();
        assert!(path.exists());

        let loaded = load_recovery_point(tmp.path(), &session.ecu_id)
            .unwrap()
            .expect("should find recovery point");
        assert_eq!(loaded.session.session_id, "test-001");
        assert_eq!(loaded.session.phase, FlashPhase::Writing);
        assert_eq!(loaded.session.last_written_block, 42);
    }

    #[test]
    fn load_nonexistent_returns_none() {
        let tmp = TempDir::new().unwrap();
        let result = load_recovery_point(tmp.path(), "nonexistent").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn clear_recovery_point_removes_file() {
        let tmp = TempDir::new().unwrap();
        let session = test_session();
        save_recovery_point(tmp.path(), &session).unwrap();
        assert!(has_recovery_point(tmp.path(), &session.ecu_id));

        clear_recovery_point(tmp.path(), &session.ecu_id).unwrap();
        assert!(!has_recovery_point(tmp.path(), &session.ecu_id));
    }

    #[test]
    fn is_interrupted_check() {
        let mut session = test_session();
        session.phase = FlashPhase::Writing;
        let point = RecoveryPoint {
            session: session.clone(),
            tune_data_path: None,
        };
        assert!(is_interrupted(&point));

        session.phase = FlashPhase::Complete;
        let point2 = RecoveryPoint {
            session,
            tune_data_path: None,
        };
        assert!(!is_interrupted(&point2));
    }

    #[test]
    fn has_recovery_point_check() {
        let tmp = TempDir::new().unwrap();
        assert!(!has_recovery_point(tmp.path(), "test-ecu"));
        let session = test_session();
        save_recovery_point(tmp.path(), &session).unwrap();
        assert!(has_recovery_point(tmp.path(), &session.ecu_id));
    }
}
