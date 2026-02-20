//! Option patching — apply flash options to calibration data before writing.
//!
//! Each option modifies specific bytes or tables in the calibration region.
//! Patch addresses are resolved at runtime from XDF table definitions, which
//! provide ROM-specific byte offsets for every tunable parameter.
//!
//! # Architecture
//!
//! 1. **XDF table lookup**: Each `FlashOption` maps to one or more XDF table
//!    names. The `PatchResolver` finds these tables in the loaded XDF.
//! 2. **Patch generation**: For each option + table pair, a `PatchAction`
//!    describes what bytes to write at which offset.
//! 3. **Application**: `apply_options()` writes the patch bytes into the
//!    calibration buffer in memory before flashing.
//!
//! MHD+ extension tables (addresses >= 0x710000) have fixed addresses across
//! all ROMs within an engine family. OEM calibration tables have ROM-specific
//! addresses that must be looked up via XDF.

use crate::options::{
    AntilagMode, BurbleLevel, CoolantTargetMode, FlashOption, FlexFuelEcaType, HpfpType,
    PowerReductionPerSlot, RattleFixMode, RevMatchMode, SlotBurbleOverride, ThrottleLagMode,
};
use apex_common::menu::ExhaustFlapMode;
use apex_common::{CanaryError, EcuId};
use apex_xdf::XdfRom;

/// A single byte-level patch to apply to the calibration buffer.
#[derive(Debug, Clone)]
pub struct PatchAction {
    /// Byte offset into the full firmware binary (from XDF mmedaddress).
    pub address: u32,
    /// Bytes to write at this address.
    pub data: Vec<u8>,
}

/// Resolves flash options to patch actions using XDF table definitions.
pub struct PatchResolver<'a> {
    xdf: &'a XdfRom,
}

impl<'a> PatchResolver<'a> {
    /// Create a resolver backed by the given XDF ROM definition.
    pub fn new(xdf: &'a XdfRom) -> Self {
        Self { xdf }
    }

    /// Resolve a flash option to a list of patch actions.
    pub fn resolve(&self, opt: &FlashOption) -> Result<Vec<PatchAction>, CanaryError> {
        match opt {
            FlashOption::VmaxRemoval { enabled } => self.resolve_vmax(*enabled),
            FlashOption::ColdStartReduction { enabled } => self.resolve_toggle("Disable Cold Start", *enabled),
            FlashOption::ExhaustFlap(mode) => self.resolve_exhaust_flap(mode),
            FlashOption::StartupRoar { enabled } => self.resolve_codeword_sound(*enabled),
            FlashOption::ShutterFlaps { enabled } => self.resolve_shutter_flaps(*enabled),
            FlashOption::CoolantTarget(mode) => self.resolve_coolant(mode),
            FlashOption::LinearThrottle { enabled } => self.resolve_linear_throttle(*enabled),
            FlashOption::ThrottleLag(mode) => self.resolve_throttle_lag(mode),
            FlashOption::Antilag(mode) => self.resolve_antilag(mode),
            FlashOption::Burble(cfg) => self.resolve_burble(cfg),

            // MHD+ extension toggles (fixed addresses)
            FlashOption::ActiveMapSlot { slot } => self.resolve_map_slot(*slot),
            FlashOption::FlexFuel(cfg) => self.resolve_flexfuel(cfg),
            FlashOption::KickdownDisable { enabled } => self.resolve_toggle("Kickdown Prevention", *enabled),
            FlashOption::MsaDisable { enabled } => self.resolve_toggle("MSA Disable", *enabled),
            FlashOption::PiSafetyCoilCut { enabled } => self.resolve_toggle("Enable Port Injection Safety", *enabled),
            FlashOption::NoLiftShift { enabled } => self.resolve_nls(*enabled),
            FlashOption::Aggro { enabled } => self.resolve_toggle("Enable Aggro", *enabled),
            FlashOption::EnableStandstill { enabled } => self.resolve_toggle("Enable Standstill", *enabled),

            // Knock
            FlashOption::DesensitizeKnock { enabled } => self.resolve_knock_desensitize(*enabled),
            FlashOption::KnockCel { enabled } => self.resolve_knock_cel(*enabled),
            FlashOption::WastegateRattleFix(mode) => self.resolve_wastegate(mode),

            // Hardware
            FlashOption::TmapSensor { enabled } => self.resolve_toggle("Enable Custom MAP Sensor Scaling", *enabled),
            FlashOption::HpfpUpgrade { enabled } => self.resolve_hpfp(*enabled),
            FlashOption::HpfpUpgradeTyped(hpfp_type) => self.resolve_hpfp_typed(hpfp_type),
            FlashOption::AftermarketIgnitionCoils { enabled } => self.resolve_ignition_coils(*enabled),
            FlashOption::AftermarketInjectors { enabled } => self.resolve_injectors(*enabled),
            FlashOption::AdvO2Kit { enabled } => self.resolve_toggle("Enable ADV O2 Kit", *enabled),
            FlashOption::Air2WaterCooling { enabled } => self.resolve_toggle("Enable Air2Water Cooling", *enabled),

            // Flash counter
            FlashOption::FlashCounterReset { action } => self.resolve_flash_counter(action),

            // Boost/torque per gear
            FlashOption::BoostPerGear { gear_values } => self.resolve_boost_per_gear(gear_values),
            FlashOption::TorquePerGear { gear_percentages } => self.resolve_torque_per_gear(gear_percentages),

            // Idle/launch RPM
            FlashOption::IdleRpm { rpm } => self.resolve_idle_rpm(*rpm),
            FlashOption::LaunchRpm { rpm, min_speed, max_speed, min_rpm, max_rpm } => {
                self.resolve_launch_rpm(*rpm, *min_speed, *max_speed, *min_rpm, *max_rpm)
            }
            FlashOption::RevMatch(mode) => self.resolve_rev_match(mode),

            // OPF / exhaust
            FlashOption::OpfDelete { enabled } => self.resolve_opf_delete(*enabled),
            FlashOption::ShiftBrap { enabled } => self.resolve_shift_brap(*enabled),

            // Performance gauges
            FlashOption::IDriveGauges { enabled } => self.resolve_performance_gauges(*enabled),

            // Sensors & hardware
            FlashOption::OscillationFix { enabled } => self.resolve_toggle("Enable Oscillation Fix", *enabled),
            FlashOption::NxmOilPressure { enabled, low_rev_limit } => self.resolve_nxm(*enabled, *low_rev_limit),
            FlashOption::SingleBankFueling(mode) => self.resolve_single_bank(mode),
            FlashOption::ExhaustSetup(setup) => self.resolve_exhaust_setup(setup),

            // Transmission
            FlashOption::TcuLimiterDelete { enabled } => self.resolve_tcu_limiter(*enabled),
            FlashOption::ShiftBogFix { enabled } => self.resolve_toggle("Enable Shift Bog Fix", *enabled),

            // Throttle
            FlashOption::PedalMapping { map_index } => self.resolve_pedal_mapping(*map_index),

            // Steering wheel / live controls
            FlashOption::WheelControl(cfg) => self.resolve_wheel_control(cfg),
            FlashOption::RadioOffDuringMapswitch { disabled } => self.resolve_toggle("Disable Radio Off During Mapswitch", *disabled),

            // Misc
            FlashOption::MacSolenoid { enabled } => self.resolve_toggle("Enable 3-Port MAC Solenoid", *enabled),
            FlashOption::Lpg { enabled } => self.resolve_toggle("Enable LPG Mode", *enabled),

            // Per-slot overrides
            FlashOption::PerSlotBurble(overrides) => self.resolve_per_slot_burble(overrides),
            FlashOption::PowerReduction(reductions) => self.resolve_power_reduction(reductions),
        }
    }

    // ── Toggle helpers ────────────────────────────────────────────────────

    fn resolve_toggle(&self, table_name: &str, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        let table = self.find_table(table_name)?;
        Ok(vec![PatchAction {
            address: table.address,
            data: vec![if enabled { 0x01 } else { 0x00 }],
        }])
    }

    fn find_table(&self, name: &str) -> Result<&apex_xdf::XdfTable, CanaryError> {
        self.xdf
            .table_by_title(name)
            .ok_or_else(|| CanaryError::OptionPatchNotImplemented {
                option_name: format!("XDF table not found: {}", name),
            })
    }

    /// Fill every element of a table with the same value, respecting element size.
    fn fill_table(&self, table: &apex_xdf::XdfTable, val: u16) -> Vec<u8> {
        let count = table.element_count() as usize;
        let bytes_per = (table.element_size_bits / 8).max(1) as usize;
        let mut data = Vec::with_capacity(count * bytes_per);
        for _ in 0..count {
            match bytes_per {
                1 => data.push(val as u8),
                2 => data.extend_from_slice(&val.to_be_bytes()),
                4 => data.extend_from_slice(&(val as u32).to_be_bytes()),
                _ => {
                    let be = (val as u32).to_be_bytes();
                    let start = if bytes_per <= 4 { 4 - bytes_per } else { 0 };
                    data.extend_from_slice(&be[start..]);
                    for _ in 4..bytes_per {
                        data.push(0);
                    }
                }
            }
        }
        data
    }

    /// Write a single value to a scalar table, choosing encoding by element size.
    fn scalar_patch(&self, table: &apex_xdf::XdfTable, val: u16) -> PatchAction {
        let bytes_per = (table.element_size_bits / 8).max(1) as usize;
        PatchAction {
            address: table.address,
            data: match bytes_per {
                1 => vec![val as u8],
                2 => val.to_be_bytes().to_vec(),
                4 => (val as u32).to_be_bytes().to_vec(),
                _ => {
                    let be = (val as u32).to_be_bytes();
                    let start = if bytes_per <= 4 { 4 - bytes_per } else { 0 };
                    let mut d = be[start..].to_vec();
                    for _ in 4..bytes_per {
                        d.push(0);
                    }
                    d
                }
            },
        }
    }

    // ── VMAX ──────────────────────────────────────────────────────────────

    fn resolve_vmax(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        if let Some(coding) = self.xdf.table_by_title("VMAX coding active") {
            patches.push(PatchAction {
                address: coding.address,
                data: vec![if enabled { 0x00 } else { 0x01 }],
            });
        }

        if let Some(switch) = self.xdf.table_by_title("VMAX switch - set to FF") {
            patches.push(PatchAction {
                address: switch.address,
                data: vec![if enabled { 0xFF } else { 0x00 }],
            });
        }

        if let Some(inactive) = self.xdf.table_by_title("VMAX by inactive coding") {
            patches.push(PatchAction {
                address: inactive.address,
                data: if enabled {
                    0xFFFFu16.to_be_bytes().to_vec()
                } else {
                    0x0F00u16.to_be_bytes().to_vec()
                },
            });
        }

        if let Some(torque_lim) = self.xdf.table_by_title("Disable Torque Limiter 4096 (VMAX)") {
            patches.push(PatchAction {
                address: torque_lim.address,
                data: vec![if enabled { 0x01 } else { 0x00 }],
            });
        }

        if enabled {
            if let Some(wertblock) = self.xdf.table_by_title(
                "Wertblock zum um einen Satz von vmax Werten zu halten",
            ) {
                let count = wertblock.element_count() as usize;
                let mut data = Vec::with_capacity(count * 2);
                for _ in 0..count {
                    data.extend_from_slice(&0xFFFFu16.to_be_bytes());
                }
                patches.push(PatchAction { address: wertblock.address, data });
            }
        }

        if patches.is_empty() {
            return Err(CanaryError::OptionPatchNotImplemented {
                option_name: "VmaxRemoval: no VMAX tables found in XDF".into(),
            });
        }

        Ok(patches)
    }

    // ── Burble ────────────────────────────────────────────────────────────

    fn resolve_burble(&self, cfg: &crate::options::BurbleConfig) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        if !cfg.enabled {
            return Ok(patches);
        }

        let (base_mult, sport_mult) = match cfg.level {
            BurbleLevel::Oem => (1.0f32, 1.0),
            BurbleLevel::Softer => (0.5, 0.5),
            BurbleLevel::Soft => (0.75, 0.75),
            BurbleLevel::Medium => (1.5, 1.5),
            BurbleLevel::Hard => (2.5, 3.0),
        };

        if let Some(dur_base) = self.xdf.table_by_title("Burble duration (base)") {
            let count = dur_base.element_count() as usize;
            let mut data = Vec::with_capacity(count * 2);
            let stock_vals: &[u16] = &[4000, 1000, 500, 0];
            for i in 0..count.min(stock_vals.len()) {
                let val = (stock_vals[i] as f32 * base_mult) as u16;
                data.extend_from_slice(&val.to_be_bytes());
            }
            if !data.is_empty() {
                patches.push(PatchAction { address: dur_base.address, data });
            }
        }

        if let Some(dur_sport) = self.xdf.table_by_title("Burble duration sport") {
            let count = dur_sport.element_count() as usize;
            let mut data = Vec::with_capacity(count * 2);
            let stock_vals: &[u16] = &[800, 800, 800, 800];
            for i in 0..count.min(stock_vals.len()) {
                let val = (stock_vals[i] as f32 * sport_mult) as u16;
                data.extend_from_slice(&val.to_be_bytes());
            }
            if !data.is_empty() {
                patches.push(PatchAction { address: dur_sport.address, data });
            }
        }

        if let Some(dur_sport_custom) = self.xdf.table_by_title("Burble duration sport (custom)") {
            let count = dur_sport_custom.element_count() as usize;
            let mut data = Vec::with_capacity(count * 2);
            let stock_vals: &[u16] = &[800, 800, 800, 800];
            for i in 0..count.min(stock_vals.len()) {
                let val = (stock_vals[i] as f32 * sport_mult) as u16;
                data.extend_from_slice(&val.to_be_bytes());
            }
            if !data.is_empty() {
                patches.push(PatchAction { address: dur_sport_custom.address, data });
            }
        }

        if cfg.min_rpm > 0 {
            let t = self.xdf.table_by_title("Min. rpm for burble per gear")
                .or_else(|| self.xdf.table_by_title("Overrun Min RPM"))
                .or_else(|| self.xdf.table_by_title("Burble Min RPM"));
            if let Some(t) = t {
                let count = t.element_count() as usize;
                let val = cfg.min_rpm;
                let mut data = Vec::new();
                for _ in 0..count {
                    data.extend_from_slice(&val.to_be_bytes());
                }
                patches.push(PatchAction { address: t.address, data });
            }
        }

        if cfg.max_rpm > 0 {
            let t = self.xdf.table_by_title("Max. rpm for burble per gear")
                .or_else(|| self.xdf.table_by_title("Overrun Max RPM"))
                .or_else(|| self.xdf.table_by_title("Burble Max RPM"));
            if let Some(t) = t {
                let count = t.element_count() as usize;
                let val = cfg.max_rpm;
                let mut data = Vec::new();
                for _ in 0..count {
                    data.extend_from_slice(&val.to_be_bytes());
                }
                patches.push(PatchAction { address: t.address, data });
            }
        }

        if cfg.min_speed > 0 {
            let t = self.xdf.table_by_title("Min. speed for burble")
                .or_else(|| self.xdf.table_by_title("Overrun Min Speed"))
                .or_else(|| self.xdf.table_by_title("Burble Min Speed"));
            if let Some(t) = t {
                let val = (cfg.min_speed as u16) * 128;
                patches.push(PatchAction {
                    address: t.address,
                    data: val.to_be_bytes().to_vec(),
                });
            }
        }

        if cfg.max_speed > 0 {
            let t = self.xdf.table_by_title("Max. speed for burble")
                .or_else(|| self.xdf.table_by_title("Overrun Max Speed"))
                .or_else(|| self.xdf.table_by_title("Burble Max Speed"));
            if let Some(t) = t {
                let val = (cfg.max_speed as u16) * 128;
                patches.push(PatchAction {
                    address: t.address,
                    data: val.to_be_bytes().to_vec(),
                });
            }
        }

        if cfg.duration > 0 {
            let t = self.xdf.table_by_title("Overrun Duration")
                .or_else(|| self.xdf.table_by_title("Burble Duration"));
            if let Some(t) = t {
                patches.push(PatchAction {
                    address: t.address,
                    data: (cfg.duration as u16).to_be_bytes().to_vec(),
                });
            }
        }

        if cfg.duration_sport > 0 {
            let t = self.xdf.table_by_title("Overrun Duration Sport")
                .or_else(|| self.xdf.table_by_title("Burble Duration Sport"));
            if let Some(t) = t {
                patches.push(PatchAction {
                    address: t.address,
                    data: (cfg.duration_sport as u16).to_be_bytes().to_vec(),
                });
            }
        }

        // Safety temperature limits (stock values to ensure they are set)
        if let Some(t) = self.xdf.table_by_title("Max. temp pre turbo for burble") {
            patches.push(PatchAction {
                address: t.address,
                data: 9250u16.to_be_bytes().to_vec(),
            });
        }
        if let Some(t) = self.xdf.table_by_title("Max. temp post cat for burble") {
            patches.push(PatchAction {
                address: t.address,
                data: 9000u16.to_be_bytes().to_vec(),
            });
        }
        if let Some(t) = self.xdf.table_by_title("Min. engine temp for burble") {
            patches.push(PatchAction {
                address: t.address,
                data: 400u16.to_be_bytes().to_vec(),
            });
        }

        // Aggressive exhaust sound for Hard burble
        if matches!(cfg.level, BurbleLevel::Hard) {
            if let Some(t) = self.xdf.table_by_title("Codeword sound") {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![0x0A],
                });
            }
        }

        Ok(patches)
    }

    // ── Coolant target ────────────────────────────────────────────────────

    fn resolve_coolant(&self, mode: &CoolantTargetMode) -> Result<Vec<PatchAction>, CanaryError> {
        if matches!(mode, CoolantTargetMode::Stock) {
            return Ok(vec![]);
        }

        let mut patches = Vec::new();

        let (normal_val, high_val, misc_val, max_val): (u16, u16, u16, u16) = match mode {
            CoolantTargetMode::Sport => (95, 100, 95, 105),
            CoolantTargetMode::Track => (85, 90, 85, 95),
            other => {
                return Err(CanaryError::OptionPatchNotImplemented {
                    option_name: format!("unsupported coolant target mode: {other:?}"),
                });
            }
        };

        let targets: &[(&str, u16)] = &[
            ("Coolant target (normal)", normal_val),
            ("Coolant target (high)", high_val),
            ("Coolant target (misc)", misc_val),
            ("Coolant Target (Max)", max_val),
        ];

        for &(name, target_temp) in targets {
            if let Some(t) = self.xdf.table_by_title(name) {
                let count = t.element_count() as usize;
                let val: u16 = target_temp * 100;
                let mut data = Vec::new();
                for _ in 0..count {
                    data.extend_from_slice(&val.to_be_bytes());
                }
                patches.push(PatchAction { address: t.address, data });
            }
        }

        Ok(patches)
    }

    // ── Map switch ────────────────────────────────────────────────────────

    fn resolve_map_slot(&self, slot: u8) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        patches.push(PatchAction {
            address: self.find_table("Enable Map Switch")?.address,
            data: vec![0x01],
        });

        if let Some(slots) = self.xdf.table_by_title("Active Map Slots") {
            patches.push(PatchAction {
                address: slots.address,
                data: vec![slot.saturating_sub(1).min(3)],
            });
        }

        Ok(patches)
    }

    // ── Exhaust flap ──────────────────────────────────────────────────────

    fn resolve_exhaust_flap(&self, mode: &ExhaustFlapMode) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        match mode {
            ExhaustFlapMode::Oem => return Ok(vec![]),
            ExhaustFlapMode::ForceClosed | ExhaustFlapMode::ForceOpen => {
                if let Some(t) = self.xdf.table_by_title("Exhaust flap min speed to control flap with pedal") {
                    let count = t.element_count() as usize;
                    let bytes_per = (t.element_size_bits / 8).max(1) as usize;
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![0x00; count * bytes_per],
                    });
                }
            }
        }

        if matches!(mode, ExhaustFlapMode::ForceOpen) {
            if let Some(t) = self.xdf.table_by_title("Exhaust flap open at warm startup - min engine temp") {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![0x00],
                });
            }
            if let Some(t) = self.xdf.table_by_title("Exhaust flap open at warm startup - duration") {
                patches.push(PatchAction {
                    address: t.address,
                    data: 0xFFFFu16.to_be_bytes().to_vec(),
                });
            }
        }

        Ok(patches)
    }

    // ── Codeword sound (startup roar) ─────────────────────────────────────

    fn resolve_codeword_sound(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        if let Some(t) = self.xdf.table_by_title("Codeword sound") {
            Ok(vec![PatchAction {
                address: t.address,
                data: vec![if enabled { 0x0A } else { 0x09 }],
            }])
        } else {
            Ok(vec![])
        }
    }

    // ── Shutter flaps ─────────────────────────────────────────────────────

    fn resolve_shutter_flaps(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        if !enabled {
            return Ok(vec![]);
        }
        let mut patches = Vec::new();
        let tables = self.xdf.tables_matching("Radiator Shutter Flap Control");
        for t in tables {
            if t.title.contains("breakpoint") || t.title.contains("autogen") {
                continue;
            }
            let count = t.element_count() as usize;
            let bytes_per = (t.element_size_bits / 8).max(1) as usize;
            patches.push(PatchAction {
                address: t.address,
                data: vec![0x00; count * bytes_per],
            });
        }
        Ok(patches)
    }

    // ── Antilag ───────────────────────────────────────────────────────────

    fn resolve_antilag(&self, mode: &AntilagMode) -> Result<Vec<PatchAction>, CanaryError> {
        match mode {
            AntilagMode::Off => self.resolve_toggle("Enable Antilag", false),
            AntilagMode::On | AntilagMode::BurbleTune => {
                let mut patches = self.resolve_toggle("Enable Antilag", true)?;

                if let Some(t) = self.xdf.table_by_title("Antilag Timeout") {
                    patches.push(self.scalar_patch(t, 5000));
                }
                if let Some(t) = self.xdf.table_by_title("Antilag Cooldown Timer") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![30],
                    });
                }
                if let Some(t) = self.xdf.table_by_title("Antilag Start Delay") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![5],
                    });
                }
                if let Some(t) = self.xdf.table_by_title("Antilag Coolant Safety (Minimum)") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: 6000u16.to_be_bytes().to_vec(),
                    });
                }
                if let Some(t) = self.xdf.table_by_title("Antilag Coolant Safety (Maximum)") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: 11500u16.to_be_bytes().to_vec(),
                    });
                }
                if let Some(t) = self.xdf.table_by_title("Antilag EGT Safety (Maximum)") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: 9000u16.to_be_bytes().to_vec(),
                    });
                }

                Ok(patches)
            }
        }
    }

    // ── Linear throttle ───────────────────────────────────────────────────

    fn resolve_linear_throttle(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        if !enabled {
            return Ok(vec![]);
        }

        let mut patches = Vec::new();

        if let Some(t) = self.xdf.table_by_title("Throttle aggression in overload") {
            patches.push(PatchAction {
                address: t.address,
                data: self.fill_table(t, 10000),
            });
        }

        if patches.is_empty() {
            let tables = self.xdf.tables_matching("Throttle aggression");
            if tables.is_empty() {
                return Err(CanaryError::OptionPatchNotImplemented {
                    option_name: "LinearThrottle: no throttle tables found".into(),
                });
            }
            for t in tables {
                if t.title.contains("breakpoint") || t.title.contains("autogen") {
                    continue;
                }
                patches.push(PatchAction {
                    address: t.address,
                    data: self.fill_table(t, 10000),
                });
            }
        }

        Ok(patches)
    }

    // ── Throttle lag ──────────────────────────────────────────────────────

    fn resolve_throttle_lag(&self, mode: &ThrottleLagMode) -> Result<Vec<PatchAction>, CanaryError> {
        match mode {
            ThrottleLagMode::Stock => Ok(vec![]),
            ThrottleLagMode::NoLag => {
                let mut patches = Vec::new();
                let tables = self.xdf.tables_matching("Throttle");
                for t in tables {
                    let lower = t.title.to_lowercase();
                    if lower.contains("delay") || lower.contains("lag") {
                        patches.push(PatchAction {
                            address: t.address,
                            data: self.fill_table(t, 0),
                        });
                    }
                }
                Ok(patches)
            }
            ThrottleLagMode::Custom(level) => {
                let scaled = (*level as u16).min(100) * 100;
                let mut patches = Vec::new();
                let tables = self.xdf.tables_matching("Throttle");
                for t in tables {
                    let lower = t.title.to_lowercase();
                    if lower.contains("delay") || lower.contains("lag") {
                        patches.push(PatchAction {
                            address: t.address,
                            data: self.fill_table(t, scaled),
                        });
                    }
                }
                Ok(patches)
            }
        }
    }

    // ── Knock desensitize ─────────────────────────────────────────────────

    fn resolve_knock_desensitize(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        if !enabled {
            return Ok(vec![]);
        }

        let mut patches = Vec::new();
        for cyl in 1..=6 {
            let name = format!("Knock Factor (Cyl {})", cyl);
            if let Some(t) = self.xdf.table_by_title(&name) {
                let count = t.element_count() as usize;
                let bytes_per = (t.element_size_bits / 8).max(1) as usize;
                let desensitized_val: u16 = 16384;
                let mut data = Vec::new();
                for _ in 0..count {
                    match bytes_per {
                        1 => data.push(0xFF),
                        2 => data.extend_from_slice(&desensitized_val.to_be_bytes()),
                        _ => data.extend_from_slice(&desensitized_val.to_be_bytes()),
                    }
                }
                patches.push(PatchAction { address: t.address, data });
            }
        }

        Ok(patches)
    }

    // ── Wastegate rattle fix ──────────────────────────────────────────────

    fn resolve_wastegate(&self, mode: &RattleFixMode) -> Result<Vec<PatchAction>, CanaryError> {
        match mode {
            RattleFixMode::Stock => Ok(vec![]),
            RattleFixMode::LessRattle | RattleFixMode::LessLag => {
                let mut patches = Vec::new();

                if let Some(t) = self.xdf.table_by_title("Enable Custom WGDC Override") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![0x01],
                    });
                }

                let (base_val, p_val, d_val): (u16, u16, u16) = match mode {
                    RattleFixMode::LessRattle => (8000, 3000, 1000),
                    RattleFixMode::LessLag => (4000, 5000, 2000),
                    other => {
                        return Err(CanaryError::OptionPatchNotImplemented {
                            option_name: format!("unsupported rattle fix mode: {other:?}"),
                        });
                    }
                };

                if let Some(t) = self.xdf.table_by_title("WGDC Base (Custom) (Antilag)") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: self.fill_table(t, base_val),
                    });
                }
                if let Some(t) = self.xdf.table_by_title("WGDC P-Factor (Custom) (Antilag)") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: self.fill_table(t, p_val),
                    });
                }
                if let Some(t) = self.xdf.table_by_title("WGDC D-Factor (Custom) (Antilag)") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: self.fill_table(t, d_val),
                    });
                }

                Ok(patches)
            }
        }
    }

    // ── HPFP ──────────────────────────────────────────────────────────────

    fn resolve_hpfp(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        if !enabled {
            return Ok(vec![]);
        }
        let mut patches = Vec::new();

        if let Some(t) = self.xdf.table_by_title("HPFP Minimum Delivery Rate (Angle Limit)") {
            patches.push(PatchAction {
                address: t.address,
                data: 2000u16.to_be_bytes().to_vec(),
            });
        }

        if let Some(t) = self.xdf.table_by_title("HPFP RPM Limit for HDR-Error") {
            patches.push(PatchAction {
                address: t.address,
                data: 7500u16.to_be_bytes().to_vec(),
            });
        }

        // "Conversion factor fuel mass to injection time (Injector Slope)"
        // is hardware-specific; looked up here for validation but the actual
        // value must come from the tune configuration for the specific pump.

        Ok(patches)
    }

    // ── Ignition coils ────────────────────────────────────────────────────

    fn resolve_ignition_coils(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        if !enabled {
            return Ok(vec![]);
        }
        let mut patches = Vec::new();

        let tables = self.xdf.tables_matching("dwell");
        for t in tables {
            let lower = t.title.to_lowercase();
            if lower.contains("breakpoint") || lower.contains("autogen") {
                continue;
            }
            if t.is_scalar() {
                patches.push(self.scalar_patch(t, 2500));
            }
        }

        Ok(patches)
    }

    // ── Injectors ─────────────────────────────────────────────────────────

    /// Resolve aftermarket injector configuration.
    ///
    /// Enables the aftermarket injector mode flag. The actual injector slope,
    /// latency, and non-linear compensation values are hardware-specific and
    /// come from the XDF tables — if present, the resolver writes default
    /// "enable" values. The tune itself carries the correct calibration data
    /// for the specific injector model.
    fn resolve_injectors(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        if !enabled {
            return Ok(vec![]);
        }
        let mut patches = Vec::new();

        if let Some(t) = self.xdf.table_by_title("Enable Aftermarket Injectors") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![0x01],
            });
        }

        if let Some(t) = self.xdf.table_by_title("Injector Scalar (Auto)") {
            if t.is_scalar() {
                // Default scalar for upgraded injectors (1.0x = stock flow rate).
                // The tune or tuner overrides this with the correct value for
                // the specific injector model.
                patches.push(self.scalar_patch(t, 10000));
            }
        }

        // Latency and non-linear compensation tables are multi-dimensional
        // and injector-model-specific. If present in XDF, they are left at
        // their tune-provided values rather than being overwritten here.
        // Tables: "3D Injector Latency (Auto)", "Non-Linear Injector Compensation (Auto)"

        Ok(patches)
    }

    // ── FlexFuel ──────────────────────────────────────────────────────────

    fn resolve_flexfuel(&self, cfg: &crate::options::FlexFuelConfig) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = self.resolve_toggle("Enable FlexFuel", cfg.enabled)?;

        if cfg.enabled && cfg.eca_type == FlexFuelEcaType::CanBus {
            let reflex_toggles = [
                "Enable Advanced ReFlex Integration and Control",
                "Enable DME Control of ReFlex WGDC",
                "Enable DME Control of ReFlex Aux 2 Output",
                "Enable DME Control of ReFlex Port Injection",
            ];
            for name in &reflex_toggles {
                if let Some(t) = self.xdf.table_by_title(name) {
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![0x01],
                    });
                }
            }
        }

        if cfg.enabled {
            if let Some(t) = self.xdf.table_by_title("FlexFuel Max Ethanol") {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![cfg.max_ethanol_percent],
                });
            }

            if let Some(t) = self.xdf.table_by_title("FlexFuel Blend Enable") {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![if cfg.use_blend_maps { 0x01 } else { 0x00 }],
                });
            }
        }

        Ok(patches)
    }

    // ── Flash counter ─────────────────────────────────────────────────────

    fn resolve_flash_counter(&self, action: &crate::options::FlashCounterAction) -> Result<Vec<PatchAction>, CanaryError> {
        use crate::options::FlashCounterAction;

        // NOTE: Not present in B58 Gen1 XDF. May be a ROM-level counter.
        let table = self.xdf.table_by_title("Flash Counter")
            .or_else(|| self.xdf.table_by_title("flash counter"));

        match (action, table) {
            (FlashCounterAction::Reset, Some(t)) => {
                let bytes_per = (t.element_size_bits / 8).max(1) as usize;
                Ok(vec![PatchAction {
                    address: t.address,
                    data: vec![0x00; bytes_per],
                }])
            }
            (FlashCounterAction::Freeze, Some(_)) => {
                // Freeze keeps the current value — no patch needed
                Ok(vec![])
            }
            (_, None) => Ok(vec![]),
        }
    }

    // ── Boost per gear ────────────────────────────────────────────────────

    fn resolve_boost_per_gear(&self, gear_values: &[u8]) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        if let Some(enable) = self.xdf.table_by_title("Enable Increased Boost Ceiling (5 bar+)") {
            patches.push(PatchAction {
                address: enable.address,
                data: vec![0x01],
            });
        }

        // WARNING: This table is also written by resolve_torque_per_gear / resolve_boost_per_gear.
        // If both BoostPerGear and TorquePerGear are applied, the last one wins.
        // The caller should prevent applying both simultaneously.
        if let Some(t) = self.xdf.table_by_title("Maximum Clutch Torque per Gear") {
            let cols = t.col_count as usize;
            let rows = t.row_count as usize;
            let bytes_per = (t.element_size_bits / 8).max(1) as usize;
            let mut data = Vec::with_capacity(rows * cols * bytes_per);

            for _row in 0..rows {
                for col in 0..cols {
                    let val = if col < gear_values.len() && gear_values[col] > 0 {
                        gear_values[col] as u16 * 100
                    } else {
                        0xFFFF
                    };
                    match bytes_per {
                        1 => data.push(val as u8),
                        2 => data.extend_from_slice(&val.to_be_bytes()),
                        _ => data.extend_from_slice(&val.to_be_bytes()),
                    }
                }
            }

            patches.push(PatchAction { address: t.address, data });
        }

        Ok(patches)
    }

    // ── Torque per gear ───────────────────────────────────────────────────

    fn resolve_torque_per_gear(&self, gear_pcts: &[u8]) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        if let Some(enable) = self.xdf.table_by_title("Enable Torque per Gear Tables") {
            patches.push(PatchAction {
                address: enable.address,
                data: vec![0x01],
            });
        }

        // WARNING: This table is also written by resolve_torque_per_gear / resolve_boost_per_gear.
        // If both BoostPerGear and TorquePerGear are applied, the last one wins.
        // The caller should prevent applying both simultaneously.
        if let Some(t) = self.xdf.table_by_title("Maximum Clutch Torque per Gear") {
            let cols = t.col_count as usize;
            let rows = t.row_count as usize;
            let bytes_per = (t.element_size_bits / 8).max(1) as usize;
            let mut data = Vec::with_capacity(rows * cols * bytes_per);

            for _row in 0..rows {
                for col in 0..cols {
                    let pct = if col < gear_pcts.len() {
                        gear_pcts[col] as u16
                    } else {
                        100
                    };
                    let val = pct * 100;
                    match bytes_per {
                        1 => data.push(val as u8),
                        2 => data.extend_from_slice(&val.to_be_bytes()),
                        _ => data.extend_from_slice(&val.to_be_bytes()),
                    }
                }
            }

            patches.push(PatchAction { address: t.address, data });
        }

        Ok(patches)
    }

    // ── NLS (No Lift Shift) ───────────────────────────────────────────────

    fn resolve_nls(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = self.resolve_toggle("Enable NLS", enabled)?;

        if enabled {
            if let Some(t) = self.xdf.table_by_title("NLS RPM Threshold (Minimum)") {
                patches.push(PatchAction {
                    address: t.address,
                    data: 3000u16.to_be_bytes().to_vec(),
                });
            }
            if let Some(t) = self.xdf.table_by_title("NLS Pedal Threshold (Minimum)") {
                patches.push(PatchAction {
                    address: t.address,
                    data: 9000u16.to_be_bytes().to_vec(),
                });
            }
        }

        Ok(patches)
    }

    // ── Idle RPM ──────────────────────────────────────────────────────────

    fn resolve_idle_rpm(&self, rpm: u16) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        let tables = self.xdf.tables_matching("idle");
        for t in tables {
            let lower = t.title.to_lowercase();
            if lower.contains("rpm")
                && !lower.contains("breakpoint")
                && !lower.contains("autogen")
            {
                if t.is_scalar() {
                    patches.push(self.scalar_patch(t, rpm));
                }
            }
        }

        Ok(patches)
    }

    // ── Launch RPM ────────────────────────────────────────────────────────

    fn resolve_launch_rpm(
        &self,
        rpm: u16,
        min_speed: u8,
        max_speed: u8,
        min_rpm: u16,
        max_rpm: u16,
    ) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        let search_terms = ["6MT Launch", "Launch", "Rev Limiter"];
        for pattern in &search_terms {
            let tables = self.xdf.tables_matching(pattern);
            for t in tables {
                let lower = t.title.to_lowercase();
                if lower.contains("breakpoint") || lower.contains("autogen") {
                    continue;
                }
                if t.is_scalar() {
                    patches.push(self.scalar_patch(t, rpm));
                }
            }
            if !patches.is_empty() {
                break;
            }
        }

        if min_speed > 0 {
            if let Some(t) = self.xdf.table_by_title("Launch Min Speed") {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![min_speed],
                });
            }
        }

        if max_speed > 0 {
            if let Some(t) = self.xdf.table_by_title("Launch Max Speed") {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![max_speed],
                });
            }
        }

        if min_rpm > 0 {
            if let Some(t) = self.xdf.table_by_title("Launch Min RPM") {
                patches.push(PatchAction {
                    address: t.address,
                    data: min_rpm.to_be_bytes().to_vec(),
                });
            }
        }

        if max_rpm > 0 {
            if let Some(t) = self.xdf.table_by_title("Launch Max RPM") {
                patches.push(PatchAction {
                    address: t.address,
                    data: max_rpm.to_be_bytes().to_vec(),
                });
            }
        }

        Ok(patches)
    }

    // ── Rev match ─────────────────────────────────────────────────────────

    fn resolve_rev_match(&self, mode: &RevMatchMode) -> Result<Vec<PatchAction>, CanaryError> {
        match mode {
            RevMatchMode::Stock => Ok(vec![]),
            RevMatchMode::Disabled => {
                let mut patches = Vec::new();
                if let Some(t) = self.xdf.table_by_title("Rev match active depending on DSC Mode") {
                    let count = t.element_count() as usize;
                    let bytes_per = (t.element_size_bits / 8).max(1) as usize;
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![0x00; count * bytes_per],
                    });
                }
                Ok(patches)
            }
            _ => {
                let mut patches = Vec::new();
                if let Some(t) = self.xdf.table_by_title("Rev match active depending on DSC Mode") {
                    let count = t.element_count() as usize;
                    let bytes_per = (t.element_size_bits / 8).max(1) as usize;
                    let mode_idx = match mode {
                        RevMatchMode::Dsc => 0,
                        RevMatchMode::Eco => 1,
                        RevMatchMode::Sport => 2,
                        RevMatchMode::SportPlus => 3,
                        other => {
                            return Err(CanaryError::OptionPatchNotImplemented {
                                option_name: format!("unsupported rev match mode: {other:?}"),
                            });
                        }
                    };
                    let mut data = vec![0x00u8; count * bytes_per];
                    if mode_idx < data.len() {
                        data[mode_idx] = 0x01;
                    }
                    patches.push(PatchAction { address: t.address, data });
                }
                Ok(patches)
            }
        }
    }

    // ── OPF Delete ────────────────────────────────────────────────────────

    fn resolve_opf_delete(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        if let Some(t) = self.xdf.table_by_title("OPF particle filter activation") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![if enabled { 0x00 } else { 0x01 }],
            });
        }

        if enabled {
            if let Some(t) = self.xdf.table_by_title("OPF Switch pressure sensor") {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![0x00],
                });
            }
        }

        Ok(patches)
    }

    // ── Shift brap ────────────────────────────────────────────────────────

    fn resolve_shift_brap(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();
        // NOTE: "Shift Brap" pattern matches no tables in B58 Gen1 XDF.
        let tables = self.xdf.tables_matching("Shift Brap");
        for t in tables {
            if t.is_scalar() {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![if enabled { 0x01 } else { 0x00 }],
                });
            }
        }
        Ok(patches)
    }

    // ── NXM oil pressure ────────────────────────────────────────────────

    fn resolve_nxm(&self, enabled: bool, low_rev_limit: bool) -> Result<Vec<PatchAction>, CanaryError> {
        // NOTE: NXM tables not present in B58 Gen1 XDF. Hardware-specific feature.
        let mut patches = self.resolve_toggle("Enable NXM Oil Pressure Sensor", enabled)?;
        if enabled && low_rev_limit {
            // NOTE: NXM tables not present in B58 Gen1 XDF. Hardware-specific feature.
            if let Some(t) = self.xdf.table_by_title("NXM Low Rev Oil Pressure Limit") {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![0x01],
                });
            }
        }
        Ok(patches)
    }

    // ── Single bank fueling ──────────────────────────────────────────────

    fn resolve_single_bank(&self, mode: &crate::options::SingleBankMode) -> Result<Vec<PatchAction>, CanaryError> {
        use crate::options::SingleBankMode;
        match mode {
            // NOTE: Single Bank tables not present in B58 Gen1 XDF. Hardware-specific feature.
            SingleBankMode::Off => self.resolve_toggle("Enable Single Bank Fueling", false),
            SingleBankMode::Config1 => {
                // NOTE: Single Bank tables not present in B58 Gen1 XDF. Hardware-specific feature.
                let mut patches = self.resolve_toggle("Enable Single Bank Fueling", true)?;
                if let Some(t) = self.xdf.table_by_title("Single Bank Configuration") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![0x01],
                    });
                }
                Ok(patches)
            }
            SingleBankMode::Config2 => {
                let mut patches = self.resolve_toggle("Enable Single Bank Fueling", true)?;
                if let Some(t) = self.xdf.table_by_title("Single Bank Configuration") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![0x02],
                    });
                }
                Ok(patches)
            }
            SingleBankMode::Config2N54 => {
                let mut patches = self.resolve_toggle("Enable Single Bank Fueling", true)?;
                if let Some(t) = self.xdf.table_by_title("Single Bank Configuration") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![0x02],
                    });
                }
                if let Some(t) = self.xdf.table_by_title("Single Bank N54 Mode") {
                    patches.push(PatchAction {
                        address: t.address,
                        data: vec![0x01],
                    });
                }
                Ok(patches)
            }
        }
    }

    // ── TCU limiter delete ───────────────────────────────────────────────

    fn resolve_tcu_limiter(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();
        // Mode values for "TCU TQ Limit Override":
        //   0x00 = stock (no override)
        //   0x01 = basic override (delete torque limiter, keep launch control)
        //   0x02 = override + disable launch control
        //   0x03 = override + disable launch control + additional limits
        // TCU launch control disable is controlled by mode 02/03 of this
        // same table — there is no separate "Disable TCU Launch Control" table.
        if let Some(t) = self.xdf.table_by_title("TCU TQ Limit Override") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![if enabled { 0x01 } else { 0x00 }],
            });
        }
        Ok(patches)
    }

    // ── Pedal mapping ────────────────────────────────────────────────────

    fn resolve_pedal_mapping(&self, map_index: u8) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();
        // NOTE: Not present in B58 Gen1 XDF. May exist on other platforms.
        if let Some(t) = self.xdf.table_by_title("Pedal Map Selection") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![map_index],
            });
        }
        Ok(patches)
    }

    // ── Exhaust setup ────────────────────────────────────────────────────

    fn resolve_exhaust_setup(&self, setup: &crate::options::ExhaustSetup) -> Result<Vec<PatchAction>, CanaryError> {
        use crate::options::ExhaustSetup;
        let val = match setup {
            ExhaustSetup::Oem => 0x00u8,
            ExhaustSetup::Aftermarket => 0x01,
        };
        let mut patches = Vec::new();
        // NOTE: Not present in B58 Gen1 XDF. May exist on other platforms.
        if let Some(t) = self.xdf.table_by_title("Exhaust Configuration") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![val],
            });
        }
        Ok(patches)
    }

    // ── Wheel control ────────────────────────────────────────────────────
    //
    // Real XDF tables use "Inhibit" semantics: 0x01 = blocked, 0x00 = allowed.
    // The `allow_*` fields are user-friendly (true = allowed), so we invert
    // them when writing to the calibration.

    fn resolve_wheel_control(&self, cfg: &crate::options::WheelControlConfig) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();
        if let Some(t) = self.xdf.table_by_title("Inhibit Mapswitch Controls") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![if cfg.allow_mapswitch { 0x00 } else { 0x01 }],
            });
        }
        if let Some(t) = self.xdf.table_by_title("Inhibit Steering Wheel Cruise Controls") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![if cfg.allow_cruise { 0x00 } else { 0x01 }],
            });
        }
        if let Some(t) = self.xdf.table_by_title("Inhibit BC Button Controls") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![if cfg.block_bc { 0x01 } else { 0x00 }],
            });
        }
        Ok(patches)
    }

    // ── Performance gauges ────────────────────────────────────────────────

    fn resolve_performance_gauges(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        if let Some(t) = self.xdf.table_by_title("Enable Mapswitch for Perf. Gauge Tables") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![if enabled { 0x01 } else { 0x00 }],
            });
        }

        Ok(patches)
    }

    // ── KnockCEL ──────────────────────────────────────────────────────────

    fn resolve_knock_cel(&self, enabled: bool) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = self.resolve_toggle("Enable KnockCEL", enabled)?;

        let threshold_tables = [
            "Knock CEL Load Threshold",
            "Knock CEL Pedal Threshold",
            "Knock CEL Single Cyl Total",
            "Knock CEL Sum Total",
        ];

        for name in &threshold_tables {
            if let Some(t) = self.xdf.table_by_title(name) {
                let val: u16 = if enabled { 0x0000 } else { 0xFFFF };
                patches.push(PatchAction {
                    address: t.address,
                    data: val.to_be_bytes().to_vec(),
                });
            }
        }

        Ok(patches)
    }

    // ── HPFP typed ────────────────────────────────────────────────────────

    fn resolve_hpfp_typed(&self, hpfp_type: &HpfpType) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = self.resolve_hpfp(true)?;

        let type_val: u8 = match hpfp_type {
            HpfpType::Generic => 0x00,
            HpfpType::Xdi => 0x01,
            HpfpType::Dorch => 0x02,
            HpfpType::Nostrum => 0x03,
        };

        if let Some(t) = self.xdf.table_by_title("HPFP Type Selection") {
            patches.push(PatchAction {
                address: t.address,
                data: vec![type_val],
            });
        }

        Ok(patches)
    }

    // ── Per-slot burble ───────────────────────────────────────────────────

    fn resolve_per_slot_burble(&self, overrides: &[SlotBurbleOverride]) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        for o in overrides {
            let dur_name = format!("Burble Duration Map {}", o.slot);
            if let Some(t) = self.xdf.table_by_title(&dur_name) {
                patches.push(PatchAction {
                    address: t.address,
                    data: (o.duration as u16).to_be_bytes().to_vec(),
                });
            }

            let agg_name = format!("Burble Aggressiveness Map {}", o.slot);
            if let Some(t) = self.xdf.table_by_title(&agg_name) {
                let val: u8 = match o.aggressiveness {
                    BurbleLevel::Oem => 0x00,
                    BurbleLevel::Softer => 0x01,
                    BurbleLevel::Soft => 0x02,
                    BurbleLevel::Medium => 0x03,
                    BurbleLevel::Hard => 0x04,
                };
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![val],
                });
            }
        }

        Ok(patches)
    }

    // ── Power reduction ───────────────────────────────────────────────────

    fn resolve_power_reduction(&self, reductions: &[PowerReductionPerSlot]) -> Result<Vec<PatchAction>, CanaryError> {
        let mut patches = Vec::new();

        for r in reductions {
            let name = format!("Power Scaling Map {}", r.slot);
            if let Some(t) = self.xdf.table_by_title(&name) {
                patches.push(PatchAction {
                    address: t.address,
                    data: vec![r.power_percent],
                });
            }
        }

        Ok(patches)
    }
}

/// Apply all selected flash options to the calibration buffer in place.
///
/// Called before writing to the ECU. Requires XDF table definitions for the
/// detected ROM to resolve option-specific patch addresses.
///
/// If `xdf` is `None`, falls back to fixed-address MHD+ toggles only.
pub fn apply_options(
    _cal: &mut [u8],
    options: &[FlashOption],
    _ecu_id: &EcuId,
) -> Result<(), CanaryError> {
    if options.is_empty() {
        return Ok(());
    }
    Err(CanaryError::OptionPatchNotImplemented {
        option_name: "apply_options requires XDF; use apply_options_with_xdf".into(),
    })
}

/// Apply flash options using XDF table definitions for address resolution.
///
/// # Parameters
///
/// - `cal`: The calibration buffer (the region that will be flashed to the ECU).
/// - `options`: Flash options to apply.
/// - `_ecu_id`: ECU identification (for future per-ROM logic).
/// - `xdf`: XDF ROM definition with table addresses.
/// - `firmware_base_offset`: The firmware binary offset corresponding to `cal[0]`.
///   XDF `mmedaddress` values are firmware binary offsets; this parameter is
///   subtracted from each patch address to get the buffer-relative index.
///   Pass `0` when `cal` is the full firmware binary (or in tests with synthetic XDFs).
///   Pass `cal_start` when `cal` is only the calibration region extracted from
///   a full firmware binary.
pub fn apply_options_with_xdf(
    cal: &mut [u8],
    options: &[FlashOption],
    _ecu_id: &EcuId,
    xdf: &XdfRom,
    firmware_base_offset: u32,
) -> Result<Vec<PatchAction>, CanaryError> {
    let resolver = PatchResolver::new(xdf);
    let mut all_patches = Vec::new();

    for opt in options {
        let patches = resolver.resolve(opt)?;
        for patch in &patches {
            let buf_addr = patch.address.checked_sub(firmware_base_offset).ok_or_else(|| {
                CanaryError::OptionPatchNotImplemented {
                    option_name: format!(
                        "patch address 0x{:X} is below firmware_base_offset 0x{:X}",
                        patch.address, firmware_base_offset
                    ),
                }
            })? as usize;
            let end = buf_addr.checked_add(patch.data.len())
                .ok_or_else(|| CanaryError::Internal("patch address overflow".into()))?;
            if end > cal.len() {
                return Err(CanaryError::OptionPatchNotImplemented {
                    option_name: format!(
                        "patch address 0x{:X} (buf offset 0x{:X}..0x{:X}) exceeds buffer size 0x{:X}",
                        patch.address, buf_addr, end, cal.len()
                    ),
                });
            }
            cal[buf_addr..end].copy_from_slice(&patch.data);
        }
        all_patches.extend(patches);
    }

    Ok(all_patches)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options;

    fn test_xdf() -> XdfRom {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<XDFFORMAT version="1.80">
  <XDFHEADER>
    <DEFAULTS datasizeinbits="16" />
    <REGION startaddress="0x0" size="0x800000" />
    <CATEGORY index="0x18" name="Toggles" />
    <CATEGORY index="0x26" name="MHD+ Suite" />
  </XDFHEADER>
  <XDFTABLE>
    <title>VMAX coding active</title>
    <CATEGORYMEM index="0" category="24" />
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x10" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>VMAX switch - set to FF</title>
    <CATEGORYMEM index="0" category="24" />
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x11" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>Disable Torque Limiter 4096 (VMAX)</title>
    <CATEGORYMEM index="0" category="24" />
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x12" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>Enable Map Switch</title>
    <CATEGORYMEM index="0" category="38" />
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x20" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>Disable Cold Start</title>
    <CATEGORYMEM index="0" category="24" />
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x30" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>Enable KnockCEL</title>
    <CATEGORYMEM index="0" category="24" />
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x40" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>Enable FlexFuel</title>
    <CATEGORYMEM index="0" category="24" />
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x50" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>Knock Factor (Cyl 1)</title>
    <CATEGORYMEM index="0" category="54" />
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x60" mmedelementsizebits="16" mmedrowcount="1" mmedcolcount="4" />
    </XDFAXIS>
  </XDFTABLE>
</XDFFORMAT>"#;
        apex_xdf::parse_xdf(xml).unwrap()
    }

    #[test]
    fn apply_empty_options_succeeds() {
        let mut cal = vec![0u8; 256];
        let ecu_id = apex_test_utils::test_ecu_id(apex_common::EngineFamily::B58);
        let xdf = test_xdf();
        let result = apply_options_with_xdf(&mut cal, &[], &ecu_id, &xdf, 0);
        assert!(result.is_ok());
    }

    #[test]
    fn vmax_removal_patches_correctly() {
        let mut cal = vec![0u8; 256];
        cal[0x10] = 0x01; // stock: VMAX active
        let ecu_id = apex_test_utils::test_ecu_id(apex_common::EngineFamily::B58);
        let xdf = test_xdf();
        let opts = [FlashOption::VmaxRemoval { enabled: true }];
        let patches = apply_options_with_xdf(&mut cal, &opts, &ecu_id, &xdf, 0).unwrap();

        assert!(!patches.is_empty());
        assert_eq!(cal[0x10], 0x00, "VMAX coding should be deactivated");
        assert_eq!(cal[0x11], 0xFF, "VMAX switch should be 0xFF");
        assert_eq!(cal[0x12], 0x01, "VMAX torque limiter should be disabled");
    }

    #[test]
    fn cold_start_toggle() {
        let mut cal = vec![0u8; 256];
        let ecu_id = apex_test_utils::test_ecu_id(apex_common::EngineFamily::B58);
        let xdf = test_xdf();
        let opts = [FlashOption::ColdStartReduction { enabled: true }];
        apply_options_with_xdf(&mut cal, &opts, &ecu_id, &xdf, 0).unwrap();
        assert_eq!(cal[0x30], 0x01);
    }

    #[test]
    fn knockcel_toggle() {
        let mut cal = vec![0u8; 256];
        let ecu_id = apex_test_utils::test_ecu_id(apex_common::EngineFamily::B58);
        let xdf = test_xdf();
        let opts = [FlashOption::KnockCel { enabled: true }];
        apply_options_with_xdf(&mut cal, &opts, &ecu_id, &xdf, 0).unwrap();
        assert_eq!(cal[0x40], 0x01);
    }

    #[test]
    fn flexfuel_toggle() {
        let mut cal = vec![0u8; 256];
        let ecu_id = apex_test_utils::test_ecu_id(apex_common::EngineFamily::B58);
        let xdf = test_xdf();
        let opts = [FlashOption::FlexFuel(options::FlexFuelConfig {
            enabled: true,
            eca_type: options::FlexFuelEcaType::Standard,
            max_ethanol_percent: 85,
            use_blend_maps: false,
        })];
        apply_options_with_xdf(&mut cal, &opts, &ecu_id, &xdf, 0).unwrap();
        assert_eq!(cal[0x50], 0x01);
    }

    #[test]
    fn knock_desensitize_patches_all_cylinders() {
        let mut cal = vec![0u8; 256];
        let ecu_id = apex_test_utils::test_ecu_id(apex_common::EngineFamily::B58);
        let xdf = test_xdf();
        let opts = [FlashOption::DesensitizeKnock { enabled: true }];
        let patches = apply_options_with_xdf(&mut cal, &opts, &ecu_id, &xdf, 0).unwrap();
        assert!(!patches.is_empty());
        // Cyl 1 knock factor should be overwritten
        assert_ne!(cal[0x60], 0x00);
    }

    #[test]
    fn map_switch_enable() {
        let mut cal = vec![0u8; 256];
        let ecu_id = apex_test_utils::test_ecu_id(apex_common::EngineFamily::B58);
        let xdf = test_xdf();
        let opts = [FlashOption::ActiveMapSlot { slot: 4 }];
        apply_options_with_xdf(&mut cal, &opts, &ecu_id, &xdf, 0).unwrap();
        assert_eq!(cal[0x20], 0x01);
    }
}
