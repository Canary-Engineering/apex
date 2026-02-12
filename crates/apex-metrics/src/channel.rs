//! Monitoring channel definitions.
//!
//! Each channel represents a data point readable from the ECU
//! (e.g., boost pressure, coolant temp, AFR, knock count).
//! Channel definitions are engine/ROM-specific.

use serde::{Deserialize, Serialize};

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
        };
        let json = serde_json::to_string(&ch).expect("serialize");
        let decoded: ChannelDefinition = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.id, "boost_psi");
        assert_eq!(decoded.did, 0xF40E);
        assert!((decoded.scale - 0.1).abs() < f64::EPSILON);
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
}
