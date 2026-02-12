//! ECU adaptation (learned value) types and categories.
//!
//! The ECU continuously adapts its calibration tables based on sensor feedback.
//! These adaptations can be reset to force re-learning, which is recommended
//! after flashing a new tune.
//!
//! All 12 adaptation categories discovered from the RE string table
//! (`Adaptations_*` keys from Common.dll).

use serde::{Deserialize, Serialize};

/// ECU adaptation category.
///
/// Each category represents a group of learned values that the ECU
/// adjusts over time. Resetting an adaptation forces the ECU to
/// re-learn optimal values from scratch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AdaptationType {
    /// Idle speed control adaptation.
    /// Key: `Adaptations_Idle`
    Idle,
    /// Intake manifold / airflow adaptation.
    /// Key: `Adaptations_Intake`
    Intake,
    /// Knock regulation adaptation (ignition timing corrections).
    /// Key: `Adaptations_KnockReg`
    KnockRegulation,
    /// Lambda (O2 sensor) regulation adaptation.
    /// Key: `Adaptations_Lambdareg`
    LambdaRegulation,
    /// Lambda sensor aging/offset adaptation.
    /// Key: `Adaptations_Lambdasensors`
    LambdaSensors,
    /// Load control (requested vs. actual load) adaptation.
    /// Key: `Adaptations_Loadctrl`
    LoadControl,
    /// Throttle body position adaptation.
    /// Key: `Adaptations_Throttle`
    Throttle,
    /// Battery change adaptation (voltage/capacity re-learn).
    /// Key: `Adaptations_Batterychange`
    BatteryChange,
    /// Long Term Fuel Trim adaptation.
    /// Key: `Adaptations_LTFT`
    LongTermFuelTrim,
    /// Octane learning adaptation (knock-based fuel quality learning).
    /// Key: `Adaptations_Octane`
    Octane,
    /// Rail pressure adaptation (fuel rail target vs. actual).
    /// Key: `Adaptations_Rail`
    RailPressure,
    /// VANOS (variable valve timing) adaptation.
    /// Key: `Adaptations_VANOS`
    Vanos,
}

impl AdaptationType {
    /// All adaptation types as a slice (for iteration).
    pub const ALL: &'static [AdaptationType] = &[
        Self::Idle,
        Self::Intake,
        Self::KnockRegulation,
        Self::LambdaRegulation,
        Self::LambdaSensors,
        Self::LoadControl,
        Self::Throttle,
        Self::BatteryChange,
        Self::LongTermFuelTrim,
        Self::Octane,
        Self::RailPressure,
        Self::Vanos,
    ];
}

impl std::fmt::Display for AdaptationType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Idle => write!(f, "Idle"),
            Self::Intake => write!(f, "Intake"),
            Self::KnockRegulation => write!(f, "Knock regulation"),
            Self::LambdaRegulation => write!(f, "Lambda regulation"),
            Self::LambdaSensors => write!(f, "Lambda sensors"),
            Self::LoadControl => write!(f, "Load control"),
            Self::Throttle => write!(f, "Throttle"),
            Self::BatteryChange => write!(f, "Battery change"),
            Self::LongTermFuelTrim => write!(f, "Long term fuel trim"),
            Self::Octane => write!(f, "Octane"),
            Self::RailPressure => write!(f, "Rail pressure"),
            Self::Vanos => write!(f, "VANOS"),
        }
    }
}

/// Configuration for resetting adaptations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdaptationResetConfig {
    /// Which adaptations to reset. If empty, reset all.
    pub types: Vec<AdaptationType>,
    /// Whether to reset all adaptations (overrides `types`).
    pub reset_all: bool,
}

impl Default for AdaptationResetConfig {
    fn default() -> Self {
        Self {
            types: Vec::new(),
            reset_all: true,
        }
    }
}

/// Result of an adaptation reset operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdaptationResetResult {
    /// Which adaptations were successfully reset.
    pub reset: Vec<AdaptationType>,
    /// Which adaptations failed to reset (with error messages).
    pub failed: Vec<(AdaptationType, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_adaptations_count() {
        assert_eq!(AdaptationType::ALL.len(), 12);
    }

    #[test]
    fn display() {
        assert_eq!(format!("{}", AdaptationType::Idle), "Idle");
        assert_eq!(
            format!("{}", AdaptationType::KnockRegulation),
            "Knock regulation"
        );
        assert_eq!(
            format!("{}", AdaptationType::LongTermFuelTrim),
            "Long term fuel trim"
        );
        assert_eq!(format!("{}", AdaptationType::Vanos), "VANOS");
    }

    #[test]
    fn default_reset_config() {
        let cfg = AdaptationResetConfig::default();
        assert!(cfg.reset_all);
        assert!(cfg.types.is_empty());
    }

    #[test]
    fn serde_roundtrip() {
        for t in AdaptationType::ALL {
            let json = serde_json::to_string(t).expect("serialize");
            let decoded: AdaptationType = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, t);
        }
    }

    #[test]
    fn reset_result_serde() {
        let result = AdaptationResetResult {
            reset: vec![AdaptationType::Idle, AdaptationType::Throttle],
            failed: vec![(AdaptationType::Vanos, "not supported".into())],
        };
        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: AdaptationResetResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.reset.len(), 2);
        assert_eq!(decoded.failed.len(), 1);
    }
}
