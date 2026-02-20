//! Static database of supported BMW vehicles.
//!
//! Maps chassis codes, model names, and production years to engine families
//! for ECU identification and compatibility checks.

use crate::ecu::Platform;
use crate::EngineFamily;

/// BMW chassis generation grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChassisGeneration {
    /// E-series (E82, E9x, E60, etc.).
    ESeries,
    /// F-series (F2x, F3x, F8x, etc.).
    FSeries,
    /// G-series (G0x, G2x, G8x, A90, etc.).
    GSeries,
}

impl From<ChassisGeneration> for Platform {
    fn from(gen: ChassisGeneration) -> Self {
        match gen {
            ChassisGeneration::ESeries => Platform::ESeries,
            ChassisGeneration::FSeries => Platform::FSeries,
            ChassisGeneration::GSeries => Platform::GSeries,
        }
    }
}

impl std::fmt::Display for ChassisGeneration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ESeries => write!(f, "E-Series"),
            Self::FSeries => write!(f, "F-Series"),
            Self::GSeries => write!(f, "G-Series"),
        }
    }
}

/// A single supported vehicle entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VehicleEntry {
    /// Marketing model name (e.g. "M340i").
    pub model_name: &'static str,
    /// BMW chassis code (e.g. "F30", "G20", "A90").
    pub chassis_code: &'static str,
    /// Engine family installed.
    pub engine_family: EngineFamily,
    /// Chassis generation.
    pub generation: ChassisGeneration,
    /// First model year of production.
    pub year_start: u16,
    /// Last model year of production (`None` = still in production).
    pub year_end: Option<u16>,
}

static VEHICLES: &[VehicleEntry] = &[
    // B58
    VehicleEntry {
        model_name: "M140i",
        chassis_code: "F2x",
        engine_family: EngineFamily::B58,
        generation: ChassisGeneration::FSeries,
        year_start: 2016,
        year_end: Some(2019),
    },
    VehicleEntry {
        model_name: "M240i",
        chassis_code: "F2x",
        engine_family: EngineFamily::B58,
        generation: ChassisGeneration::FSeries,
        year_start: 2016,
        year_end: Some(2021),
    },
    VehicleEntry {
        model_name: "340i",
        chassis_code: "F3x",
        engine_family: EngineFamily::B58,
        generation: ChassisGeneration::FSeries,
        year_start: 2015,
        year_end: Some(2019),
    },
    VehicleEntry {
        model_name: "440i",
        chassis_code: "F3x",
        engine_family: EngineFamily::B58,
        generation: ChassisGeneration::FSeries,
        year_start: 2016,
        year_end: Some(2020),
    },
    VehicleEntry {
        model_name: "X3 M40i",
        chassis_code: "G01",
        engine_family: EngineFamily::B58,
        generation: ChassisGeneration::GSeries,
        year_start: 2017,
        year_end: None,
    },
    VehicleEntry {
        model_name: "Supra",
        chassis_code: "A90",
        engine_family: EngineFamily::B58,
        generation: ChassisGeneration::GSeries,
        year_start: 2020,
        year_end: None,
    },
    VehicleEntry {
        model_name: "M340i",
        chassis_code: "G2x",
        engine_family: EngineFamily::B58,
        generation: ChassisGeneration::GSeries,
        year_start: 2019,
        year_end: None,
    },
    VehicleEntry {
        model_name: "Z4 M40i",
        chassis_code: "G29",
        engine_family: EngineFamily::B58,
        generation: ChassisGeneration::GSeries,
        year_start: 2019,
        year_end: None,
    },
    // N54
    VehicleEntry {
        model_name: "335i",
        chassis_code: "E9x",
        engine_family: EngineFamily::N54,
        generation: ChassisGeneration::ESeries,
        year_start: 2007,
        year_end: Some(2010),
    },
    // N55
    VehicleEntry {
        model_name: "M235i",
        chassis_code: "F2x",
        engine_family: EngineFamily::N55,
        generation: ChassisGeneration::FSeries,
        year_start: 2013,
        year_end: Some(2016),
    },
    // S55
    VehicleEntry {
        model_name: "M3",
        chassis_code: "F80",
        engine_family: EngineFamily::S55,
        generation: ChassisGeneration::FSeries,
        year_start: 2014,
        year_end: Some(2019),
    },
    VehicleEntry {
        model_name: "M4",
        chassis_code: "F82",
        engine_family: EngineFamily::S55,
        generation: ChassisGeneration::FSeries,
        year_start: 2014,
        year_end: Some(2020),
    },
    // S58
    VehicleEntry {
        model_name: "M3",
        chassis_code: "G80",
        engine_family: EngineFamily::S58,
        generation: ChassisGeneration::GSeries,
        year_start: 2021,
        year_end: None,
    },
    VehicleEntry {
        model_name: "M4",
        chassis_code: "G82",
        engine_family: EngineFamily::S58,
        generation: ChassisGeneration::GSeries,
        year_start: 2021,
        year_end: None,
    },
];

/// Returns the full static list of supported vehicles.
pub fn supported_vehicles() -> &'static [VehicleEntry] {
    VEHICLES
}

/// Returns all vehicles using a given engine family.
pub fn vehicles_for_engine(family: EngineFamily) -> Vec<&'static VehicleEntry> {
    VEHICLES
        .iter()
        .filter(|v| v.engine_family == family)
        .collect()
}

/// Checks whether a chassis code is present in the supported vehicles list.
pub fn is_chassis_supported(chassis: &str) -> bool {
    VEHICLES.iter().any(|v| v.chassis_code == chassis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_vehicles_not_empty() {
        assert!(!supported_vehicles().is_empty());
    }

    #[test]
    fn b58_vehicles_present() {
        let b58 = vehicles_for_engine(EngineFamily::B58);
        assert!(b58.len() >= 8, "expected at least 8 B58 vehicles, got {}", b58.len());
        let names: Vec<&str> = b58.iter().map(|v| v.model_name).collect();
        assert!(names.contains(&"M340i"));
        assert!(names.contains(&"Supra"));
        assert!(names.contains(&"Z4 M40i"));
    }

    #[test]
    fn n54_vehicles_present() {
        let n54 = vehicles_for_engine(EngineFamily::N54);
        assert_eq!(n54.len(), 1);
        assert_eq!(n54[0].model_name, "335i");
        assert_eq!(n54[0].chassis_code, "E9x");
    }

    #[test]
    fn s55_vehicles_present() {
        let s55 = vehicles_for_engine(EngineFamily::S55);
        assert_eq!(s55.len(), 2);
    }

    #[test]
    fn s58_vehicles_present() {
        let s58 = vehicles_for_engine(EngineFamily::S58);
        assert_eq!(s58.len(), 2);
        assert!(s58.iter().any(|v| v.chassis_code == "G80"));
    }

    #[test]
    fn is_chassis_supported_known() {
        assert!(is_chassis_supported("F30") || is_chassis_supported("F3x"));
        assert!(is_chassis_supported("G29"));
        assert!(is_chassis_supported("A90"));
    }

    #[test]
    fn is_chassis_supported_unknown() {
        assert!(!is_chassis_supported("X99"));
        assert!(!is_chassis_supported(""));
    }

    #[test]
    fn chassis_generation_display() {
        assert_eq!(format!("{}", ChassisGeneration::ESeries), "E-Series");
        assert_eq!(format!("{}", ChassisGeneration::FSeries), "F-Series");
        assert_eq!(format!("{}", ChassisGeneration::GSeries), "G-Series");
    }

    #[test]
    fn chassis_generation_to_platform() {
        assert_eq!(Platform::from(ChassisGeneration::ESeries), Platform::ESeries);
        assert_eq!(Platform::from(ChassisGeneration::GSeries), Platform::GSeries);
    }

    #[test]
    fn all_vehicles_have_valid_years() {
        for v in supported_vehicles() {
            assert!(v.year_start >= 2000, "{} has invalid year_start", v.model_name);
            if let Some(end) = v.year_end {
                assert!(end >= v.year_start, "{} year_end < year_start", v.model_name);
            }
        }
    }
}
