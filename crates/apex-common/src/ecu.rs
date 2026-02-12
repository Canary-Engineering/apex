//! ECU identification, engine families, platforms, and ROM metadata.
//!
//! These types are used throughout Canary Apex to identify which vehicle,
//! engine, and ECU variant is being communicated with.

use serde::{Deserialize, Serialize};

/// Supported BMW engine families.
///
/// Each variant represents a distinct engine platform with its own ROM structure,
/// flash options, and calibration tables. The open core must support all variants;
/// B58 is the initial development target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EngineFamily {
    /// B58 — 3.0L inline-6 turbo (G20 340i, G29 Z4 M40i, A90 Supra, etc.)
    B58,
    /// N54 — 3.0L inline-6 twin-turbo (E90 335i, E60 535i, etc.)
    N54,
    /// N55 — 3.0L inline-6 single-turbo (F30 335i, F10 535i, etc.)
    N55,
    /// S55 — 3.0L inline-6 twin-turbo (F80 M3, F82 M4)
    S55,
    /// S58 — 3.0L inline-6 twin-turbo (G80 M3, G82 M4, G87 M2)
    S58,
    /// S63 — 4.4L V8 twin-turbo (F10 M5, F06 M6, F90 M5)
    S63,
    /// N13 — 1.6L inline-4 turbo (F20 118i, F30 316i)
    N13,
    /// B48 — 2.0L inline-4 turbo Gen2 (G20 330i, G42 230i)
    B48Gen2,
}

impl std::fmt::Display for EngineFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::B58 => write!(f, "B58"),
            Self::N54 => write!(f, "N54"),
            Self::N55 => write!(f, "N55"),
            Self::S55 => write!(f, "S55"),
            Self::S58 => write!(f, "S58"),
            Self::S63 => write!(f, "S63"),
            Self::N13 => write!(f, "N13"),
            Self::B48Gen2 => write!(f, "B48 Gen2"),
        }
    }
}

impl EngineFamily {
    /// One-byte tag for use in binary formats (e.g. tune file header).
    pub fn as_byte(self) -> u8 {
        match self {
            Self::B58 => 1,
            Self::N54 => 2,
            Self::N55 => 3,
            Self::S55 => 4,
            Self::S58 => 5,
            Self::S63 => 6,
            Self::N13 => 7,
            Self::B48Gen2 => 8,
        }
    }

    /// Parse engine family from a one-byte tag. Returns `None` for unknown bytes.
    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            1 => Some(Self::B58),
            2 => Some(Self::N54),
            3 => Some(Self::N55),
            4 => Some(Self::S55),
            5 => Some(Self::S58),
            6 => Some(Self::S63),
            7 => Some(Self::N13),
            8 => Some(Self::B48Gen2),
            _ => None,
        }
    }
}

/// BMW vehicle platform generation.
///
/// Determines CAN bus architecture, gateway behavior, and which diagnostic
/// protocols are available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Platform {
    /// E-series (E90, E60, E82, etc.) — older K-CAN / PT-CAN architecture.
    ESeries,
    /// F-series (F30, F10, F80, etc.) — BDC/FEM gateway, newer CAN layout.
    FSeries,
    /// G-series (G20, G80, G42, etc.) — latest architecture, may require
    /// FEMTO or bench unlock for some operations.
    GSeries,
}

impl std::fmt::Display for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ESeries => write!(f, "E-series"),
            Self::FSeries => write!(f, "F-series"),
            Self::GSeries => write!(f, "G-series"),
        }
    }
}

/// Unique identifier for a specific ECU (DME / TCU).
///
/// Populated during the initial ECU identification handshake. Contains
/// hardware and software version numbers needed to select the correct
/// ROM definition, flash procedure, and calibration tables.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EcuId {
    /// Engine family detected from the ECU identification response.
    pub engine_family: EngineFamily,
    /// Vehicle platform (E/F/G-series).
    pub platform: Platform,
    /// Hardware part number reported by the ECU (e.g., "8631711").
    pub hw_part_number: String,
    /// Software / calibration version string from the ECU.
    pub sw_version: String,
    /// Raw ECU identification bytes for diagnostics and logging.
    pub raw_ident: Vec<u8>,
}

/// Metadata about a specific ROM version.
///
/// Used to determine which flash options, calibration tables, and OTS maps
/// are applicable for the detected ECU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RomInfo {
    /// Engine family this ROM belongs to.
    pub engine_family: EngineFamily,
    /// Human-readable ROM name (e.g., "B58 Gen1 8631711 v2.3").
    pub name: String,
    /// ROM version identifier used for catalog lookups.
    pub version: String,
    /// Size of the calibration area in bytes.
    pub calibration_size: u32,
    /// Whether this ROM supports advanced tune features (MultiMap, FlexFuel, etc.).
    pub supports_advanced_features: bool,
    /// Whether this ROM supports TCU operations.
    pub supports_tcu: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_family_byte_roundtrip() {
        let families = [
            EngineFamily::B58,
            EngineFamily::N54,
            EngineFamily::N55,
            EngineFamily::S55,
            EngineFamily::S58,
            EngineFamily::S63,
            EngineFamily::N13,
            EngineFamily::B48Gen2,
        ];
        for family in &families {
            let byte = family.as_byte();
            let decoded = EngineFamily::from_byte(byte);
            assert_eq!(decoded, Some(*family), "roundtrip failed for {family}");
        }
    }

    #[test]
    fn engine_family_from_byte_unknown() {
        assert!(EngineFamily::from_byte(0).is_none());
        assert!(EngineFamily::from_byte(9).is_none());
        assert!(EngineFamily::from_byte(255).is_none());
    }

    #[test]
    fn engine_family_display() {
        assert_eq!(format!("{}", EngineFamily::B58), "B58");
        assert_eq!(format!("{}", EngineFamily::N54), "N54");
        assert_eq!(format!("{}", EngineFamily::B48Gen2), "B48 Gen2");
    }

    #[test]
    fn engine_family_serde_roundtrip() {
        for family in [
            EngineFamily::B58,
            EngineFamily::N54,
            EngineFamily::N55,
            EngineFamily::S55,
            EngineFamily::S58,
            EngineFamily::S63,
            EngineFamily::N13,
            EngineFamily::B48Gen2,
        ] {
            let json = serde_json::to_string(&family).expect("serialize");
            let decoded: EngineFamily = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, family);
        }
    }

    #[test]
    fn platform_display() {
        assert_eq!(format!("{}", Platform::ESeries), "E-series");
        assert_eq!(format!("{}", Platform::FSeries), "F-series");
        assert_eq!(format!("{}", Platform::GSeries), "G-series");
    }

    #[test]
    fn ecu_id_serde_roundtrip() {
        let id = EcuId {
            engine_family: EngineFamily::B58,
            platform: Platform::GSeries,
            hw_part_number: "8631711".into(),
            sw_version: "1.0.0".into(),
            raw_ident: vec![0x01, 0x02, 0x03],
        };
        let json = serde_json::to_string(&id).expect("serialize");
        let decoded: EcuId = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.engine_family, EngineFamily::B58);
        assert_eq!(decoded.hw_part_number, "8631711");
    }

    #[test]
    fn rom_info_serde_roundtrip() {
        let info = RomInfo {
            engine_family: EngineFamily::N55,
            name: "N55 MEVD17.2 v3".into(),
            version: "3.0.0".into(),
            calibration_size: 524288,
            supports_advanced_features: true,
            supports_tcu: false,
        };
        let json = serde_json::to_string(&info).expect("serialize");
        let decoded: RomInfo = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.calibration_size, 524288);
        assert!(decoded.supports_advanced_features);
    }

    #[test]
    fn engine_family_bytes_are_unique() {
        let families = [
            EngineFamily::B58,
            EngineFamily::N54,
            EngineFamily::N55,
            EngineFamily::S55,
            EngineFamily::S58,
            EngineFamily::S63,
            EngineFamily::N13,
            EngineFamily::B48Gen2,
        ];
        let bytes: Vec<u8> = families.iter().map(|f| f.as_byte()).collect();
        let mut sorted = bytes.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            bytes.len(),
            sorted.len(),
            "engine family bytes must be unique"
        );
    }
}
