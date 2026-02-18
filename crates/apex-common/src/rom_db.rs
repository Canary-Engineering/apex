//! ROM / ECU variant database.
//!
//! This module is intentionally conservative: a ROM "definition" is a whitelist
//! entry that binds observed ECU identifiers (HW/SW strings) to the parameters
//! we need to safely interact with that ECU (memory layout, offsets, etc.).
//!
//! Why this exists:
//! - `EngineFamily` / `EcuType` is not enough to safely assume flash layout.
//! - Commercial tools read HW/SW IDs from the ECU and then select a ROM profile.
//! - We want the same behavior: refuse unknown combinations by default for
//!   high-risk operations (flashing), while still allowing explicit overrides.

use crate::ecu_type::{MD1_MEMORY_MAP, MEVD172_MEMORY_MAP, MG1_MEMORY_MAP};
use crate::{EcuId, EcuMemoryMap, EcuType, EngineFamily};

/// Key used to identify a ROM/ECU variant.
///
/// These strings come from UDS ReadDataByIdentifier (0x22) DIDs like:
/// - F187: spare part number (often BMW part number) -> `hw_part_number`
/// - F189: application software identification -> `sw_version`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RomKey {
    pub engine_family: EngineFamily,
    pub hw_part_number: &'static str,
    pub sw_version: &'static str,
}

/// ROM definition entry (whitelist).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RomDefinition {
    pub key: RomKey,

    /// ECU hardware type (MG1/MD1/MEVD17.2/etc) for this ROM.
    pub ecu_type: EcuType,

    /// Flash memory map used for backup/flash sizing and address selection.
    pub memory_map: EcuMemoryMap,

    /// Optional VIN offset within the calibration region (ROM-specific).
    pub vin_offset: Option<u32>,

    /// Free-form notes for humans (source of RE, etc).
    pub notes: &'static str,
}

// Keep this as a plain slice for easy auditing in diffs.
//
// Populate entries as you observe real ECUs (read via UDS DIDs).
static ROMS: &[RomDefinition] = &[
    // ---------------------------------------------------------------------
    // Test-only ROMs used by workspace mocks.
    //
    // These entries are intentionally keyed to the mock SW version
    // ("1.0.0-test") so they do not match real vehicles.
    // ---------------------------------------------------------------------
    RomDefinition {
        key: RomKey {
            engine_family: EngineFamily::B58,
            hw_part_number: "8631711",
            sw_version: "1.0.0-test",
        },
        ecu_type: EcuType::Mg1,
        memory_map: MG1_MEMORY_MAP,
        vin_offset: None,
        notes: "TEST ONLY (mock ECU IDs)",
    },
    RomDefinition {
        key: RomKey {
            engine_family: EngineFamily::B48Gen2,
            hw_part_number: "8631711",
            sw_version: "1.0.0-test",
        },
        ecu_type: EcuType::Mg1,
        memory_map: MG1_MEMORY_MAP,
        vin_offset: None,
        notes: "TEST ONLY (mock ECU IDs)",
    },
    RomDefinition {
        key: RomKey {
            engine_family: EngineFamily::S63,
            hw_part_number: "8631711",
            sw_version: "1.0.0-test",
        },
        ecu_type: EcuType::Mg1,
        memory_map: MG1_MEMORY_MAP,
        vin_offset: None,
        notes: "TEST ONLY (mock ECU IDs)",
    },
    RomDefinition {
        key: RomKey {
            engine_family: EngineFamily::S58,
            hw_part_number: "8631711",
            sw_version: "1.0.0-test",
        },
        ecu_type: EcuType::Md1,
        memory_map: MD1_MEMORY_MAP,
        vin_offset: None,
        notes: "TEST ONLY (mock ECU IDs)",
    },
    // -----------------------------------------------------------------
    // S63 old ROMs — use MEVD17.2.8 (NOT MG1!)
    //
    // These pre-F90 S63 ROMs (F10 M5, F12/F13 M6) run on MEVD17.2.8
    // (TriCore TC1797), while newer S63 ROMs (F90 M5) use MG1CS201
    // (TC298). The default EngineFamily::S63 → EcuType::Mg1 mapping is
    // WRONG for these old ROMs.
    //
    // The MEVD172 memory map is used here as the closest match, but it
    // is UNVERIFIED and may differ from the actual MEVD17.2.8 layout.
    // -----------------------------------------------------------------
    RomDefinition {
        key: RomKey {
            engine_family: EngineFamily::S63,
            hw_part_number: "UNKNOWN",
            sw_version: "000010CA3B8C01",
        },
        ecu_type: EcuType::Mevd172,
        memory_map: MEVD172_MEMORY_MAP,
        vin_offset: None,
        notes: "S63 OLD (F10 M5 / F12 M6) — MEVD17.2.8, NOT MG1. XDF source: BMW-XDFs/S63/",
    },
    RomDefinition {
        key: RomKey {
            engine_family: EngineFamily::S63,
            hw_part_number: "UNKNOWN",
            sw_version: "000010CA598C01",
        },
        ecu_type: EcuType::Mevd172,
        memory_map: MEVD172_MEMORY_MAP,
        vin_offset: None,
        notes: "S63 OLD (F10 M5 / F12 M6) — MEVD17.2.8, NOT MG1. XDF source: BMW-XDFs/S63/",
    },
];

/// Lookup a ROM definition by ECU ID (engine family + HW + SW).
pub fn lookup(ecu_id: &EcuId) -> Option<&'static RomDefinition> {
    lookup_by_strings(
        ecu_id.engine_family,
        &ecu_id.hw_part_number,
        &ecu_id.sw_version,
    )
}

/// Lookup a ROM definition by raw identifier strings.
///
/// Matches against the ROM database using the engine family, hardware part
/// number, and software version. Returns `None` if no exact match is found.
pub fn lookup_by_strings(
    engine_family: EngineFamily,
    hw_part_number: &str,
    sw_version: &str,
) -> Option<&'static RomDefinition> {
    ROMS.iter().find(|rom| {
        rom.key.engine_family == engine_family
            && rom.key.hw_part_number == hw_part_number
            && rom.key.sw_version == sw_version
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Platform;

    #[test]
    fn unknown_rom_returns_none() {
        let ecu_id = EcuId {
            engine_family: EngineFamily::B58,
            platform: Platform::GSeries,
            hw_part_number: "UNKNOWN_HW".into(),
            sw_version: "UNKNOWN_SW".into(),
            raw_ident: vec![],
        };
        assert!(lookup(&ecu_id).is_none());
    }
}
