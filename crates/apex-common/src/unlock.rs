//! ECU unlock type detection and status.
//!
//! Before flashing, the ECU's unlock state must be verified. Different ECU
//! families require different unlock methods (OBD-based RSA bypass vs.
//! physical bench unlock).
//!
//! Unlock types discovered from RE:
//! - Basic (OBD unlock, no advanced features)
//! - Bench (physical bench unlock via FEMTO / AutoTuner)
//! - Plus (OBD unlock with advanced feature suite)
//! - Corrupted (partial/broken unlock — recovery needed)
//! - ThirdPartyCorrupted (another flasher's corrupt unlock detected)

use serde::{Deserialize, Serialize};

/// Detected unlock state of an ECU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockType {
    /// No unlock present — ECU is fully stock/locked.
    None,
    /// Basic OBD unlock (RSA bypass applied, no advanced features).
    Basic,
    /// Physical bench unlock (FEMTO, AutoTuner mail-in, etc.).
    Bench,
    /// Advanced unlock with live-adjustment feature suite.
    Plus {
        /// Version string of the advanced unlock patch.
        version: String,
    },
    /// Corrupted unlock — partial write or interrupted unlock.
    /// Recovery is needed before flashing.
    Corrupted,
    /// Third-party flasher corruption detected.
    /// The ECU was previously flashed by another tool that left
    /// incompatible modifications.
    ThirdPartyCorrupted {
        /// Description of the detected corruption.
        description: String,
    },
    /// No unlock required for this ECU type (e.g., older MSD80/MSD81
    /// where OBD flash works without any unlock).
    NotRequired,
}

impl UnlockType {
    /// Whether the ECU is in a state suitable for flashing.
    ///
    /// **Note:** This only checks the unlock *type* in isolation. For ECUs
    /// that require a bench unlock (MG1/MD1), callers should also verify
    /// the unlock type is compatible with the ECU's requirements using
    /// [`can_flash_ecu`](Self::can_flash_ecu).
    pub fn can_flash(&self) -> bool {
        matches!(
            self,
            Self::Basic | Self::Bench | Self::Plus { .. } | Self::NotRequired
        )
    }

    /// Whether the ECU is in a state suitable for flashing, considering
    /// the ECU type's unlock requirements.
    ///
    /// For ECUs requiring bench unlock (MG1/MD1), `Basic` (OBD-only) unlock
    /// is insufficient — this method returns `false` in that case.
    pub fn can_flash_ecu(&self, ecu_type: crate::EcuType) -> bool {
        if !self.can_flash() {
            return false;
        }
        let req = super::unlock_requirement(ecu_type);
        if matches!(
            req.method,
            super::UnlockMethod::Bench | super::UnlockMethod::BenchFull
        ) {
            // Bench-unlock-required ECUs need Bench or Plus, not just Basic.
            return matches!(self, Self::Bench | Self::Plus { .. } | Self::NotRequired);
        }
        true
    }

    /// Whether the ECU needs recovery before it can be flashed.
    pub fn needs_recovery(&self) -> bool {
        matches!(self, Self::Corrupted | Self::ThirdPartyCorrupted { .. })
    }

    /// Whether this unlock state indicates a bench unlock is still needed.
    ///
    /// Returns `true` for `None` (locked) and `Basic` (OBD-only, insufficient
    /// for bench-required ECUs). Callers should combine this with the ECU
    /// type's unlock requirement to determine if action is needed.
    pub fn needs_bench_unlock(&self, ecu_type: crate::EcuType) -> bool {
        let req = super::unlock_requirement(ecu_type);
        if !matches!(
            req.method,
            super::UnlockMethod::Bench | super::UnlockMethod::BenchFull
        ) {
            return false;
        }
        // For bench-required ECUs, anything other than Bench/Plus needs bench unlock.
        !matches!(self, Self::Bench | Self::Plus { .. })
    }
}

impl std::fmt::Display for UnlockType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::None => write!(f, "No unlock detected"),
            Self::Basic => write!(f, "Basic OBD unlock detected"),
            Self::Bench => write!(f, "Bench unlock detected"),
            Self::Plus { version } => write!(f, "Advanced unlock v{version} detected"),
            Self::Corrupted => write!(f, "Corrupted unlock detected — recovery needed"),
            Self::ThirdPartyCorrupted { description } => {
                write!(f, "Third-party corruption detected: {description}")
            }
            Self::NotRequired => write!(f, "No unlock required"),
        }
    }
}

/// Requirements for unlocking a specific ECU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockRequirement {
    /// Whether this ECU requires any unlock at all.
    pub required: bool,
    /// The type of unlock needed (if any).
    pub method: UnlockMethod,
    /// Human-readable description of the requirement.
    pub description: String,
}

/// Method required to unlock the ECU for flashing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockMethod {
    /// No unlock needed (OBD flash works directly).
    None,
    /// OBD-based unlock (RSA bypass via diagnostic command).
    Obd,
    /// Physical bench unlock (requires FEMTO or mail-in service).
    Bench,
    /// Full bench unlock with advanced feature support.
    BenchFull,
}

/// Determine the unlock requirement for an ECU type.
pub fn unlock_requirement(ecu_type: crate::EcuType) -> UnlockRequirement {
    use crate::EcuType;
    match ecu_type {
        EcuType::Msd80 | EcuType::Msd81 => UnlockRequirement {
            required: false,
            method: UnlockMethod::None,
            description: "No unlock required — direct OBD flash supported.".into(),
        },
        EcuType::Mevd172 => UnlockRequirement {
            required: true,
            method: UnlockMethod::Obd,
            description: "OBD unlock required — RSA bypass via diagnostic session.".into(),
        },
        EcuType::Mg1 => UnlockRequirement {
            required: true,
            method: UnlockMethod::Bench,
            description: "Bench unlock required — FEMTO Full Bench or AutoTuner mail-in.".into(),
        },
        EcuType::Md1 => UnlockRequirement {
            required: true,
            method: UnlockMethod::Bench,
            description: "Bench unlock required — FEMTO Full Bench or AutoTuner mail-in.".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EcuType;

    #[test]
    fn can_flash_states() {
        assert!(UnlockType::Basic.can_flash());
        assert!(UnlockType::Bench.can_flash());
        assert!(UnlockType::Plus {
            version: "1.0".into()
        }
        .can_flash());
        assert!(UnlockType::NotRequired.can_flash());
        assert!(!UnlockType::None.can_flash());
        assert!(!UnlockType::Corrupted.can_flash());
    }

    #[test]
    fn can_flash_ecu_considers_bench_requirement() {
        // MG1 requires bench unlock — Basic alone is not sufficient.
        assert!(!UnlockType::Basic.can_flash_ecu(EcuType::Mg1));
        assert!(UnlockType::Bench.can_flash_ecu(EcuType::Mg1));
        assert!(UnlockType::Plus {
            version: "1.0".into()
        }
        .can_flash_ecu(EcuType::Mg1));
        // MSD80 doesn't require bench unlock — Basic is sufficient.
        assert!(UnlockType::Basic.can_flash_ecu(EcuType::Msd80));
        // Corrupted never allows flashing.
        assert!(!UnlockType::Corrupted.can_flash_ecu(EcuType::Msd80));
    }

    #[test]
    fn needs_bench_unlock_considers_ecu_type() {
        // MG1 requires bench: None and Basic both need bench unlock.
        assert!(UnlockType::None.needs_bench_unlock(EcuType::Mg1));
        assert!(UnlockType::Basic.needs_bench_unlock(EcuType::Mg1));
        assert!(!UnlockType::Bench.needs_bench_unlock(EcuType::Mg1));
        // MSD80 doesn't require bench unlock at all.
        assert!(!UnlockType::None.needs_bench_unlock(EcuType::Msd80));
    }

    #[test]
    fn needs_recovery_states() {
        assert!(UnlockType::Corrupted.needs_recovery());
        assert!(UnlockType::ThirdPartyCorrupted {
            description: "test".into()
        }
        .needs_recovery());
        assert!(!UnlockType::Basic.needs_recovery());
    }

    #[test]
    fn display() {
        assert_eq!(
            format!(
                "{}",
                UnlockType::Plus {
                    version: "2.1".into()
                }
            ),
            "Advanced unlock v2.1 detected"
        );
        assert_eq!(format!("{}", UnlockType::None), "No unlock detected");
    }

    #[test]
    fn msd80_no_unlock_required() {
        let req = unlock_requirement(EcuType::Msd80);
        assert!(!req.required);
        assert_eq!(req.method, UnlockMethod::None);
    }

    #[test]
    fn mg1_bench_required() {
        let req = unlock_requirement(EcuType::Mg1);
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Bench);
    }

    #[test]
    fn mevd172_obd_required() {
        let req = unlock_requirement(EcuType::Mevd172);
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Obd);
    }

    #[test]
    fn serde_roundtrip() {
        let types = [
            UnlockType::None,
            UnlockType::Basic,
            UnlockType::Bench,
            UnlockType::Plus {
                version: "3.0".into(),
            },
            UnlockType::Corrupted,
            UnlockType::NotRequired,
        ];
        for t in &types {
            let json = serde_json::to_string(t).expect("serialize");
            let decoded: UnlockType = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, t);
        }
    }
}
