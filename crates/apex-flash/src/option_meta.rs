//! Flash option metadata — describes UI control types, valid ranges, and constraints
//! for every flash option.
//!
//! The app layer uses these descriptors to render the correct controls (toggles,
//! sliders, radio groups, per-gear arrays) without hardcoding knowledge of each
//! option. This matches the MHD approach where `FlashOpt_*Title`, `FlashOpt_*Desc`,
//! per-gear fields (`FlashOpt_1st` through `FlashOpt_6th`), and Syncfusion UI
//! components (Sliders, RadioButtons, etc.) describe the form layout.

use apex_common::EngineFamily;
use serde::{Deserialize, Serialize};

/// UI control type for rendering a flash option.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControlType {
    /// Simple on/off toggle.
    Toggle,
    /// Slider with min/max/step and a unit label.
    Slider {
        min: i32,
        max: i32,
        step: i32,
        unit: &'static str,
    },
    /// Mutually exclusive radio group (dropdown/segmented control).
    RadioGroup { choices: Vec<RadioChoice> },
    /// Numeric input with min/max bounds.
    IntegerInput {
        min: i32,
        max: i32,
        unit: &'static str,
    },
    /// Per-gear value array (renders N input fields, one per gear).
    PerGearArray {
        gear_count: u8,
        min: i32,
        max: i32,
        unit: &'static str,
    },
    /// Compound option with multiple sub-fields.
    Compound { fields: Vec<OptionField> },
}

/// A single choice in a radio group.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadioChoice {
    /// Machine-readable identifier (e.g. "oem", "sport", "track").
    pub id: &'static str,
    /// Human-readable label (e.g. "Sport", "Track").
    pub label: &'static str,
}

/// A sub-field within a compound option.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionField {
    /// Machine-readable field identifier (e.g. "duration", "min_rpm").
    pub id: &'static str,
    /// Human-readable label.
    pub label: &'static str,
    /// Control type for this sub-field.
    pub control: ControlType,
}

/// Category/section header for grouping options in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlashOptionCategory {
    /// "Flash Options" — general section.
    General,
    /// Exhaust & sound options.
    ExhaustSound,
    /// Performance / limiters.
    PowerTraction,
    /// Throttle & pedal.
    Throttle,
    /// Idle & launch control.
    IdleLaunch,
    /// Transmission.
    Transmission,
    /// Hardware / sensors.
    Hardware,
    /// Safety & knock.
    SafetyKnock,
    /// FlexFuel.
    FlexFuel,
    /// MHD+ Suite (live adjustments, steering wheel).
    MhdPlusSuite,
    /// Flash counter.
    FlashCounter,
    /// Misc / other.
    Other,
}

impl std::fmt::Display for FlashOptionCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::General => write!(f, "Flash Options"),
            Self::ExhaustSound => write!(f, "Exhaust & Sound"),
            Self::PowerTraction => write!(f, "Power / Traction"),
            Self::Throttle => write!(f, "Throttle"),
            Self::IdleLaunch => write!(f, "Idle / Launch"),
            Self::Transmission => write!(f, "Transmission"),
            Self::Hardware => write!(f, "Hardware"),
            Self::SafetyKnock => write!(f, "Safety / Knock"),
            Self::FlexFuel => write!(f, "FlexFuel"),
            Self::MhdPlusSuite => write!(f, "MHD+ Suite"),
            Self::FlashCounter => write!(f, "Flash Counter"),
            Self::Other => write!(f, "Other"),
        }
    }
}

/// Which transmissions an option applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransmissionFilter {
    /// Available on all transmissions.
    All,
    /// Manual only (6MT).
    ManualOnly,
    /// Automatic/DCT only (8AT, 7DCT).
    AutomaticOnly,
}

/// Complete metadata descriptor for a single flash option.
///
/// Provides everything the app layer needs to render the option in the UI:
/// title, description, control type, valid ranges, category, and constraints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashOptionDescriptor {
    /// Machine-readable option identifier (matches the `FlashOption` variant name).
    pub id: &'static str,
    /// Human-readable title (from MHD `FlashOpt_*Title` strings).
    pub title: &'static str,
    /// Human-readable description (from MHD `FlashOpt_*Desc` strings).
    pub description: &'static str,
    /// Category/section header for grouping in the UI.
    pub category: FlashOptionCategory,
    /// UI control type and valid ranges.
    pub control: ControlType,
    /// Transmission filter — which transmissions this option applies to.
    pub transmission: TransmissionFilter,
    /// Engine families this option is available for.
    /// Empty means available for all families.
    pub engine_families: Vec<EngineFamily>,
    /// Whether this option requires a MultiMap to be flashed.
    pub requires_multimap: bool,
    /// Optional warning text shown before enabling.
    pub warning: Option<&'static str>,
    /// Whether this option has per-map-slot overrides.
    pub per_slot: bool,
}

/// Returns the full catalog of flash option descriptors.
///
/// The app layer calls this once to build the options screen. Each descriptor
/// tells the UI what control to render, what valid ranges are, and what
/// constraints apply. The order of descriptors matches the MHD option screen
/// layout (grouped by category).
pub fn all_option_descriptors() -> Vec<FlashOptionDescriptor> {
    vec![
        // ── Exhaust & Sound ─────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "Burble",
            title: "Exhaust Burble",
            description: "Exhaust crackle/pop on overrun. Configure level, duration, and RPM/speed range.",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::Compound {
                fields: vec![
                    OptionField {
                        id: "enabled",
                        label: "Enable Burble",
                        control: ControlType::Toggle,
                    },
                    OptionField {
                        id: "level",
                        label: "Burble Level",
                        control: ControlType::RadioGroup {
                            choices: vec![
                                RadioChoice { id: "oem", label: "OEM" },
                                RadioChoice { id: "softer", label: "Softer" },
                                RadioChoice { id: "soft", label: "Soft" },
                                RadioChoice { id: "medium", label: "Medium" },
                                RadioChoice { id: "hard", label: "Hard" },
                            ],
                        },
                    },
                    OptionField {
                        id: "duration",
                        label: "Duration",
                        control: ControlType::Slider { min: 0, max: 255, step: 1, unit: "" },
                    },
                    OptionField {
                        id: "duration_sport",
                        label: "Duration (Sport)",
                        control: ControlType::Slider { min: 0, max: 255, step: 1, unit: "" },
                    },
                    OptionField {
                        id: "min_rpm",
                        label: "Min RPM",
                        control: ControlType::IntegerInput { min: 0, max: 7000, unit: "RPM" },
                    },
                    OptionField {
                        id: "max_rpm",
                        label: "Max RPM",
                        control: ControlType::IntegerInput { min: 0, max: 7000, unit: "RPM" },
                    },
                    OptionField {
                        id: "min_speed",
                        label: "Min Speed",
                        control: ControlType::IntegerInput { min: 0, max: 255, unit: "km/h" },
                    },
                    OptionField {
                        id: "max_speed",
                        label: "Max Speed",
                        control: ControlType::IntegerInput { min: 0, max: 255, unit: "km/h" },
                    },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: true,
        },
        FlashOptionDescriptor {
            id: "ColdStartReduction",
            title: "Cold Start Reduction",
            description: "Reduce exhaust noise during cold start.",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "ExhaustFlap",
            title: "Exhaust Flap",
            description: "Control the exhaust valve flap behavior.",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "oem", label: "OEM (stock)" },
                    RadioChoice { id: "force_open", label: "Always Open" },
                    RadioChoice { id: "force_closed", label: "Always Closed" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "StartupRoar",
            title: "Startup Roar",
            description: "Aggressive engine sound at startup.",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "OpfDelete",
            title: "OPF Delete",
            description: "Particulate filter overrun deactivation.",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![EngineFamily::B58],
            requires_multimap: false,
            warning: Some("For off-road use only."),
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "ShutterFlaps",
            title: "Shutter Flaps",
            description: "Intake manifold shutter flap override.",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "ShiftBrap",
            title: "Shift Brap",
            description: "Improves 8AT shift speed and adds a brap shift noise during full throttle shifts.",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::AutomaticOnly,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "EnableStandstill",
            title: "Standstill Burble",
            description: "Enable burble at standstill (launch mode).",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "ExhaustSetup",
            title: "Exhaust Configuration",
            description: "Select downpipe type for correct sensor calibration.",
            category: FlashOptionCategory::ExhaustSound,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "oem", label: "Stock DP(s)" },
                    RadioChoice { id: "aftermarket", label: "Aftermarket DP(s)" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },

        // ── Performance / Traction ──────────────────────────────────────
        FlashOptionDescriptor {
            id: "VmaxRemoval",
            title: "Vmax Removal",
            description: "Remove the top speed (VMAX) limiter.",
            category: FlashOptionCategory::PowerTraction,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "BoostPerGear",
            title: "Boost Per Gear",
            description: "Max. PSI boost target per gear (0 to deactivate).",
            category: FlashOptionCategory::PowerTraction,
            control: ControlType::PerGearArray { gear_count: 6, min: 0, max: 30, unit: "PSI" },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "TorquePerGear",
            title: "Torque Per Gear",
            description: "Max. load target per gear (0 to deactivate). 100 = stock.",
            category: FlashOptionCategory::PowerTraction,
            control: ControlType::PerGearArray { gear_count: 6, min: 0, max: 100, unit: "%" },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "CoolantTarget",
            title: "Coolant Target",
            description: "Set the target coolant temperature mode.",
            category: FlashOptionCategory::PowerTraction,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "stock", label: "Stock" },
                    RadioChoice { id: "sport", label: "Sport" },
                    RadioChoice { id: "track", label: "Track" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "Air2WaterCooling",
            title: "Air-to-Water Cooling",
            description: "Intercooler sport cooling mode.",
            category: FlashOptionCategory::PowerTraction,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![EngineFamily::B58, EngineFamily::S58],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "Antilag",
            title: "Antilag",
            description: "Launch control anti-lag system.",
            category: FlashOptionCategory::PowerTraction,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "off", label: "Off" },
                    RadioChoice { id: "on", label: "Full Antilag" },
                    RadioChoice { id: "burble_tune", label: "Burble Tune" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "Aggro",
            title: "Aggro Mode",
            description: "More aggressive tune variant.",
            category: FlashOptionCategory::PowerTraction,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "PowerReduction",
            title: "Power Reduction (Per Slot)",
            description: "Reduce horsepower per map slot (useful for valet/cruise).",
            category: FlashOptionCategory::PowerTraction,
            control: ControlType::Slider { min: 0, max: 100, step: 5, unit: "%" },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: true,
            warning: None,
            per_slot: true,
        },

        // ── Throttle ────────────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "LinearThrottle",
            title: "Linear Throttle",
            description: "Apply a linear throttle mapping.",
            category: FlashOptionCategory::Throttle,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "ThrottleLag",
            title: "Throttle Lag",
            description: "Adjust throttle response delay.",
            category: FlashOptionCategory::Throttle,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "stock", label: "Stock" },
                    RadioChoice { id: "no_lag", label: "No Lag" },
                    RadioChoice { id: "custom", label: "Custom" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "ThrottleLagCustom",
            title: "Throttle Sensitivity",
            description: "Custom throttle sensitivity (0 = stock, 100 = most reactive).",
            category: FlashOptionCategory::Throttle,
            control: ControlType::Slider { min: 0, max: 100, step: 1, unit: "%" },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "PedalMapping",
            title: "Pedal Mapping",
            description: "Custom throttle pedal mapping.",
            category: FlashOptionCategory::Throttle,
            control: ControlType::IntegerInput { min: 0, max: 5, unit: "map" },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },

        // ── Idle / Launch ───────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "IdleRpm",
            title: "Idle RPM",
            description: "Adjust vehicle idle RPM. Raise idle to reduce clutch chatter.",
            category: FlashOptionCategory::IdleLaunch,
            control: ControlType::Slider { min: 600, max: 1200, step: 50, unit: "RPM" },
            transmission: TransmissionFilter::ManualOnly,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "LaunchRpm",
            title: "Launch Control RPM",
            description: "Set the launch control RPM and activation window.",
            category: FlashOptionCategory::IdleLaunch,
            control: ControlType::Compound {
                fields: vec![
                    OptionField {
                        id: "rpm",
                        label: "Launch RPM",
                        control: ControlType::Slider { min: 2000, max: 5500, step: 100, unit: "RPM" },
                    },
                    OptionField {
                        id: "min_speed",
                        label: "Min Speed",
                        control: ControlType::IntegerInput { min: 0, max: 30, unit: "km/h" },
                    },
                    OptionField {
                        id: "max_speed",
                        label: "Max Speed",
                        control: ControlType::IntegerInput { min: 0, max: 50, unit: "km/h" },
                    },
                    OptionField {
                        id: "min_rpm",
                        label: "Min RPM",
                        control: ControlType::IntegerInput { min: 1000, max: 5000, unit: "RPM" },
                    },
                    OptionField {
                        id: "max_rpm",
                        label: "Max RPM",
                        control: ControlType::IntegerInput { min: 2000, max: 7000, unit: "RPM" },
                    },
                ],
            },
            transmission: TransmissionFilter::ManualOnly,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "RevMatch",
            title: "Rev Match",
            description: "Rev match behavior per drive mode.",
            category: FlashOptionCategory::IdleLaunch,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "stock", label: "Stock" },
                    RadioChoice { id: "disabled", label: "Disabled" },
                    RadioChoice { id: "dsc", label: "DSC" },
                    RadioChoice { id: "eco", label: "Eco" },
                    RadioChoice { id: "sport", label: "Sport" },
                    RadioChoice { id: "sport_plus", label: "Sport+" },
                ],
            },
            transmission: TransmissionFilter::ManualOnly,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "NoLiftShift",
            title: "No-Lift Shift",
            description: "Allows 6MT cars to WOT shift without lifting off the throttle. Shifts must be WOT and above the minimum RPM.",
            category: FlashOptionCategory::IdleLaunch,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::ManualOnly,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },

        // ── Transmission ────────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "KickdownDisable",
            title: "Kickdown Disable",
            description: "Disable automatic kickdown on full throttle.",
            category: FlashOptionCategory::Transmission,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::AutomaticOnly,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "ShiftBogFix",
            title: "Shift Bog Fix",
            description: "Remove torque limiter during WOT shifts (6MT).",
            category: FlashOptionCategory::Transmission,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::ManualOnly,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "TcuLimiterDelete",
            title: "TCU Limiter Delete",
            description: "Removes the TCU declared torque limiters and disables launch control. This is a special option ONLY for custom tunes if you don't have xHP.",
            category: FlashOptionCategory::Transmission,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::AutomaticOnly,
            engine_families: vec![],
            requires_multimap: false,
            warning: Some("Only for custom tunes without xHP."),
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "MsaDisable",
            title: "MSA Disable",
            description: "Disable Auto Start/Stop.",
            category: FlashOptionCategory::Transmission,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },

        // ── Hardware ────────────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "TmapSensor",
            title: "TMAP Sensor",
            description: "5-bar boost pressure sensor scaling.",
            category: FlashOptionCategory::Hardware,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "HpfpUpgrade",
            title: "HPFP Upgrade",
            description: "Fuel high pressure system upgrade.",
            category: FlashOptionCategory::Hardware,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "HpfpUpgradeTyped",
            title: "HPFP Type",
            description: "Select your HPFP upgrade model.",
            category: FlashOptionCategory::Hardware,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "generic", label: "Generic" },
                    RadioChoice { id: "xdi", label: "XDI" },
                    RadioChoice { id: "dorch", label: "Dorch" },
                    RadioChoice { id: "nostrum", label: "Nostrum" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "AftermarketIgnitionCoils",
            title: "Ignition Coils",
            description: "Aftermarket ignition coil dwell adjustment.",
            category: FlashOptionCategory::Hardware,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "AftermarketInjectors",
            title: "Injectors",
            description: "Aftermarket/upgraded injector support.",
            category: FlashOptionCategory::Hardware,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "SingleBankFueling",
            title: "Single Bank Fueling",
            description: "For single turbo converted cars only!",
            category: FlashOptionCategory::Hardware,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "off", label: "Off (Dual Bank)" },
                    RadioChoice { id: "config1", label: "Config 1" },
                    RadioChoice { id: "config2", label: "Config 2" },
                    RadioChoice { id: "config2_n54", label: "Config 2 (N54)" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: Some("For single turbo converted cars only!"),
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "OscillationFix",
            title: "Lambda / Throttle Oscillation Fix",
            description: "Cures the AFR oscillation some vehicles experience with aftermarket DP(s).",
            category: FlashOptionCategory::Hardware,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "NxmOilPressure",
            title: "NXM Oil Pressure Sensor",
            description: "Nexsys Motorsport Oil Pressure Sensor support.",
            category: FlashOptionCategory::Hardware,
            control: ControlType::Compound {
                fields: vec![
                    OptionField {
                        id: "enabled",
                        label: "Enable NXM Sensor",
                        control: ControlType::Toggle,
                    },
                    OptionField {
                        id: "low_rev_limit",
                        label: "Low Rev Limit for Critical Oil Pressure",
                        control: ControlType::Toggle,
                    },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "AdvO2Kit",
            title: "ADV O2 Kit",
            description: "ADV wideband O2 sensor kit. OEM sensors are highly recommended!",
            category: FlashOptionCategory::Hardware,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: Some("OEM sensors are highly recommended!"),
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "MacSolenoid",
            title: "3-Port MAC Solenoid",
            description: "Outputs WGDC on a new DME pin with appropriate frequency for 3-port / 4-port MAC solenoids. NOTE: Single rear O2 sensor configuration required!",
            category: FlashOptionCategory::Hardware,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: Some("Single rear O2 sensor configuration required!"),
            per_slot: false,
        },

        // ── Safety / Knock ──────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "PiSafetyCoilCut",
            title: "PI Safety (Coil Cut)",
            description: "Port injection and meth safety (coil cut on over-boost).",
            category: FlashOptionCategory::SafetyKnock,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "DesensitizeKnock",
            title: "Knock Desensitize",
            description: "Desensitize the knock tables.",
            category: FlashOptionCategory::SafetyKnock,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "KnockCel",
            title: "Knock CEL",
            description: "Blink CEL on excessive timing corrections.",
            category: FlashOptionCategory::SafetyKnock,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "WastegateRattleFix",
            title: "Wastegate Rattle Fix",
            description: "Turbo wastegate rattle fix trade-off.",
            category: FlashOptionCategory::SafetyKnock,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "stock", label: "Stock" },
                    RadioChoice { id: "less_rattle", label: "Less Rattle" },
                    RadioChoice { id: "less_lag", label: "Less Lag" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![EngineFamily::N55],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },

        // ── Flash Counter ───────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "FlashCounterReset",
            title: "Flash Counter",
            description: "Reset and freeze flash counter to 1.",
            category: FlashOptionCategory::FlashCounter,
            control: ControlType::RadioGroup {
                choices: vec![
                    RadioChoice { id: "reset", label: "Reset to 1" },
                    RadioChoice { id: "freeze", label: "Freeze" },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },

        // ── FlexFuel ────────────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "FlexFuel",
            title: "FlexFuel / Ethanol",
            description: "Enable FlexFuel with ethanol content analyzer.",
            category: FlashOptionCategory::FlexFuel,
            control: ControlType::Compound {
                fields: vec![
                    OptionField {
                        id: "enabled",
                        label: "Enable FlexFuel",
                        control: ControlType::Toggle,
                    },
                    OptionField {
                        id: "eca_type",
                        label: "ECA Type",
                        control: ControlType::RadioGroup {
                            choices: vec![
                                RadioChoice { id: "standard", label: "Standard ECA" },
                                RadioChoice { id: "canbus", label: "CANBUS ECA (Motiv ReFlex)" },
                            ],
                        },
                    },
                    OptionField {
                        id: "max_ethanol_percent",
                        label: "Max Ethanol",
                        control: ControlType::Slider { min: 0, max: 100, step: 5, unit: "%" },
                    },
                    OptionField {
                        id: "use_blend_maps",
                        label: "Use Blend Maps",
                        control: ControlType::Toggle,
                    },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },

        // ── MHD+ Suite ──────────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "ActiveMapSlot",
            title: "Active Map Slot",
            description: "Default map slot for MultiMap.",
            category: FlashOptionCategory::MhdPlusSuite,
            control: ControlType::IntegerInput { min: 1, max: 4, unit: "slot" },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: true,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "WheelControl",
            title: "Steering Wheel Controls",
            description: "Selectively allow the various methods of controlling MHD+ features.",
            category: FlashOptionCategory::MhdPlusSuite,
            control: ControlType::Compound {
                fields: vec![
                    OptionField {
                        id: "allow_mapswitch",
                        label: "Allow Mapswitch",
                        control: ControlType::Toggle,
                    },
                    OptionField {
                        id: "allow_cruise",
                        label: "Allow Cruise Control",
                        control: ControlType::Toggle,
                    },
                    OptionField {
                        id: "block_bc",
                        label: "Block BC Button",
                        control: ControlType::Toggle,
                    },
                ],
            },
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: true,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "IDriveGauges",
            title: "iDrive Gauges",
            description: "Enable performance gauges for mapswitch in iDrive.",
            category: FlashOptionCategory::MhdPlusSuite,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
        FlashOptionDescriptor {
            id: "RadioOffDuringMapswitch",
            title: "Radio Off During Mapswitch",
            description: "Disable automatic shutoff of radio/iDrive during mapswitch.",
            category: FlashOptionCategory::MhdPlusSuite,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: true,
            warning: None,
            per_slot: false,
        },

        // ── Other ───────────────────────────────────────────────────────
        FlashOptionDescriptor {
            id: "Lpg",
            title: "LPG Mode",
            description: "LPG (autogas) mode support.",
            category: FlashOptionCategory::Other,
            control: ControlType::Toggle,
            transmission: TransmissionFilter::All,
            engine_families: vec![],
            requires_multimap: false,
            warning: None,
            per_slot: false,
        },
    ]
}

/// Filter descriptors by engine family and transmission type.
pub fn available_options(
    engine: EngineFamily,
    is_manual: bool,
    is_multimap: bool,
) -> Vec<FlashOptionDescriptor> {
    all_option_descriptors()
        .into_iter()
        .filter(|d| {
            if !d.engine_families.is_empty() && !d.engine_families.contains(&engine) {
                return false;
            }
            match d.transmission {
                TransmissionFilter::All => {}
                TransmissionFilter::ManualOnly if !is_manual => return false,
                TransmissionFilter::AutomaticOnly if is_manual => return false,
                _ => {}
            }
            if d.requires_multimap && !is_multimap {
                return false;
            }
            true
        })
        .collect()
}

/// Get descriptors grouped by category, in display order.
pub fn options_by_category(
    engine: EngineFamily,
    is_manual: bool,
    is_multimap: bool,
) -> Vec<(FlashOptionCategory, Vec<FlashOptionDescriptor>)> {
    let available = available_options(engine, is_manual, is_multimap);
    let category_order = [
        FlashOptionCategory::ExhaustSound,
        FlashOptionCategory::PowerTraction,
        FlashOptionCategory::Throttle,
        FlashOptionCategory::IdleLaunch,
        FlashOptionCategory::Transmission,
        FlashOptionCategory::Hardware,
        FlashOptionCategory::SafetyKnock,
        FlashOptionCategory::FlashCounter,
        FlashOptionCategory::FlexFuel,
        FlashOptionCategory::MhdPlusSuite,
        FlashOptionCategory::Other,
    ];

    let mut groups = Vec::new();
    for cat in &category_order {
        let items: Vec<_> = available.iter().filter(|d| d.category == *cat).cloned().collect();
        if !items.is_empty() {
            groups.push((*cat, items));
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_descriptors_have_unique_ids() {
        let descs = all_option_descriptors();
        let mut ids: Vec<&str> = descs.iter().map(|d| d.id).collect();
        let original_len = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), original_len, "duplicate descriptor IDs found");
    }

    #[test]
    fn all_descriptors_have_non_empty_fields() {
        for d in all_option_descriptors() {
            assert!(!d.id.is_empty(), "descriptor has empty id");
            assert!(!d.title.is_empty(), "descriptor {} has empty title", d.id);
            assert!(!d.description.is_empty(), "descriptor {} has empty description", d.id);
        }
    }

    #[test]
    fn filter_manual_only_excludes_for_auto() {
        let auto_options = available_options(EngineFamily::B58, false, false);
        for d in &auto_options {
            assert_ne!(d.transmission, TransmissionFilter::ManualOnly,
                "manual-only option {} should not appear for automatic", d.id);
        }
    }

    #[test]
    fn filter_auto_only_excludes_for_manual() {
        let manual_options = available_options(EngineFamily::B58, true, false);
        for d in &manual_options {
            assert_ne!(d.transmission, TransmissionFilter::AutomaticOnly,
                "auto-only option {} should not appear for manual", d.id);
        }
    }

    #[test]
    fn multimap_options_excluded_without_multimap() {
        let no_mm = available_options(EngineFamily::B58, true, false);
        for d in &no_mm {
            assert!(!d.requires_multimap,
                "multimap option {} should not appear without multimap", d.id);
        }
    }

    #[test]
    fn multimap_options_included_with_multimap() {
        let with_mm = available_options(EngineFamily::B58, true, true);
        assert!(with_mm.iter().any(|d| d.id == "ActiveMapSlot"),
            "ActiveMapSlot should be available with multimap");
        assert!(with_mm.iter().any(|d| d.id == "WheelControl"),
            "WheelControl should be available with multimap");
    }

    #[test]
    fn categories_are_ordered() {
        let groups = options_by_category(EngineFamily::B58, true, true);
        assert!(!groups.is_empty());
        assert_eq!(groups[0].0, FlashOptionCategory::ExhaustSound);
    }

    #[test]
    fn engine_family_filter_works() {
        let b58 = available_options(EngineFamily::B58, true, false);
        let n55 = available_options(EngineFamily::N55, true, false);

        let b58_has_opf = b58.iter().any(|d| d.id == "OpfDelete");
        let n55_has_opf = n55.iter().any(|d| d.id == "OpfDelete");

        assert!(b58_has_opf, "B58 should have OPF Delete");
        assert!(!n55_has_opf, "N55 should not have OPF Delete");
    }

    #[test]
    fn compound_fields_are_non_empty() {
        for d in all_option_descriptors() {
            if let ControlType::Compound { fields } = &d.control {
                assert!(!fields.is_empty(), "compound option {} has no fields", d.id);
                for f in fields {
                    assert!(!f.id.is_empty(), "field in {} has empty id", d.id);
                    assert!(!f.label.is_empty(), "field {} in {} has empty label", f.id, d.id);
                }
            }
        }
    }

    #[test]
    fn slider_ranges_are_valid() {
        fn check_slider(control: &ControlType, context: &str) {
            match control {
                ControlType::Slider { min, max, step, .. } => {
                    assert!(min < max, "slider {}: min ({}) >= max ({})", context, min, max);
                    assert!(*step > 0, "slider {}: step must be > 0", context);
                }
                ControlType::Compound { fields } => {
                    for f in fields {
                        check_slider(&f.control, &format!("{}.{}", context, f.id));
                    }
                }
                _ => {}
            }
        }
        for d in all_option_descriptors() {
            check_slider(&d.control, d.id);
        }
    }

    #[test]
    fn per_gear_array_ranges_are_valid() {
        for d in all_option_descriptors() {
            if let ControlType::PerGearArray { gear_count, min, max, .. } = &d.control {
                assert!(*gear_count > 0, "per-gear array {} has 0 gears", d.id);
                assert!(min < max, "per-gear array {}: min ({}) >= max ({})", d.id, min, max);
            }
        }
    }

    #[test]
    fn descriptor_serializes_to_json() {
        let descs = all_option_descriptors();
        let json = serde_json::to_string(&descs).expect("serialize");
        assert!(json.contains("\"Burble\""));
        assert!(json.contains("\"Exhaust Burble\""));
        assert!(json.contains("\"Slider\""));
        assert!(json.contains("\"Toggle\""));
        assert!(json.contains("\"RadioGroup\""));
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        assert_eq!(value.as_array().unwrap().len(), descs.len());
    }
}
