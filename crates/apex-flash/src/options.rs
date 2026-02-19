//! Flash options — per-engine calibration tweaks applied during a flash.
//!
//! Each option modifies specific bytes/tables in the calibration area.
//! The available options depend on the engine family and ROM version.
//!
//! Option list derived from reverse engineering the flasher APK (Common.dll string table):
//! every `FlashOpt_*` key maps to one variant below.
//!
use serde::{Deserialize, Serialize};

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
    ExhaustFlap(ExhaustFlapMode),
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

/// Exhaust flap control modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExhaustFlapMode {
    /// Stock behavior -- ECU controls flap based on load/RPM.
    Stock,
    /// Force closed -- flap permanently closed regardless of drive mode.
    ForceClosed,
    /// Force open -- flap permanently open regardless of drive mode.
    ForceOpen,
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

/// Steering wheel / live control configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WheelControlConfig {
    /// Allow mapswitch via steering wheel.
    pub allow_mapswitch: bool,
    /// Allow wheel button controls (general).
    pub allow_wheel: bool,
    /// Allow cruise control button.
    pub allow_cruise: bool,
    /// Block BC (board computer) button.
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
