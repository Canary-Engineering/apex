//! Option patching — apply flash options to calibration data before writing.
//!
//! Each option modifies specific bytes or tables in the calibration region. Patch addresses
//! and byte sequences are **ROM-specific** and must come from reverse engineering or a
//! patch database. This module provides the pipeline and per-option apply stubs; real
//! patch data is added per engine family / ROM version as it becomes available.
//!
//! From RE: the flasher app applies options by patching the raw calibration BIN buffer
//! in memory before writing it to the ECU. CRC is recomputed after all patches.

use crate::options::FlashOption;
use apex_common::{CanaryError, EcuId};

/// Apply all selected flash options to the calibration buffer in place.
///
/// Called before writing to the ECU. If any option is not yet implemented for the
/// given ECU/ROM, returns `Err(OptionPatchNotImplemented)`.
pub fn apply_options(
    cal: &mut [u8],
    options: &[FlashOption],
    _ecu_id: &EcuId,
) -> Result<(), CanaryError> {
    for opt in options {
        apply_one(cal, opt, _ecu_id)?;
    }
    Ok(())
}

fn apply_one(_cal: &mut [u8], opt: &FlashOption, _ecu_id: &EcuId) -> Result<(), CanaryError> {
    match opt {
        // Exhaust & sound
        FlashOption::Burble(_) => stub("Burble"),
        FlashOption::ColdStartReduction { .. } => stub("ColdStartReduction"),
        FlashOption::ExhaustFlap(_) => stub("ExhaustFlap"),
        FlashOption::StartupRoar { .. } => stub("StartupRoar"),
        FlashOption::OpfDelete { .. } => stub("OpfDelete"),
        FlashOption::ShutterFlaps { .. } => stub("ShutterFlaps"),
        FlashOption::ShiftBrap { .. } => stub("ShiftBrap"),

        // Performance & limiters
        FlashOption::VmaxRemoval { .. } => stub("VmaxRemoval"),
        FlashOption::BoostPerGear { .. } => stub("BoostPerGear"),
        FlashOption::TorquePerGear { .. } => stub("TorquePerGear"),
        FlashOption::CoolantTarget(_) => stub("CoolantTarget"),
        FlashOption::Air2WaterCooling { .. } => stub("Air2WaterCooling"),
        FlashOption::Antilag(_) => stub("Antilag"),

        // Throttle
        FlashOption::LinearThrottle { .. } => stub("LinearThrottle"),
        FlashOption::ThrottleLag(_) => stub("ThrottleLag"),
        FlashOption::PedalMapping { .. } => stub("PedalMapping"),

        // Idle & launch
        FlashOption::IdleRpm { .. } => stub("IdleRpm"),
        FlashOption::LaunchRpm { .. } => stub("LaunchRpm"),
        FlashOption::RevMatch(_) => stub("RevMatch"),

        // Transmission & drivability
        FlashOption::KickdownDisable { .. } => stub("KickdownDisable"),
        FlashOption::ShiftBogFix { .. } => stub("ShiftBogFix"),
        FlashOption::TcuLimiterDelete { .. } => stub("TcuLimiterDelete"),
        FlashOption::MsaDisable { .. } => stub("MsaDisable"),

        // Sensors & hardware
        FlashOption::TmapSensor { .. } => stub("TmapSensor"),
        FlashOption::HpfpUpgrade { .. } => stub("HpfpUpgrade"),
        FlashOption::AftermarketIgnitionCoils { .. } => stub("AftermarketIgnitionCoils"),
        FlashOption::AftermarketInjectors { .. } => stub("AftermarketInjectors"),
        FlashOption::SingleBankFueling(_) => stub("SingleBankFueling"),
        FlashOption::OscillationFix { .. } => stub("OscillationFix"),
        FlashOption::NxmOilPressure { .. } => stub("NxmOilPressure"),
        FlashOption::AdvO2Kit { .. } => stub("AdvO2Kit"),
        FlashOption::ExhaustSetup(_) => stub("ExhaustSetup"),

        // Safety & knock
        FlashOption::PiSafetyCoilCut { .. } => stub("PiSafetyCoilCut"),
        FlashOption::DesensitizeKnock { .. } => stub("DesensitizeKnock"),
        FlashOption::KnockCel { .. } => stub("KnockCel"),
        FlashOption::WastegateRattleFix(_) => stub("WastegateRattleFix"),

        // Flash counter
        FlashOption::FlashCounterReset { .. } => stub("FlashCounterReset"),

        // FlexFuel
        FlashOption::FlexFuel(_) => stub("FlexFuel"),

        // MultiMap
        FlashOption::ActiveMapSlot { .. } => stub("ActiveMapSlot"),

        // Live adjustments
        FlashOption::WheelControl(_) => stub("WheelControl"),
        FlashOption::IDriveGauges { .. } => stub("IDriveGauges"),
        FlashOption::RadioOffDuringMapswitch { .. } => stub("RadioOffDuringMapswitch"),

        // MAC solenoid
        FlashOption::MacSolenoid { .. } => stub("MacSolenoid"),

        // LPG
        FlashOption::Lpg { .. } => stub("Lpg"),

        // NLS / Aggro / Standstill
        FlashOption::NoLiftShift { .. } => stub("NoLiftShift"),
        FlashOption::Aggro { .. } => stub("Aggro"),
        FlashOption::EnableStandstill { .. } => stub("EnableStandstill"),
    }
}

/// Stub: option is recognized but ROM-specific patch data is not yet available.
fn stub(option_name: &str) -> Result<(), CanaryError> {
    Err(CanaryError::OptionPatchNotImplemented {
        option_name: option_name.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options;
    use apex_common::EngineFamily;
    use apex_test_utils::test_ecu_id;

    #[test]
    fn apply_empty_options_succeeds() {
        let mut cal = vec![0u8; 100];
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let result = apply_options(&mut cal, &[], &ecu_id);
        assert!(result.is_ok());
    }

    #[test]
    fn apply_stub_option_returns_not_implemented() {
        let mut cal = vec![0u8; 100];
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let opts = [options::FlashOption::VmaxRemoval { enabled: true }];
        let err = apply_options(&mut cal, &opts, &ecu_id).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("VmaxRemoval"), "got: {msg}");
    }

    #[test]
    fn apply_stub_preserves_original_data() {
        let mut cal = vec![0xABu8; 100];
        let original = cal.clone();
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let opts = [options::FlashOption::Burble(options::BurbleConfig {
            enabled: true,
            level: options::BurbleLevel::Hard,
            duration: 5,
            duration_sport: 8,
            min_rpm: 2000,
            max_rpm: 6000,
            min_speed: 20,
            max_speed: 200,
        })];
        // Stub fails but should not have modified cal
        let _ = apply_options(&mut cal, &opts, &ecu_id);
        assert_eq!(cal, original, "cal should not be modified on stub failure");
    }

    #[test]
    fn every_option_variant_returns_stub() {
        // Exhaustive test: every FlashOption variant returns OptionPatchNotImplemented.
        let mut cal = vec![0u8; 100];
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let all_opts: Vec<options::FlashOption> = vec![
            options::FlashOption::Burble(options::BurbleConfig {
                enabled: true,
                level: options::BurbleLevel::Oem,
                duration: 0,
                duration_sport: 0,
                min_rpm: 0,
                max_rpm: 0,
                min_speed: 0,
                max_speed: 0,
            }),
            options::FlashOption::ColdStartReduction { enabled: true },
            options::FlashOption::ExhaustFlap(options::ExhaustFlapMode::Stock),
            options::FlashOption::StartupRoar { enabled: true },
            options::FlashOption::OpfDelete { enabled: true },
            options::FlashOption::ShutterFlaps { enabled: true },
            options::FlashOption::ShiftBrap { enabled: true },
            options::FlashOption::VmaxRemoval { enabled: true },
            options::FlashOption::BoostPerGear {
                gear_values: vec![0; 6],
            },
            options::FlashOption::TorquePerGear {
                gear_percentages: vec![100; 6],
            },
            options::FlashOption::CoolantTarget(options::CoolantTargetMode::Stock),
            options::FlashOption::Air2WaterCooling { enabled: true },
            options::FlashOption::Antilag(options::AntilagMode::Off),
            options::FlashOption::LinearThrottle { enabled: true },
            options::FlashOption::ThrottleLag(options::ThrottleLagMode::Stock),
            options::FlashOption::PedalMapping { map_index: 0 },
            options::FlashOption::IdleRpm { rpm: 800 },
            options::FlashOption::LaunchRpm {
                rpm: 3500,
                min_speed: 0,
                max_speed: 10,
                min_rpm: 2000,
                max_rpm: 5000,
            },
            options::FlashOption::RevMatch(options::RevMatchMode::Stock),
            options::FlashOption::KickdownDisable { enabled: true },
            options::FlashOption::ShiftBogFix { enabled: true },
            options::FlashOption::TcuLimiterDelete { enabled: true },
            options::FlashOption::MsaDisable { enabled: true },
            options::FlashOption::TmapSensor { enabled: true },
            options::FlashOption::HpfpUpgrade { enabled: true },
            options::FlashOption::AftermarketIgnitionCoils { enabled: true },
            options::FlashOption::AftermarketInjectors { enabled: true },
            options::FlashOption::SingleBankFueling(options::SingleBankMode::Off),
            options::FlashOption::OscillationFix { enabled: true },
            options::FlashOption::NxmOilPressure {
                enabled: true,
                low_rev_limit: false,
            },
            options::FlashOption::AdvO2Kit { enabled: true },
            options::FlashOption::ExhaustSetup(options::ExhaustSetup::Oem),
            options::FlashOption::PiSafetyCoilCut { enabled: true },
            options::FlashOption::DesensitizeKnock { enabled: true },
            options::FlashOption::KnockCel { enabled: true },
            options::FlashOption::WastegateRattleFix(options::RattleFixMode::Stock),
            options::FlashOption::FlashCounterReset {
                action: options::FlashCounterAction::Reset,
            },
            options::FlashOption::FlexFuel(options::FlexFuelConfig {
                enabled: true,
                eca_type: options::FlexFuelEcaType::Standard,
                max_ethanol_percent: 85,
                use_blend_maps: true,
            }),
            options::FlashOption::ActiveMapSlot { slot: 0 },
            options::FlashOption::WheelControl(options::WheelControlConfig {
                allow_mapswitch: true,
                allow_wheel: true,
                allow_cruise: true,
                block_bc: false,
            }),
            options::FlashOption::IDriveGauges { enabled: true },
            options::FlashOption::RadioOffDuringMapswitch { disabled: true },
            options::FlashOption::MacSolenoid { enabled: true },
            options::FlashOption::Lpg { enabled: true },
            options::FlashOption::NoLiftShift { enabled: true },
            options::FlashOption::Aggro { enabled: true },
            options::FlashOption::EnableStandstill { enabled: true },
        ];
        for opt in &all_opts {
            let result = apply_options(&mut cal, std::slice::from_ref(opt), &ecu_id);
            assert!(
                result.is_err(),
                "Expected stub error for {opt:?} but got Ok"
            );
            let msg = result.unwrap_err().to_string();
            assert!(
                msg.contains("not implemented"),
                "Expected 'not implemented' for {opt:?}, got: {msg}"
            );
        }
    }
}
