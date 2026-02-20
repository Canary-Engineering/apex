//! Flash options — per-engine calibration tweaks applied during a flash.
//!
//! Each option modifies specific bytes/tables in the calibration area.
//! The available options depend on the engine family and ROM version.
//!
//! Option list derived from reverse engineering the flasher APK (Common.dll string table):
//! every `FlashOpt_*` key maps to one variant below.
//!
use serde::{Deserialize, Serialize};

use apex_common;

/// A flash option that can be applied during a calibration flash.
///
/// Options are engine/ROM-specific. The app presents available options
/// based on the detected ECU and ROM. The flash crate applies them
/// by patching the calibration data before writing.
///
/// Every variant here corresponds to a `FlashOpt_*` key discovered
/// in the flasher binary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FlashOption {
    // ── Exhaust & sound ──────────────────────────────────────────────
    /// Exhaust burble / crackle pop.
    /// Levels: OEM, Softer, Soft, Med, Hard. Per-map-slot settings.
    /// Keys: FlashOpt_Burble_OEM, _Softer, _Soft, _Med, _Hard
    Burble(BurbleConfig),
    /// Cold start noise reduction.
    /// Key: FlashOpt_ColdStart
    ColdStartReduction { enabled: bool },
    /// Exhaust flap control (stock / open in sport / always open).
    /// Key: FlashOpt_FlapOpenSport
    ExhaustFlap(apex_common::ExhaustFlapMode),
    /// Startup roar — aggressive engine sound at startup.
    /// Key: FlashOpt_Roar
    StartupRoar { enabled: bool },
    /// OPF (particulate filter) delete / overrun fix.
    /// Key: FlashOpt_OPFDelete
    OpfDelete { enabled: bool },
    /// Shutter flaps — intake manifold shutter flap control.
    /// Key: FlashOpt_ShutterFlaps
    ShutterFlaps { enabled: bool },
    /// Shift brap — exhaust pop during full throttle shifts (8AT).
    /// Key: FlashOpt_ShiftBrap, FlashOpt_ShiftBrapDesc
    ShiftBrap { enabled: bool },

    // ── Performance & limiters ───────────────────────────────────────
    /// Top speed limiter removal.
    /// Key: FlashOpt_VMAX
    VmaxRemoval { enabled: bool },
    /// Boost limit per gear (PSI target per gear, 0 to deactivate).
    /// Key: FlashOpt_BPG_Title, FlashOpt_BPG_Desc
    BoostPerGear {
        /// Boost target per gear (1-indexed). 0 = deactivate for that gear.
        gear_values: Vec<u8>,
    },
    /// Torque limit per gear.
    /// Key: FlashOpt_TqPG
    TorquePerGear {
        /// Torque percentage per gear (1-indexed). 100 = stock.
        gear_percentages: Vec<u8>,
    },
    /// Variable coolant temperature targets (stock / sport / track).
    /// Key: FlashOpt_Coolant, FlashOpt_CoolantSport, FlashOpt_CoolantTrack
    CoolantTarget(CoolantTargetMode),
    /// Air-to-water intercooler sport cooling mode.
    /// Key: FlashOpt_Air2WaterCooling
    Air2WaterCooling { enabled: bool },
    /// Antilag / launch control anti-lag.
    /// Key: FlashOpt_AntilagON, FlashOpt_AntilagBT (burble-tune variant)
    Antilag(AntilagMode),

    // ── Throttle ─────────────────────────────────────────────────────
    /// Linear throttle mapping (1:1 pedal to throttle).
    /// Key: FlashOpt_LinearThrottle
    LinearThrottle { enabled: bool },
    /// Throttle lag removal / sensitivity adjustment.
    /// Key: FlashOpt_ThrottleLag, FlashOpt_ThrottleLag_NoLag
    ThrottleLag(ThrottleLagMode),
    /// Custom pedal mapping (pedal % → throttle %).
    /// Key: FlashOpt_PedalMapping, FlashOpt_PedalMapIn
    PedalMapping {
        /// Pedal map selection or custom curve index.
        map_index: u8,
    },

    // ── Idle & launch ────────────────────────────────────────────────
    /// Minimum idle RPM override.
    /// Key: FlashOpt_IdleRPMTitle, FlashOpt_IdleRPMDesc
    IdleRpm { rpm: u16 },
    /// Launch control RPM (6MT manual).
    /// Key: FlashOpt_LaunchRPMTitle, FlashOpt_LaunchRPMDesc
    LaunchRpm {
        rpm: u16,
        min_speed: u8,
        max_speed: u8,
        min_rpm: u16,
        max_rpm: u16,
    },
    /// Rev match mode selection (per drive mode).
    /// Key: FlashOpt_RevMatch, _RevMatchDSC, _RevMatchEco, _RevMatchSport, _RevMatchSportPlus
    RevMatch(RevMatchMode),

    // ── Transmission & drivability ───────────────────────────────────
    /// Kick-down deactivation (automatic / DCT).
    /// Key: FlashOpt_Kickdown
    KickdownDisable { enabled: bool },
    /// Shift bog fix — removes torque limiter during WOT shifts (6MT).
    /// Key: FlashOpt_ShiftBog
    ShiftBogFix { enabled: bool },
    /// TCU declared torque limiter delete + launch control disable.
    /// Key: FlashOpt_TCULimTitle, FlashOpt_TCULimDesc
    TcuLimiterDelete { enabled: bool },
    /// MSA (Auto Start/Stop) disable.
    /// Key: FlashOpt_MSA
    MsaDisable { enabled: bool },

    // ── Sensors & hardware ───────────────────────────────────────────
    /// 5 bar / T-Map sensor support (boost pressure scaling).
    /// Key: FlashOpt_TMAP
    TmapSensor { enabled: bool },
    /// Fuel high pressure system — HPFP upgrade support (XDI, Dorch, etc.).
    /// Key: FlashOpt_HPFP
    HpfpUpgrade { enabled: bool },
    /// Aftermarket ignition coils (e.g. Eldor).
    /// Key: FlashOpt_IgnitionCoils
    AftermarketIgnitionCoils { enabled: bool },
    /// Aftermarket / upgraded injectors.
    /// Key: FlashOpt_Injectors
    AftermarketInjectors { enabled: bool },
    /// Single bank fueling (for single turbo conversions).
    /// Key: FlashOpt_SingleBankTitle, _SingleBankON1, _SingleBankON2, _SingleBankOFF
    SingleBankFueling(SingleBankMode),
    /// Lambda / throttle oscillation fix (AFR oscillation cure for aftermarket DP).
    /// Key: FlashOpt_OscillationTitle, FlashOpt_OscillationDesc
    OscillationFix { enabled: bool },
    /// NXM oil pressure sensor support.
    /// Key: FlashOpt_NXM, FlashOpt_NXMLowRev
    NxmOilPressure { enabled: bool, low_rev_limit: bool },
    /// ADV O2 sensors / wideband.
    /// Key: FlashOpt_ADVkit (from RE: "ADVkit")
    AdvO2Kit { enabled: bool },
    /// Exhaust configuration (OEM vs aftermarket).
    /// Key: FlashOpt_ExhaustOEM, FlashOpt_ExhaustAftermarket, FlashOpt_ExhaustTitle
    ExhaustSetup(ExhaustSetup),

    // ── Safety & knock ───────────────────────────────────────────────
    /// Port injection + methanol safety (coil cut on over-boost).
    /// Key: FlashOpt_Pisafety
    PiSafetyCoilCut { enabled: bool },
    /// Desensitize the knock tables.
    /// Key: FlashOpt_Knock
    DesensitizeKnock { enabled: bool },
    /// Blink CEL on excessive timing corrections.
    /// Key: FlashOpt_KnockCEL
    KnockCel { enabled: bool },
    /// Wastegate rattle fix (less lag vs less rattle trade-off).
    /// Key: FlashOpt_RattleFix, FlashOpt_Rattle_LessLag, FlashOpt_Rattle_LessRattle
    WastegateRattleFix(RattleFixMode),

    // ── Flash counter ────────────────────────────────────────────────
    /// Flash counter reset / freeze.
    /// Key: FlashOpt_ResetCounter
    FlashCounterReset { action: FlashCounterAction },

    // ── FlexFuel ─────────────────────────────────────────────────────
    /// FlexFuel / ethanol sensor — blend maps and sensor scaling.
    /// Key: FlashOpt_FlexfuelEnable, FlashOpt_FlexECA, FlashOpt_FlexCANBUSECA
    FlexFuel(FlexFuelConfig),

    // ── Per-slot overrides ──────────────────────────────────────────
    /// Per-slot burble overrides (applied on top of base BurbleConfig).
    PerSlotBurble(Vec<SlotBurbleOverride>),
    /// Per-slot power reduction.
    PowerReduction(Vec<PowerReductionPerSlot>),

    // ── HPFP typed ────────────────────────────────────────────────────
    /// HPFP upgrade with type selection.
    HpfpUpgradeTyped(HpfpType),

    // ── MultiMap / map switching ─────────────────────────────────────
    /// Active map slot (MultiMap default).
    /// Key: Map_current, Map_X
    ActiveMapSlot { slot: apex_common::MapSlot },

    // ── Live adjustments (runtime, steering wheel) ───────────────────
    /// Steering wheel button / live adjustment control permissions.
    /// Key: FlashOpt_WheelControlTitle, _WheelControlDesc
    WheelControl(WheelControlConfig),
    /// iDrive power/torque gauge maximum increase.
    /// Key: iDriveGauges
    IDriveGauges { enabled: bool },
    /// Disable radio/iDrive shutoff during mapswitch.
    /// Key: FlashOpt_RadioOffTitle, FlashOpt_RadioOffDesc
    RadioOffDuringMapswitch { disabled: bool },

    // ── 3-port MAC solenoid ──────────────────────────────────────────
    /// 3-port MAC solenoid control (for external wastegate boost control).
    /// Key: FlashOpt_MacSolTitle, FlashOpt_MacSolON, FlashOpt_MacSolOFF
    MacSolenoid { enabled: bool },

    // ── LPG ──────────────────────────────────────────────────────────
    /// LPG (autogas) mode support.
    /// Key: FlashOpt_LPG_Title, FlashOpt_LPG_Desc
    Lpg { enabled: bool },

    // ── Aggro / NLS (no lift shift) ──────────────────────────────────
    /// No-lift shift (6MT WOT shift without lifting throttle).
    /// Key: FlashOpt_NLSTitle, FlashOpt_NLSTDesc
    NoLiftShift { enabled: bool },
    /// Aggro mode — more aggressive tune variant.
    /// Key: FlashOpt_Aggro
    Aggro { enabled: bool },
    /// Standstill launch enablement.
    /// Key: FlashOpt_EnableStandstill
    EnableStandstill { enabled: bool },

}

// ---------------------------------------------------------------------------
// Supporting types
// ---------------------------------------------------------------------------

/// Exhaust burble configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BurbleConfig {
    /// Whether burble is enabled.
    pub enabled: bool,
    /// Burble level.
    pub level: BurbleLevel,
    /// Duration multiplier. Range varies by ROM.
    pub duration: u8,
    /// Duration in sport mode (may differ from comfort).
    pub duration_sport: u8,
    /// Minimum RPM for burble activation.
    pub min_rpm: u16,
    /// Maximum RPM.
    pub max_rpm: u16,
    /// Minimum speed (km/h) for burble activation.
    pub min_speed: u8,
    /// Maximum speed (km/h).
    pub max_speed: u8,
}

/// Burble aggressiveness level (from RE string table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BurbleLevel {
    /// Stock / OEM behavior.
    Oem,
    /// Softer than soft.
    Softer,
    /// Soft pops.
    Soft,
    /// Medium crackle.
    Medium,
    /// Aggressive crackle / pops.
    Hard,
}

/// Antilag modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AntilagMode {
    /// Antilag off.
    Off,
    /// Antilag on (full).
    On,
    /// Burble-tune variant (milder antilag with exhaust pops).
    BurbleTune,
}

/// Variable coolant temperature target modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoolantTargetMode {
    /// Stock coolant target.
    Stock,
    /// Sport target — lower temperature for better performance.
    Sport,
    /// Track target — lowest temperature.
    Track,
}

/// Throttle lag / sensitivity mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThrottleLagMode {
    /// Stock throttle response.
    Stock,
    /// No lag — immediate throttle response.
    NoLag,
    /// Custom sensitivity level (0–100, where 100 = most reactive).
    Custom(u8),
}

/// Rev match mode (per drive mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevMatchMode {
    /// Stock rev match behavior.
    Stock,
    /// Rev match disabled.
    Disabled,
    /// Rev match in DSC mode.
    Dsc,
    /// Rev match in Eco mode.
    Eco,
    /// Rev match in Sport mode.
    Sport,
    /// Rev match in Sport+ mode.
    SportPlus,
}

/// Single bank fueling modes (single turbo conversions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SingleBankMode {
    /// Off — dual bank (stock).
    Off,
    /// Config 1 — bank 1 primary O2 on downpipe, bank 2 removed.
    Config1,
    /// Config 2 — alternate sensor layout.
    Config2,
    /// Config 2 N54-specific — alternate sensor layout for N54 single turbo conversions.
    /// Key: FlashOpt_SingleBankON2N54
    Config2N54,
}

/// Exhaust configuration (OEM vs aftermarket).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExhaustSetup {
    /// Stock / OEM downpipe(s).
    Oem,
    /// Aftermarket downpipe(s).
    Aftermarket,
}

/// Wastegate rattle fix trade-off mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RattleFixMode {
    /// Stock behavior (no fix).
    Stock,
    /// Less rattle (may increase lag slightly).
    LessRattle,
    /// Less lag (may have some rattle).
    LessLag,
}

/// Steering wheel / MHD+ live control permissions.
///
/// Controls which steering wheel buttons are allowed to interact with MHD+
/// features (map switching, antilag, menu system). These map to "Inhibit *"
/// tables in the MHD+ extension region of the calibration. The XDF tables
/// use inverted logic: writing `0x01` **blocks** the control, `0x00` allows it.
///
/// # B58 Gen1 XDF table mapping
///
/// | Field              | XDF table name                           | Address    |
/// |--------------------|------------------------------------------|------------|
/// | `allow_mapswitch`  | `Inhibit Mapswitch Controls`             | `0x7104D5` |
/// | `allow_cruise`     | `Inhibit Steering Wheel Cruise Controls` | `0x7104D0` |
/// | `block_bc`         | `Inhibit BC Button Controls`             | `0x7104D1` |
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WheelControlConfig {
    /// Allow mapswitch via steering wheel buttons.
    ///
    /// When `true`, writes `0x00` to "Inhibit Mapswitch Controls" (allow).
    /// When `false`, writes `0x01` (inhibit — keeps wheel active for antilag only).
    pub allow_mapswitch: bool,
    /// Allow cruise control stalk/button to trigger MHD+ features.
    ///
    /// When `true`, writes `0x00` to "Inhibit Steering Wheel Cruise Controls" (allow).
    /// When `false`, writes `0x01` (inhibit).
    pub allow_cruise: bool,
    /// Block BC (board computer) button from triggering MHD+ features.
    ///
    /// When `true`, writes `0x01` to "Inhibit BC Button Controls" (block).
    /// When `false`, writes `0x00` (allow BC button).
    pub block_bc: bool,
}

/// Flash counter action (reset or freeze).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlashCounterAction {
    /// Reset flash counter to 1.
    Reset,
    /// Freeze flash counter at current value.
    Freeze,
}

/// FlexFuel configuration — ethanol content sensor and blend behavior.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlexFuelConfig {
    /// Whether FlexFuel is enabled.
    pub enabled: bool,
    /// Ethanol content analyzer type.
    pub eca_type: FlexFuelEcaType,
    /// Maximum ethanol content (%). 100 = E100.
    pub max_ethanol_percent: u8,
    /// Enable blend maps (timing, boost, etc. vs ethanol %).
    pub use_blend_maps: bool,
}

/// FlexFuel ethanol content analyzer type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlexFuelEcaType {
    /// Standard ECA sensor (analog).
    Standard,
    /// CANBUS ECA (digital, e.g. Motiv ReFlex).
    CanBus,
}

/// Per-slot burble configuration override.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlotBurbleOverride {
    /// Map slot (1-based).
    pub slot: u8,
    /// Burble duration override for this slot (0 = disabled).
    pub duration: u8,
    /// Burble aggressiveness override for this slot.
    pub aggressiveness: BurbleLevel,
}

/// Per-slot power reduction (HP scaling).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerReductionPerSlot {
    /// Map slot (1-based).
    pub slot: u8,
    /// Power percentage (100 = full power, 50 = half, etc.).
    pub power_percent: u8,
}

/// HPFP (high-pressure fuel pump) upgrade type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HpfpType {
    /// XDI HPFP upgrade.
    Xdi,
    /// Dorch HPFP upgrade.
    Dorch,
    /// Nostrum HPFP upgrade.
    Nostrum,
    /// Generic / unspecified HPFP upgrade.
    Generic,
}

// ---------------------------------------------------------------------------
// Flash option validation
// ---------------------------------------------------------------------------

/// Describes why a flash option cannot be applied to the current tune/map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlashOptionConflict {
    /// Boost per gear is already baked into the custom tune.
    /// Applying it again via flash options would double the effect.
    /// Key: FlashOpt_BPGInTune
    BoostPerGearAlreadyInTune,
    /// FlexFuel is only available on pump gas OTS maps.
    /// Key: FlashOpt_FlexOnlyPump
    FlexFuelOnlyPumpMaps,
    /// FlexFuel is only available on MHD+ MultiMap or custom tuner maps.
    /// Key: FlashOpt_FlexOnlyMultimapOrTuner
    FlexFuelOnlyMultimapOrTuner,
    /// The Motiv ReFlex CANBUS ECA is already configured in the custom tune.
    /// Key: FlashOpt_FlexReflexSetInTune
    ReflexAlreadyConfiguredInTune,
    /// A MultiMap flash is required for this feature.
    /// Key: Map_NeedMultimap
    MultiMapRequired,
    /// This option is not compatible with Backend Flash (BEF) maps.
    /// Key: FlashOpt_NotForBEF
    NotCompatibleWithBef,
}

impl std::fmt::Display for FlashOptionConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BoostPerGearAlreadyInTune => {
                write!(f, "Contact your tuner, map already has boost per gear.")
            }
            Self::FlexFuelOnlyPumpMaps => {
                write!(f, "FlexFuel available for OTS pump gas maps only.")
            }
            Self::FlexFuelOnlyMultimapOrTuner => {
                write!(f, "FlexFuel available for OTS MHD+ MultiMap only.")
            }
            Self::ReflexAlreadyConfiguredInTune => {
                write!(f, "Motiv ReFlex has been configured as the CANBUS ECA in your custom tune.")
            }
            Self::MultiMapRequired => {
                write!(f, "Flash a MultiMap to have access to this feature.")
            }
            Self::NotCompatibleWithBef => {
                write!(f, "This option is not compatible with Backend Flash maps.")
            }
        }
    }
}

/// Context about the current tune/map, used to validate flash option applicability.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TuneContext {
    /// Whether the loaded tune is an OTS (off-the-shelf) map.
    pub is_ots: bool,
    /// Whether the loaded tune is a Backend Flash (BEF / JB4) map.
    pub is_bef: bool,
    /// Whether the loaded tune is a custom (third-party tuner) map.
    pub is_custom_tune: bool,
    /// Whether the tune already has boost-per-gear tables baked in.
    pub has_bpg_in_tune: bool,
    /// Whether the tune already has the Motiv ReFlex CANBUS ECA configured.
    pub has_reflex_in_tune: bool,
    /// Whether a MultiMap has been flashed.
    pub is_multimap: bool,
    /// Whether all map slots are pump gas (no ethanol OTS maps).
    pub all_slots_pump_gas: bool,
}

impl Default for TuneContext {
    fn default() -> Self {
        Self {
            is_ots: false,
            is_bef: false,
            is_custom_tune: false,
            has_bpg_in_tune: false,
            has_reflex_in_tune: false,
            is_multimap: false,
            all_slots_pump_gas: true,
        }
    }
}

/// Validate a flash option against the current tune context.
///
/// Returns a list of conflicts. An empty list means the option is valid.
pub fn validate_option(opt: &FlashOption, ctx: &TuneContext) -> Vec<FlashOptionConflict> {
    let mut conflicts = Vec::new();

    match opt {
        FlashOption::BoostPerGear { .. } if ctx.has_bpg_in_tune => {
            conflicts.push(FlashOptionConflict::BoostPerGearAlreadyInTune);
        }

        FlashOption::FlexFuel(cfg) if cfg.enabled => {
            if ctx.is_ots && !ctx.all_slots_pump_gas {
                conflicts.push(FlashOptionConflict::FlexFuelOnlyPumpMaps);
            }
            if ctx.is_ots && !ctx.is_multimap && !ctx.is_custom_tune {
                conflicts.push(FlashOptionConflict::FlexFuelOnlyMultimapOrTuner);
            }
            if cfg.eca_type == FlexFuelEcaType::CanBus && ctx.has_reflex_in_tune {
                conflicts.push(FlashOptionConflict::ReflexAlreadyConfiguredInTune);
            }
        }

        FlashOption::ActiveMapSlot { .. }
        | FlashOption::PerSlotBurble(_)
        | FlashOption::PowerReduction(_)
            if !ctx.is_multimap =>
        {
            conflicts.push(FlashOptionConflict::MultiMapRequired);
        }

        FlashOption::WheelControl(_) | FlashOption::RadioOffDuringMapswitch { .. }
            if !ctx.is_multimap =>
        {
            conflicts.push(FlashOptionConflict::MultiMapRequired);
        }

        _ => {}
    }

    if ctx.is_bef {
        let bef_incompatible = matches!(
            opt,
            FlashOption::Antilag(_)
                | FlashOption::BoostPerGear { .. }
                | FlashOption::TorquePerGear { .. }
                | FlashOption::WheelControl(_)
                | FlashOption::ActiveMapSlot { .. }
                | FlashOption::PerSlotBurble(_)
                | FlashOption::PowerReduction(_)
        );
        if bef_incompatible {
            conflicts.push(FlashOptionConflict::NotCompatibleWithBef);
        }
    }

    conflicts
}

/// Validate all flash options and return any conflicts found.
///
/// Returns an empty vec if all options are valid for the current tune context.
/// Check for inter-option conflicts that are independent of tune context.
///
/// Returns an error if conflicting options are found.
pub fn check_option_conflicts(options: &[FlashOption]) -> Result<(), apex_common::CanaryError> {
    let has_boost_per_gear = options.iter().any(|o| matches!(o, FlashOption::BoostPerGear { .. }));
    let has_torque_per_gear = options.iter().any(|o| matches!(o, FlashOption::TorquePerGear { .. }));
    if has_boost_per_gear && has_torque_per_gear {
        return Err(apex_common::CanaryError::OptionPatchNotImplemented {
            option_name: "BoostPerGear and TorquePerGear cannot be used together \
                          (both write to Maximum Clutch Torque per Gear table)"
                .into(),
        });
    }

    let has_hard_burble = options.iter().any(|o| matches!(o, FlashOption::Burble(cfg) if cfg.level == BurbleLevel::Hard));
    let has_startup_roar = options.iter().any(|o| matches!(o, FlashOption::StartupRoar { .. }));
    if has_hard_burble && has_startup_roar {
        return Err(apex_common::CanaryError::OptionPatchNotImplemented {
            option_name: "Burble(Hard) and StartupRoar both write to the Codeword Sound table and cannot be combined".into(),
        });
    }

    Ok(())
}

pub fn validate_all_options(
    options: &[FlashOption],
    ctx: &TuneContext,
) -> Vec<(usize, FlashOptionConflict)> {
    let mut all_conflicts = Vec::new();
    for (i, opt) in options.iter().enumerate() {
        for conflict in validate_option(opt, ctx) {
            all_conflicts.push((i, conflict));
        }
    }
    all_conflicts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_bpg_in_tune_conflict() {
        let ctx = TuneContext {
            has_bpg_in_tune: true,
            ..Default::default()
        };
        let opt = FlashOption::BoostPerGear {
            gear_values: vec![20, 20, 20, 20, 20, 20],
        };
        let conflicts = validate_option(&opt, &ctx);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0], FlashOptionConflict::BoostPerGearAlreadyInTune);
    }

    #[test]
    fn validate_bpg_no_conflict_when_clean() {
        let ctx = TuneContext::default();
        let opt = FlashOption::BoostPerGear {
            gear_values: vec![20, 20, 20, 20, 20, 20],
        };
        assert!(validate_option(&opt, &ctx).is_empty());
    }

    #[test]
    fn validate_flexfuel_pump_only() {
        let ctx = TuneContext {
            is_ots: true,
            all_slots_pump_gas: false,
            ..Default::default()
        };
        let opt = FlashOption::FlexFuel(FlexFuelConfig {
            enabled: true,
            eca_type: FlexFuelEcaType::Standard,
            max_ethanol_percent: 85,
            use_blend_maps: true,
        });
        let conflicts = validate_option(&opt, &ctx);
        assert!(conflicts.contains(&FlashOptionConflict::FlexFuelOnlyPumpMaps));
    }

    #[test]
    fn validate_reflex_already_in_tune() {
        let ctx = TuneContext {
            has_reflex_in_tune: true,
            ..Default::default()
        };
        let opt = FlashOption::FlexFuel(FlexFuelConfig {
            enabled: true,
            eca_type: FlexFuelEcaType::CanBus,
            max_ethanol_percent: 85,
            use_blend_maps: true,
        });
        let conflicts = validate_option(&opt, &ctx);
        assert!(conflicts.contains(&FlashOptionConflict::ReflexAlreadyConfiguredInTune));
    }

    #[test]
    fn validate_multimap_required_for_map_slot() {
        let ctx = TuneContext {
            is_multimap: false,
            ..Default::default()
        };
        let opt = FlashOption::ActiveMapSlot { slot: 2 };
        let conflicts = validate_option(&opt, &ctx);
        assert!(conflicts.contains(&FlashOptionConflict::MultiMapRequired));
    }

    #[test]
    fn validate_multimap_ok_when_present() {
        let ctx = TuneContext {
            is_multimap: true,
            ..Default::default()
        };
        let opt = FlashOption::ActiveMapSlot { slot: 2 };
        assert!(validate_option(&opt, &ctx).is_empty());
    }

    #[test]
    fn validate_bef_incompatible_options() {
        let ctx = TuneContext {
            is_bef: true,
            ..Default::default()
        };
        let opt = FlashOption::Antilag(AntilagMode::On);
        let conflicts = validate_option(&opt, &ctx);
        assert!(conflicts.contains(&FlashOptionConflict::NotCompatibleWithBef));
    }

    #[test]
    fn validate_bef_compatible_options() {
        let ctx = TuneContext {
            is_bef: true,
            ..Default::default()
        };
        let opt = FlashOption::VmaxRemoval { enabled: true };
        assert!(validate_option(&opt, &ctx).is_empty());
    }

    #[test]
    fn validate_all_returns_indexed_conflicts() {
        let ctx = TuneContext {
            has_bpg_in_tune: true,
            is_multimap: false,
            ..Default::default()
        };
        let opts = vec![
            FlashOption::VmaxRemoval { enabled: true },
            FlashOption::BoostPerGear { gear_values: vec![20] },
            FlashOption::ActiveMapSlot { slot: 2 },
        ];
        let conflicts = validate_all_options(&opts, &ctx);
        assert_eq!(conflicts.len(), 2);
        assert_eq!(conflicts[0].0, 1); // BPG at index 1
        assert_eq!(conflicts[1].0, 2); // MultiMap at index 2
    }

    #[test]
    fn conflict_display_messages() {
        assert!(format!("{}", FlashOptionConflict::BoostPerGearAlreadyInTune)
            .contains("already has boost per gear"));
        assert!(format!("{}", FlashOptionConflict::FlexFuelOnlyPumpMaps)
            .contains("pump gas maps only"));
        assert!(format!("{}", FlashOptionConflict::MultiMapRequired)
            .contains("MultiMap"));
        assert!(format!("{}", FlashOptionConflict::NotCompatibleWithBef)
            .contains("Backend Flash"));
    }

    #[test]
    fn single_bank_n54_variant_exists() {
        let mode = SingleBankMode::Config2N54;
        let json = serde_json::to_string(&mode).unwrap();
        let decoded: SingleBankMode = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, SingleBankMode::Config2N54);
    }

    #[test]
    fn tune_context_default_is_clean() {
        let ctx = TuneContext::default();
        assert!(!ctx.is_ots);
        assert!(!ctx.is_bef);
        assert!(!ctx.is_custom_tune);
        assert!(!ctx.has_bpg_in_tune);
        assert!(!ctx.has_reflex_in_tune);
        assert!(!ctx.is_multimap);
        assert!(ctx.all_slots_pump_gas);
    }
}
