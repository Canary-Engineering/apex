//! Transmission tuning feature model — mirrors the xHP Flashtool function set.
//!
//! Each feature below corresponds to a function recovered from xHP
//! (`dev/xHP/XHP_FLASHTOOL_RE.md` §2). xHP serializes these as protobuf messages
//! and applies them to the TCU calibration; apex models them as typed structs
//! that a (future) map-edit layer turns into concrete TCU table writes.
//!
//! Parameter names use the real xHP field names where known (incl. the German
//! ZF labels, e.g. `anfahrdrehmoment` = takeoff torque, `radschlupf` = wheel
//! slip). Units are noted per field.

use serde::{Deserialize, Serialize};

/// Every tunable transmission function, used for enumeration / UI / coverage.
///
/// This is the complete xHP function list; the structs below carry parameters
/// for the ones with tunable values. Features without parameters are simple
/// on/off toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TcuFeature {
    CustomLaunchControl,
    LaunchRpm,
    CustomKickdownLaunch,
    DragRace,
    SmoothLaunchControl,
    AlterShiftmaps,
    RemapShiftSpeed,
    ShiftSpeedsMMode,
    SoftShiftsInSport,
    ThrottleBlipsMMode,
    IgnitionCutShifting,
    BrakeShifting,
    DkgTorqueReduction,
    TqReductionUpShifts,
    Kickdown,
    LimitGears,
    Lockout6thGearInS,
    TakeOffIn2ndGear,
    FirstInMMode,
    MaxRpm,
    DriveModeSetup,
    EcoMode,
    SoundDesign,
    CustomCruiseControl,
    CoastingMode,
    CustomCreep,
    StandstillDecoupling,
    StartStop,
    StopGo,
    LinePressureBump,
    RearAxleRatio,
    GearDisplay,
    DisableGearShiftIndicator,
    DisableObdAlarm,
    DisableTemperatureMonitoring,
    DisableWarmUpMode,
    TorqueLimits,
    TorquePunch6hp8hp,
    AdaptationReset,
}

impl TcuFeature {
    /// All features, for enumeration.
    pub const ALL: &'static [TcuFeature] = &[
        Self::CustomLaunchControl,
        Self::LaunchRpm,
        Self::CustomKickdownLaunch,
        Self::DragRace,
        Self::SmoothLaunchControl,
        Self::AlterShiftmaps,
        Self::RemapShiftSpeed,
        Self::ShiftSpeedsMMode,
        Self::SoftShiftsInSport,
        Self::ThrottleBlipsMMode,
        Self::IgnitionCutShifting,
        Self::BrakeShifting,
        Self::DkgTorqueReduction,
        Self::TqReductionUpShifts,
        Self::Kickdown,
        Self::LimitGears,
        Self::Lockout6thGearInS,
        Self::TakeOffIn2ndGear,
        Self::FirstInMMode,
        Self::MaxRpm,
        Self::DriveModeSetup,
        Self::EcoMode,
        Self::SoundDesign,
        Self::CustomCruiseControl,
        Self::CoastingMode,
        Self::CustomCreep,
        Self::StandstillDecoupling,
        Self::StartStop,
        Self::StopGo,
        Self::LinePressureBump,
        Self::RearAxleRatio,
        Self::GearDisplay,
        Self::DisableGearShiftIndicator,
        Self::DisableObdAlarm,
        Self::DisableTemperatureMonitoring,
        Self::DisableWarmUpMode,
        Self::TorqueLimits,
        Self::TorquePunch6hp8hp,
        Self::AdaptationReset,
    ];

    /// Stable short name (matches the xHP feature constant where applicable).
    pub fn name(self) -> &'static str {
        match self {
            Self::CustomLaunchControl => "CUSTOM_LAUNCH_CONTROL",
            Self::LaunchRpm => "LAUNCH_RPM",
            Self::CustomKickdownLaunch => "CUSTOM_KICKDOWN_LAUNCH",
            Self::DragRace => "DRAG_RACE",
            Self::SmoothLaunchControl => "SMOOTH_LAUNCH_CONTROL",
            Self::AlterShiftmaps => "ALTER_SHIFTMAPS",
            Self::RemapShiftSpeed => "REMAP_SHIFT_SPEED",
            Self::ShiftSpeedsMMode => "SHIFT_SPEEDS_M_MODE",
            Self::SoftShiftsInSport => "SOFT_SHIFTS_IN_SPORT",
            Self::ThrottleBlipsMMode => "THROTTLE_BLIPS_M_MODE",
            Self::IgnitionCutShifting => "IGNITION_CUT_SHIFTING",
            Self::BrakeShifting => "BRAKE_SHIFTING",
            Self::DkgTorqueReduction => "DKG_TORQUE_REDUCTION",
            Self::TqReductionUpShifts => "TQ_REDUCTION_UPSHIFTS",
            Self::Kickdown => "KICKDOWN",
            Self::LimitGears => "LIMIT_GEARS",
            Self::Lockout6thGearInS => "LOCKOUT_6TH_GEAR_IN_S",
            Self::TakeOffIn2ndGear => "TAKE_OFF_IN_2ND_GEAR",
            Self::FirstInMMode => "FIRST_IN_M_MODE",
            Self::MaxRpm => "MAX_RPM",
            Self::DriveModeSetup => "DRIVE_MODE_SETUP",
            Self::EcoMode => "ECO_MODE",
            Self::SoundDesign => "SOUND_DESIGN",
            Self::CustomCruiseControl => "CUSTOM_CRUISE_CONTROL",
            Self::CoastingMode => "COASTING_MODE",
            Self::CustomCreep => "CUSTOM_CREEP",
            Self::StandstillDecoupling => "STANDSTILL_DECOUPLING",
            Self::StartStop => "START_STOP",
            Self::StopGo => "STOP_GO",
            Self::LinePressureBump => "LINE_PRESSURE_BUMP",
            Self::RearAxleRatio => "REAR_AXLE_RATIO",
            Self::GearDisplay => "GEAR_DISPLAY",
            Self::DisableGearShiftIndicator => "DISABLE_GEAR_SHIFT_INDICATOR",
            Self::DisableObdAlarm => "DISABLE_OBD_ALARM",
            Self::DisableTemperatureMonitoring => "DISABLE_TEMPERATURE_MONITORING",
            Self::DisableWarmUpMode => "DISABLE_WARMUP_MODE",
            Self::TorqueLimits => "TORQUE_LIMITS",
            Self::TorquePunch6hp8hp => "TORQUE_PUNCH_6HP_8HP",
            Self::AdaptationReset => "ADAPTATION_RESET",
        }
    }
}

/// Shift-firmness / speed level used by several features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ShiftSpeed {
    Slow,
    #[default]
    Medium,
    Fast,
}

/// Custom Launch Control (`CUSTOM_LAUNCH_CONTROL`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LaunchControl {
    pub enabled: bool,
    /// Launch torque target, Nm (xHP `LaunchTorqueNm` / `LaunchMotordrehmoment`).
    pub launch_torque_nm: Option<u16>,
    /// Launch torque as percent (xHP `LaunchTorquePercent`).
    pub launch_torque_percent: Option<u8>,
    /// Takeoff torque, Nm (xHP `LaunchAnfahrdrehmoment`).
    pub takeoff_torque_nm: Option<u16>,
    /// Target wheel slip (xHP `LaunchRadschlupf`).
    pub wheel_slip: Option<u16>,
    /// Torque scaling applied after launch (xHP `TqScalingAfterLaunch`).
    pub tq_scaling_after_launch: Option<u8>,
    /// Disable traction control during launch (xHP `LaunchDisableTc`).
    pub disable_tc: bool,
}

/// Launch RPM window (`LAUNCH_RPM`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LaunchRpm {
    pub enabled: bool,
    pub base_rpm: Option<u16>,
    pub min_rpm: Option<u16>,
    pub max_rpm: Option<u16>,
}

/// Kickdown launch with DSC-dependent RPM (`CUSTOM_KICKDOWN_LAUNCH`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct KickdownLaunch {
    pub enabled: bool,
    pub rpm: Option<u16>,
    pub mode: Option<u8>,
    pub rpm_dsc_on: Option<u16>,
    pub rpm_dsc_off: Option<u16>,
}

/// Ignition-cut (flat) shifting (`IGNITION_CUT_SHIFTING`).
///
/// Three firmness levels, each gated by a torque (Nm) and RPM threshold.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct IgnitionCutShifting {
    pub enabled: bool,
    pub standard_nm: Option<u16>,
    pub standard_rpm: Option<u16>,
    pub medium_nm: Option<u16>,
    pub medium_rpm: Option<u16>,
    pub fast_nm: Option<u16>,
    pub fast_rpm: Option<u16>,
}

/// Brake shifting (`BRAKE_SHIFTING`) — allow downshifts under braking.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BrakeShifting {
    pub enabled: bool,
    pub low_brake_pressure: Option<u16>,
    pub high_brake_pressure: Option<u16>,
}

/// Limit selectable gears (`LIMIT_GEARS`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LimitGears {
    pub enabled: bool,
    pub minimum_gear: Option<u8>,
    pub maximum_gear: Option<u8>,
}

/// Remap shift speed (`REMAP_SHIFT_SPEED`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RemapShiftSpeed {
    pub enabled: bool,
    pub slow: Option<u8>,
    pub medium: Option<u8>,
    pub fast: Option<u8>,
}

/// A simple on/off toggle feature (many xHP functions are just enable flags).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Toggle {
    pub enabled: bool,
}

/// Aggregate transmission tune — the set of features to apply to a TCU.
///
/// This is apex's own representation (not xHP's protobuf). A future map-edit
/// layer turns enabled features into concrete TCU table writes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TcuTune {
    pub launch_control: LaunchControl,
    pub launch_rpm: LaunchRpm,
    pub kickdown_launch: KickdownLaunch,
    pub ignition_cut_shifting: IgnitionCutShifting,
    pub brake_shifting: BrakeShifting,
    pub remap_shift_speed: RemapShiftSpeed,
    pub limit_gears: LimitGears,
    /// DKG upshift torque reduction level (`DKG_TORQUE_REDUCTION`).
    pub dkg_torque_reduction: Option<u8>,
    /// Raise shift/limiter RPM (`MAX_RPM`).
    pub max_rpm: Option<u16>,
    /// Raise clutch line pressure (`LINE_PRESSURE_BUMP`).
    pub line_pressure_bump: Option<u8>,
    pub lockout_6th_in_s: Toggle,
    pub take_off_2nd_gear: Toggle,
    pub coasting_mode: Toggle,
    pub custom_creep: Toggle,
    pub disable_temp_monitoring: Toggle,
    pub disable_warmup_mode: Toggle,
    pub torque_limits_removed: Toggle,
    pub gear_display: Toggle,
}

impl TcuTune {
    /// Whether any feature is enabled (nothing to flash if not).
    pub fn is_empty(&self) -> bool {
        *self == TcuTune::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_list_is_complete_and_named() {
        // Every enumerated feature has a stable SCREAMING_SNAKE name.
        for f in TcuFeature::ALL {
            let n = f.name();
            assert!(n.chars().all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit()));
        }
        // Sanity: the full xHP function set is sizeable.
        assert!(TcuFeature::ALL.len() >= 35);
    }

    #[test]
    fn default_tune_is_empty() {
        assert!(TcuTune::default().is_empty());
        let t = TcuTune {
            max_rpm: Some(7200),
            ..Default::default()
        };
        assert!(!t.is_empty());
    }
}
