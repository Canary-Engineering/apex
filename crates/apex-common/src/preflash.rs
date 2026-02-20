//! Pre-flash condition checks.
//!
//! Before initiating a flash, the system must verify that certain safety
//! conditions are met. These were discovered from the RE string table as
//! `PPC_01` through `PPC_0C` (12 pre-program conditions).

use serde::{Deserialize, Serialize};

/// A single pre-flash condition check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreFlashCondition {
    /// Condition identifier (PPC_01 through PPC_0C).
    pub id: PreFlashConditionId,
    /// Whether this condition is currently met.
    pub met: bool,
    /// Human-readable description of the condition.
    pub description: String,
}

/// Identifiers for pre-flash conditions (from RE: PPC_01 through PPC_0C).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PreFlashConditionId {
    /// PPC_01 — Ignition must be fully ON (position II / RUN).
    IgnitionOn,
    /// PPC_02 — Airplane mode should be enabled (except WiFi for adapter).
    AirplaneMode,
    /// PPC_03 — Headlights must be OFF to reduce electrical load.
    HeadlightsOff,
    /// PPC_04 — Climate control / HVAC must be OFF.
    ClimateControlOff,
    /// PPC_05 — Battery voltage must be above minimum threshold.
    BatteryVoltage,
    /// PPC_06 — Battery charger recommended (voltage stability).
    BatteryCharger,
    /// PPC_07 — Engine must be OFF (not running).
    EngineOff,
    /// PPC_08 — Stock backup must exist before first flash.
    BackupExists,
    /// PPC_09 — JB4 piggyback must be on MAP 0 (if present).
    Jb4Map0,
    /// PPC_10 — No third-party flash corruption detected.
    NoThirdPartyCorruption,
    /// PPC_11 — ECU communication established.
    EcuCommunication,
    /// PPC_12 — Tune file validated for this ECU.
    TuneValidated,
}

impl std::fmt::Display for PreFlashConditionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IgnitionOn => write!(f, "Ignition ON"),
            Self::AirplaneMode => write!(f, "Airplane mode"),
            Self::HeadlightsOff => write!(f, "Headlights OFF"),
            Self::ClimateControlOff => write!(f, "Climate control OFF"),
            Self::BatteryVoltage => write!(f, "Battery voltage OK"),
            Self::BatteryCharger => write!(f, "Battery charger"),
            Self::EngineOff => write!(f, "Engine OFF"),
            Self::BackupExists => write!(f, "Stock backup exists"),
            Self::Jb4Map0 => write!(f, "JB4 on MAP 0"),
            Self::NoThirdPartyCorruption => write!(f, "No third-party corruption"),
            Self::EcuCommunication => write!(f, "ECU communication OK"),
            Self::TuneValidated => write!(f, "Tune validated"),
        }
    }
}

/// Result of running all pre-flash condition checks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreFlashCheckResult {
    /// All conditions that were checked.
    pub conditions: Vec<PreFlashCondition>,
    /// Whether ALL conditions are met (flash can proceed).
    pub all_met: bool,
}

impl PreFlashCheckResult {
    /// Get only the conditions that failed.
    pub fn failed_conditions(&self) -> Vec<&PreFlashCondition> {
        self.conditions.iter().filter(|c| !c.met).collect()
    }

    /// Human-readable summary of failed conditions.
    pub fn failure_summary(&self) -> Option<String> {
        let failed = self.failed_conditions();
        if failed.is_empty() {
            return None;
        }
        let items: Vec<String> = failed
            .iter()
            .map(|c| format!("- {}", c.description))
            .collect();
        Some(format!("Flash condition(s) not met:\n{}", items.join("\n")))
    }
}

/// Minimum battery voltage (in volts) for safe flashing.
pub const MIN_BATTERY_VOLTAGE: f32 = 12.0;

/// Recommended battery voltage for flashing.
pub const RECOMMENDED_BATTERY_VOLTAGE: f32 = 13.2;

/// Pre-flash warning messages based on write type and conditions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreFlashWarnings {
    /// Whether a battery charger is recommended for this write type.
    pub charger_recommended: bool,
    /// Estimated flash duration as a human-readable string.
    pub estimated_duration: String,
    /// Ordered list of user instructions to display before flashing.
    pub user_instructions: Vec<String>,
}

/// Build a default set of pre-flash conditions (all unchecked).
///
/// The caller should update each condition's `met` field based on actual
/// system state before calling [`validate_preflash`].
pub fn default_conditions() -> Vec<PreFlashCondition> {
    vec![
        PreFlashCondition {
            id: PreFlashConditionId::IgnitionOn,
            met: false,
            description: "Ignition must be fully ON (position II / RUN).".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::AirplaneMode,
            met: false,
            description: "Enable airplane mode (keep WiFi on if using wireless adapter).".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::HeadlightsOff,
            met: false,
            description: "Turn headlights OFF to reduce electrical load.".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::ClimateControlOff,
            met: false,
            description: "Turn climate control / HVAC OFF.".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::BatteryVoltage,
            met: false,
            description: format!("Battery voltage must be above {MIN_BATTERY_VOLTAGE:.1}V."),
        },
        PreFlashCondition {
            id: PreFlashConditionId::BatteryCharger,
            met: false,
            description: "Battery charger recommended for stable voltage during flash.".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::EngineOff,
            met: false,
            description: "Engine must be OFF (ignition ON, engine not running).".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::BackupExists,
            met: false,
            description: "A stock backup must exist before flashing.".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::Jb4Map0,
            met: false,
            description: "JB4 piggyback (if installed) must be set to MAP 0.".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::NoThirdPartyCorruption,
            met: false,
            description: "No third-party flash corruption detected.".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::EcuCommunication,
            met: false,
            description: "ECU communication must be established.".into(),
        },
        PreFlashCondition {
            id: PreFlashConditionId::TuneValidated,
            met: false,
            description: "Tune file must be validated for this ECU.".into(),
        },
    ]
}

/// All 12 pre-flash condition IDs that must be present for a complete check.
const ALL_CONDITION_IDS: [PreFlashConditionId; 12] = [
    PreFlashConditionId::IgnitionOn,
    PreFlashConditionId::AirplaneMode,
    PreFlashConditionId::HeadlightsOff,
    PreFlashConditionId::ClimateControlOff,
    PreFlashConditionId::BatteryVoltage,
    PreFlashConditionId::BatteryCharger,
    PreFlashConditionId::EngineOff,
    PreFlashConditionId::BackupExists,
    PreFlashConditionId::Jb4Map0,
    PreFlashConditionId::NoThirdPartyCorruption,
    PreFlashConditionId::EcuCommunication,
    PreFlashConditionId::TuneValidated,
];

/// Validate pre-flash conditions and return the result.
///
/// If the provided list is incomplete (does not contain all 12 condition IDs),
/// the missing conditions are treated as unmet and included in the result
/// with `met = false`. This prevents callers from accidentally passing an
/// empty or partial list and getting a vacuously-true result.
pub fn validate_preflash(conditions: &[PreFlashCondition]) -> PreFlashCheckResult {
    let mut full: Vec<PreFlashCondition> = conditions.to_vec();

    // Fill in any missing condition IDs as unmet.
    for &required_id in &ALL_CONDITION_IDS {
        if !full.iter().any(|c| c.id == required_id) {
            full.push(PreFlashCondition {
                id: required_id,
                met: false,
                description: format!("{required_id} — not provided by caller"),
            });
        }
    }

    let all_met = full.iter().all(|c| c.met);
    PreFlashCheckResult {
        conditions: full,
        all_met,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_conditions_count() {
        let conds = default_conditions();
        assert_eq!(conds.len(), 12, "should have 12 pre-flash conditions");
    }

    #[test]
    fn all_default_conditions_are_unmet() {
        let conds = default_conditions();
        assert!(conds.iter().all(|c| !c.met));
    }

    #[test]
    fn validate_all_met() {
        let mut conds = default_conditions();
        for c in &mut conds {
            c.met = true;
        }
        let result = validate_preflash(&conds);
        assert!(result.all_met);
        assert!(result.failed_conditions().is_empty());
        assert!(result.failure_summary().is_none());
    }

    #[test]
    fn validate_some_unmet() {
        let mut conds = default_conditions();
        for c in &mut conds {
            c.met = true;
        }
        conds[0].met = false; // IgnitionOn
        conds[4].met = false; // BatteryVoltage
        let result = validate_preflash(&conds);
        assert!(!result.all_met);
        assert_eq!(result.failed_conditions().len(), 2);
        let summary = result.failure_summary().unwrap();
        assert!(summary.contains("Flash condition(s) not met"));
    }

    #[test]
    fn validate_empty_conditions_are_not_vacuously_true() {
        let result = validate_preflash(&[]);
        assert!(
            !result.all_met,
            "empty conditions should not pass validation"
        );
        assert_eq!(
            result.conditions.len(),
            12,
            "should fill in all 12 conditions"
        );
    }

    #[test]
    fn validate_partial_conditions_fills_missing() {
        let partial = vec![PreFlashCondition {
            id: PreFlashConditionId::IgnitionOn,
            met: true,
            description: "Ignition on".into(),
        }];
        let result = validate_preflash(&partial);
        assert!(!result.all_met, "partial conditions should fail");
        assert_eq!(result.conditions.len(), 12);
    }

    #[test]
    fn condition_id_display() {
        assert_eq!(
            format!("{}", PreFlashConditionId::IgnitionOn),
            "Ignition ON"
        );
        assert_eq!(
            format!("{}", PreFlashConditionId::BatteryVoltage),
            "Battery voltage OK"
        );
    }

    #[test]
    fn serde_roundtrip() {
        let cond = PreFlashCondition {
            id: PreFlashConditionId::BackupExists,
            met: true,
            description: "test".into(),
        };
        let json = serde_json::to_string(&cond).expect("serialize");
        let decoded: PreFlashCondition = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.id, PreFlashConditionId::BackupExists);
        assert!(decoded.met);
    }
}
