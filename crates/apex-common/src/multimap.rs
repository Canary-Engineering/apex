//! MultiMap / map switching — support for multiple calibration maps and active map selection.
//!
//! ECUs that support advanced features can store multiple tune maps (e.g. Map 1 = Stock,
//! Map 2 = Sport, Map 3 = Race). The active map is selected at runtime via UDS routine
//! or by writing a selector byte in calibration. This module provides the types and
//! capability flags; the actual switch mechanism is implemented in apex-flash (during
//! flash) or apex-uds (runtime routine) per ECU.

use serde::{Deserialize, Serialize};

use crate::EngineFamily;

/// One-based map slot index (1 = Map 1, 2 = Map 2, etc.).
///
/// User-facing code, flash options, and the menu system all use 1-based
/// slot numbering. The conversion to 0-based ECU representation (where
/// needed) happens at the write boundary in `resolve_map_slot()` and
/// `write_active_map_slot()`.
pub type MapSlot = u8;

/// Maximum number of map slots supported by any ECU in this codebase.
pub const MAX_MAP_SLOTS: MapSlot = 8;

/// Capability and limits for MultiMap on a given ROM.
///
/// When `supports_multi_map` is true, the ECU can store multiple calibration maps
/// and switch between them (via UDS routine or calibration write). The active map
/// is persisted in the ECU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiMapCapability {
    /// Whether this ROM supports multiple maps and map switching.
    pub supports_multi_map: bool,
    /// Number of map slots (1 = single map only, 2..=8 = multi-map).
    pub map_slot_count: u8,
    /// How the active map is selected: UDS routine, or write to calibration address.
    pub switch_method: MapSwitchMethod,
}

/// How the ECU selects the active map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MapSwitchMethod {
    /// Active map is set via UDS Routine (e.g. StartRoutine with map index parameter).
    UdsRoutine,
    /// Active map index is stored at a fixed offset in calibration; flash/write updates it.
    CalibrationOffset,
    /// Method not yet determined for this ROM.
    Unknown,
}

/// Request to set the active map (for runtime switch or flash-time default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSwitchRequest {
    /// The map slot to activate (1-based: 1 = Map 1, 2 = Map 2, etc.).
    pub slot: MapSlot,
}

/// Returns MultiMap capability for an engine family.
///
/// Actual values should be derived from ROM database; this is a default for ECUs
/// that support advanced features.
pub fn multimap_capability(engine_family: EngineFamily) -> MultiMapCapability {
    match engine_family {
        EngineFamily::B58
        | EngineFamily::S58
        | EngineFamily::S55
        | EngineFamily::N55
        | EngineFamily::B48Gen2 => MultiMapCapability {
            supports_multi_map: true,
            map_slot_count: 4,
            switch_method: MapSwitchMethod::UdsRoutine,
        },
        EngineFamily::N54 | EngineFamily::S63 | EngineFamily::N13 => MultiMapCapability {
            supports_multi_map: true,
            map_slot_count: 2,
            switch_method: MapSwitchMethod::UdsRoutine,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EngineFamily;

    #[test]
    fn b58_has_multimap() {
        let cap = multimap_capability(EngineFamily::B58);
        assert!(cap.supports_multi_map);
        assert!(cap.map_slot_count >= 2);
    }

    #[test]
    fn all_families_have_multimap() {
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
            let cap = multimap_capability(*family);
            assert!(cap.supports_multi_map, "{family} should support multi-map");
            assert!(
                cap.map_slot_count >= 2,
                "{family} should have at least 2 map slots"
            );
            assert!(
                cap.map_slot_count <= MAX_MAP_SLOTS,
                "{family} exceeds MAX_MAP_SLOTS"
            );
        }
    }

    #[test]
    fn n54_has_2_slots() {
        let cap = multimap_capability(EngineFamily::N54);
        assert_eq!(cap.map_slot_count, 2);
    }

    #[test]
    fn b58_has_4_slots() {
        let cap = multimap_capability(EngineFamily::B58);
        assert_eq!(cap.map_slot_count, 4);
    }

    #[test]
    fn multimap_capability_serde_roundtrip() {
        let cap = multimap_capability(EngineFamily::B58);
        let json = serde_json::to_string(&cap).expect("serialize");
        let decoded: MultiMapCapability = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.map_slot_count, cap.map_slot_count);
        assert_eq!(decoded.switch_method, MapSwitchMethod::UdsRoutine);
    }

    #[test]
    fn map_switch_request_serde() {
        let req = MapSwitchRequest { slot: 3 };
        let json = serde_json::to_string(&req).expect("serialize");
        let decoded: MapSwitchRequest = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.slot, 3);
    }
}
