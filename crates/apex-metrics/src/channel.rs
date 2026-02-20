//! Monitoring channel definitions.
//!
//! Each channel represents a data point readable from the ECU
//! (e.g., boost pressure, coolant temp, AFR, knock count).
//! Channel definitions are engine/ROM-specific.

use serde::{Deserialize, Serialize};

/// How to read this channel's value from the ECU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelReadMethod {
    /// Standard UDS ReadDataByIdentifier (0x22).
    Did,
    /// ReadMemoryByAddress (0x23) — for MHD+ runtime RAM values.
    RamAddress {
        /// 4-byte RAM address to read from.
        address: u32,
    },
}

/// Optional alert thresholds for gauge alerts.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AlertThresholds {
    /// Value below which an alert fires.
    pub min: f64,
    /// Value above which an alert fires.
    pub max: f64,
}

/// Definition of a single monitoring channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelDefinition {
    /// Unique channel identifier (e.g., "boost_psi", "coolant_c").
    pub id: String,
    /// Human-readable display name (e.g., "Boost Pressure").
    pub name: String,
    /// Unit of measurement (e.g., "psi", "°C", "RPM").
    pub unit: String,
    /// UDS Data Identifier (DID) used to request this channel.
    pub did: u16,
    /// Byte offset within the DID response where this value starts.
    pub offset: u16,
    /// Number of bytes for this value.
    pub length: u8,
    /// Conversion formula: decoded = raw * scale + offset_value.
    pub scale: f64,
    /// Conversion formula offset.
    pub offset_value: f64,
    /// Minimum expected value (for gauge display).
    pub min_value: f64,
    /// Maximum expected value (for gauge display).
    pub max_value: f64,
    /// Number of decimal places for display.
    pub decimal_places: u8,
    /// Channel category for gauge layout grouping.
    pub category: ChannelCategory,
    /// How to read this channel from the ECU.
    pub read_method: ChannelReadMethod,
    /// Optional alert thresholds (min/max with beep).
    pub alert: Option<AlertThresholds>,
}

/// Channel category for organizing the gauge layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelCategory {
    /// Engine performance (boost, timing, AFR, power).
    Performance,
    /// Temperatures (coolant, intake, oil, EGT).
    Temperature,
    /// Fuel system (fuel pressure, injector duty, ethanol %).
    Fuel,
    /// Transmission / TCU data.
    Transmission,
    /// Knock and safety (knock count, misfires, limp mode).
    Safety,
    /// Miscellaneous / advanced.
    Advanced,
    /// MHD+ live adjustment state (current map, flap mode, ethanol).
    MhdPlus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_definition_serde_roundtrip() {
        let ch = ChannelDefinition {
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
            category: ChannelCategory::Performance,
            read_method: ChannelReadMethod::Did,
            alert: None,
        };
        let json = serde_json::to_string(&ch).expect("serialize");
        let decoded: ChannelDefinition = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.id, "boost_psi");
        assert_eq!(decoded.did, 0xF40E);
        assert!((decoded.scale - 0.1).abs() < f64::EPSILON);
        assert_eq!(decoded.read_method, ChannelReadMethod::Did);
        assert!(decoded.alert.is_none());
    }

    #[test]
    fn channel_category_serde_roundtrip() {
        let categories = [
            ChannelCategory::Performance,
            ChannelCategory::Temperature,
            ChannelCategory::Fuel,
            ChannelCategory::Transmission,
            ChannelCategory::Safety,
            ChannelCategory::Advanced,
        ];
        for cat in &categories {
            let json = serde_json::to_string(cat).expect("serialize");
            let decoded: ChannelCategory = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, cat);
        }
    }

    #[test]
    fn mhd_plus_channel_category() {
        let cat = ChannelCategory::MhdPlus;
        let json = serde_json::to_string(&cat).expect("serialize");
        let decoded: ChannelCategory = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, ChannelCategory::MhdPlus);
    }

    #[test]
    fn channel_read_method_serde_roundtrip() {
        for method in [
            ChannelReadMethod::Did,
            ChannelReadMethod::RamAddress { address: 0x4000_1234 },
        ] {
            let json = serde_json::to_string(&method).expect("serialize");
            let decoded: ChannelReadMethod = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, method);
        }
    }

    #[test]
    fn alert_thresholds_serde_roundtrip() {
        let alert = AlertThresholds { min: -14.7, max: 30.0 };
        let json = serde_json::to_string(&alert).expect("serialize");
        let decoded: AlertThresholds = serde_json::from_str(&json).expect("deserialize");
        assert!((decoded.min - (-14.7)).abs() < f64::EPSILON);
        assert!((decoded.max - 30.0).abs() < f64::EPSILON);
    }

    #[test]
    fn mhd_plus_channels_use_ram_address() {
        let channels = mhd_plus_channels();
        for ch in &channels {
            assert!(
                matches!(ch.read_method, ChannelReadMethod::RamAddress { .. }),
                "MHD+ channel {} should use RamAddress",
                ch.id,
            );
        }
    }
}

/// MHD+ Live Adjustment channel definitions.
///
/// These channels expose MHD+ runtime state via ReadMemoryByAddress (0x23).
/// Addresses are placeholders — replace with real ROM-specific RAM addresses
/// from reverse engineering.
pub fn mhd_plus_channels() -> Vec<ChannelDefinition> {
    vec![
        ChannelDefinition {
            id: "current_map".into(),
            name: "Current Map".into(),
            unit: "".into(),
            did: 0x0000,
            offset: 0,
            length: 1,
            scale: 1.0,
            offset_value: 1.0,
            min_value: 1.0,
            max_value: 4.0,
            decimal_places: 0,
            category: ChannelCategory::MhdPlus,
            read_method: ChannelReadMethod::RamAddress { address: 0x0000_0000 },
            alert: None,
        },
        ChannelDefinition {
            id: "exhaust_flap_mode".into(),
            name: "Exhaust Flap Mode".into(),
            unit: "".into(),
            did: 0x0000,
            offset: 0,
            length: 1,
            scale: 1.0,
            offset_value: 0.0,
            min_value: 0.0,
            max_value: 2.0,
            decimal_places: 0,
            category: ChannelCategory::MhdPlus,
            read_method: ChannelReadMethod::RamAddress { address: 0x0000_0000 },
            alert: None,
        },
        ChannelDefinition {
            id: "ethanol_content".into(),
            name: "Ethanol Content (CAN)".into(),
            unit: "%".into(),
            did: 0x0000,
            offset: 0,
            length: 1,
            scale: 1.0,
            offset_value: 0.0,
            min_value: 0.0,
            max_value: 100.0,
            decimal_places: 0,
            category: ChannelCategory::MhdPlus,
            read_method: ChannelReadMethod::RamAddress { address: 0x0000_0000 },
            alert: None,
        },
    ]
}
