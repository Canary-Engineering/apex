//! Channel definition import — load custom user channels and tuner presets.
//!
//! From RE:
//! - `MonChannels_UserFileImport` → "Import Custom UserChannels File"
//! - `MonChannels_TunerPresetsSelect` → "Import Tuner Logging Presets"
//! - `MonChannels_TunerPresetsInvalidROM` → "The ROM of the presets file [{0}]
//!   does not match the ROM of this DME [{1}]."

use apex_common::CanaryError;
use serde::{Deserialize, Serialize};

use crate::channel::ChannelDefinition;

/// A channel preset file containing channel definitions for a specific ROM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelPreset {
    /// ROM identifier this preset targets.
    pub rom_id: String,
    /// Human-readable name of the preset.
    pub name: String,
    /// Who created this preset.
    pub author: Option<String>,
    /// Channel definitions.
    pub channels: Vec<ChannelDefinition>,
}

/// Import channel definitions from a JSON preset file.
///
/// # Errors
///
/// Returns an error if the JSON is malformed or the preset doesn't contain
/// any channel definitions.
pub fn import_preset(json_data: &str) -> Result<ChannelPreset, CanaryError> {
    let preset: ChannelPreset = serde_json::from_str(json_data)
        .map_err(|e| CanaryError::Internal(format!("Failed to parse channel preset: {e}")))?;

    if preset.channels.is_empty() {
        return Err(CanaryError::Internal(
            "Channel preset contains no channel definitions.".into(),
        ));
    }

    Ok(preset)
}

/// Validate that a channel preset matches the connected ECU's ROM.
///
/// Returns `Ok(())` if the preset ROM ID matches, or an error with the
/// mismatch description (matching the RE error pattern).
pub fn validate_preset_rom(preset: &ChannelPreset, ecu_rom_id: &str) -> Result<(), CanaryError> {
    if preset.rom_id != ecu_rom_id {
        return Err(CanaryError::Internal(format!(
            "The ROM of the presets file [{}] does not match the ROM of this DME [{}].",
            preset.rom_id, ecu_rom_id
        )));
    }
    Ok(())
}

/// Import a user channel file (simple list of channel definitions).
///
/// User channels are a flat list without ROM metadata — they work with
/// any ROM as long as the DIDs are valid.
pub fn import_user_channels(json_data: &str) -> Result<Vec<ChannelDefinition>, CanaryError> {
    let channels: Vec<ChannelDefinition> = serde_json::from_str(json_data)
        .map_err(|e| CanaryError::Internal(format!("Failed to parse user channels: {e}")))?;

    if channels.is_empty() {
        return Err(CanaryError::Internal(
            "User channel file contains no definitions.".into(),
        ));
    }

    Ok(channels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_preset_json() -> String {
        serde_json::to_string(&ChannelPreset {
            rom_id: "B58-8631711".into(),
            name: "Test Preset".into(),
            author: Some("Tester".into()),
            channels: vec![ChannelDefinition {
                id: "boost_psi".into(),
                name: "Boost Pressure".into(),
                unit: "psi".into(),
                did: 0xF40E,
                offset: 0,
                length: 2,
                scale: 0.1,
                offset_value: -14.7,
                min_value: -14.7,
                max_value: 30.0,
                decimal_places: 1,
                category: crate::channel::ChannelCategory::Performance,
                read_method: crate::channel::ChannelReadMethod::Did,
                alert: None,
            }],
        })
        .unwrap()
    }

    #[test]
    fn import_valid_preset() {
        let json = sample_preset_json();
        let preset = import_preset(&json).unwrap();
        assert_eq!(preset.rom_id, "B58-8631711");
        assert_eq!(preset.channels.len(), 1);
        assert_eq!(preset.channels[0].id, "boost_psi");
    }

    #[test]
    fn import_empty_preset_fails() {
        let json = serde_json::to_string(&ChannelPreset {
            rom_id: "test".into(),
            name: "empty".into(),
            author: None,
            channels: vec![],
        })
        .unwrap();
        let result = import_preset(&json);
        assert!(result.is_err());
    }

    #[test]
    fn validate_preset_rom_match() {
        let json = sample_preset_json();
        let preset = import_preset(&json).unwrap();
        assert!(validate_preset_rom(&preset, "B58-8631711").is_ok());
    }

    #[test]
    fn validate_preset_rom_mismatch() {
        let json = sample_preset_json();
        let preset = import_preset(&json).unwrap();
        let err = validate_preset_rom(&preset, "N55-DIFFERENT").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("does not match the ROM"));
    }

    #[test]
    fn import_user_channels_valid() {
        let ch = ChannelDefinition {
            id: "coolant".into(),
            name: "Coolant Temp".into(),
            unit: "°C".into(),
            did: 0xF405,
            offset: 0,
            length: 1,
            scale: 1.0,
            offset_value: -40.0,
            min_value: -40.0,
            max_value: 150.0,
            decimal_places: 0,
            category: crate::channel::ChannelCategory::Temperature,
            read_method: crate::channel::ChannelReadMethod::Did,
            alert: None,
        };
        let json = serde_json::to_string(&vec![ch]).unwrap();
        let channels = import_user_channels(&json).unwrap();
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].id, "coolant");
    }

    #[test]
    fn import_user_channels_empty_fails() {
        let json = "[]";
        assert!(import_user_channels(json).is_err());
    }

    #[test]
    fn preset_serde_roundtrip() {
        let json = sample_preset_json();
        let preset = import_preset(&json).unwrap();
        let json2 = serde_json::to_string(&preset).unwrap();
        let preset2 = import_preset(&json2).unwrap();
        assert_eq!(preset.rom_id, preset2.rom_id);
        assert_eq!(preset.channels.len(), preset2.channels.len());
    }
}
