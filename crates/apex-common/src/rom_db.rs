//! ROM / ECU variant database.
//!
//! Populated from XDF file analysis and MHD v5.18.0 reverse engineering
//! (207-ROM flash address table). Each entry maps an ECU software version
//! to its flash parameters.
//!
//! The `cal_start` field is `None` for most entries because it varies per ROM
//! and is determined at runtime via ERCOSEK DEADBEEF header parsing. The
//! memory map provides the flash extent and sector layout needed for
//! backup/flash sizing.

use crate::ecu_type::{
    EcuMemoryMap, MD1_MEMORY_MAP, MEVD172_MEMORY_MAP, MG1CS003_MPC5777M_MEMORY_MAP,
    MG1CS024_MEMORY_MAP, MG1_MEMORY_MAP,
    MSD80_MEMORY_MAP, MSD81_MEMORY_MAP,
};
use crate::{EcuId, EcuType, EngineFamily};

/// Wildcard for hardware part number matching.
///
/// XDF-verified ROMs use this because the exact HW part number per SW version
/// can only be determined by reading DID F187 from a real ECU.
const MATCH_ANY: &str = "MATCH_ANY";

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
    pub ecu_type: EcuType,
    pub memory_map: EcuMemoryMap,
    /// ROM-specific calibration start offset (flash offset, NOT PFlash address).
    /// If `Some`, overrides `memory_map.calibration_sector().start`.
    /// Usually `None` — determined at runtime from ERCOSEK headers.
    pub cal_start: Option<u32>,
    pub vin_offset: Option<u32>,
    pub notes: &'static str,
}

/// Macro to reduce boilerplate for ROM entries with MATCH_ANY hw.
macro_rules! rom {
    ($family:ident, $sw:literal, $ecu:ident, $map:expr, $notes:literal) => {
        RomDefinition {
            key: RomKey { engine_family: EngineFamily::$family, hw_part_number: MATCH_ANY, sw_version: $sw },
            ecu_type: EcuType::$ecu,
            memory_map: $map,
            cal_start: None,
            vin_offset: None,
            notes: $notes,
        }
    };
}

static ROMS: &[RomDefinition] = &[
    // =====================================================================
    // Test-only ROMs (keyed to "1.0.0-test", never match real vehicles)
    // =====================================================================
    RomDefinition {
        key: RomKey { engine_family: EngineFamily::B58, hw_part_number: "8631711", sw_version: "1.0.0-test" },
        ecu_type: EcuType::Mg1, memory_map: MG1_MEMORY_MAP, cal_start: None, vin_offset: None,
        notes: "TEST ONLY",
    },
    RomDefinition {
        key: RomKey { engine_family: EngineFamily::B48Gen2, hw_part_number: "8631711", sw_version: "1.0.0-test" },
        ecu_type: EcuType::Mg1, memory_map: MG1_MEMORY_MAP, cal_start: None, vin_offset: None,
        notes: "TEST ONLY",
    },
    RomDefinition {
        key: RomKey { engine_family: EngineFamily::S63, hw_part_number: "8631711", sw_version: "1.0.0-test" },
        ecu_type: EcuType::Mg1, memory_map: MG1_MEMORY_MAP, cal_start: None, vin_offset: None,
        notes: "TEST ONLY",
    },
    RomDefinition {
        key: RomKey { engine_family: EngineFamily::S58, hw_part_number: "8631711", sw_version: "1.0.0-test" },
        ecu_type: EcuType::Md1, memory_map: MD1_MEMORY_MAP, cal_start: None, vin_offset: None,
        notes: "TEST ONLY",
    },

    // =====================================================================
    // B58 Gen1 — MG1CS003 (MPC5777M or TC298)
    // Source: BMW-XDFs/B58gen1/, MHD table (30 ROMs in this extent)
    //
    // ROMs with a reference bin in BMW-XDFs/B58gen1/ use the dump-verified
    // MPC5777M map (7.5 MB, DST at 0x680000); the rest keep the MHD-table
    // extent until a dump confirms their layout.
    // =====================================================================
    rom!(B58, "00003076501103", Mg1, MG1CS003_MPC5777M_MEMORY_MAP, "B58 Gen1 (MPC5777M) — dump verified"),
    rom!(B58, "00003076501D02", Mg1, MG1CS003_MPC5777M_MEMORY_MAP, "B58 Gen1 (MPC5777M) — dump verified"),
    rom!(B58, "000030765A3205", Mg1, MG1_MEMORY_MAP, "B58 Gen1 — XDF verified"),
    rom!(B58, "000030765A3C06", Mg1, MG1CS003_MPC5777M_MEMORY_MAP, "B58 Gen1 (MPC5777M) — dump verified"),
    rom!(B58, "000030765A5005", Mg1, MG1_MEMORY_MAP, "B58 Gen1 — XDF verified"),
    rom!(B58, "00003081501102", Mg1, MG1CS003_MPC5777M_MEMORY_MAP, "B58 Gen1 (MPC5777M) — dump verified"),
    rom!(B58, "00003081501D04", Mg1, MG1CS003_MPC5777M_MEMORY_MAP, "B58 Gen1 (MPC5777M) — dump verified"),
    rom!(B58, "00007972000505", Mg1, MG1_MEMORY_MAP, "B58 Gen1 — XDF verified"),
    rom!(B58, "00007972000705", Mg1, MG1CS003_MPC5777M_MEMORY_MAP, "B58 Gen1 (MPC5777M) — dump verified"),

    // =====================================================================
    // B58 Gen2 — MG1CS024 (TC298), flash_end=0x1C40000
    // Source: BMW-XDFs/B58gen2/, MHD table (larger flash extent)
    // =====================================================================
    rom!(B58, "00005D55289606", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5528AA06", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5528B405", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5528BE07", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5528BE09", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55327806", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55328C05", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55329606", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5532BE07", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5532BE09", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5532C808", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5532DC05", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5532E605", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553C6405", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553C6E05", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553C7805", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553C7807", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553C8207", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553C8C05", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553C9607", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553CA007", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553CA009", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553CAA08", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553CBE05", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D553CC805", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55461E08", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55463208", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55463C07", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55464605", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55465005", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55465A07", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55465A09", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55466408", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55467805", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55468205", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55502807", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55503705", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55503C05", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55504807", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55504809", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D5550480C", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55505008", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55506405", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55506406", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),
    rom!(B58, "00005D55508C05", Mg1, MG1CS024_MEMORY_MAP, "B58 Gen2 (MG1CS024) — XDF verified"),

    // =====================================================================
    // N55/S55/N13 — MEVD17.2 (TC1797), flash_end=0xC40000
    // Source: BMW-XDFs/F series N55 S55 N13/, MHD table (8-18 ROMs)
    // =====================================================================
    rom!(N55, "00000D07596401", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00000E2B3B0A01", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00000FEF81A001", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00001A841D1401", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00001A841D2801", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00001C41279601", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "000021571D8202", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "000021571DAA01", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "000021571DBE01", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00002DF2132801", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00005BA8134601", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00005BA8135001", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),
    rom!(N55, "00005BA8135A01", Mevd172, MEVD172_MEMORY_MAP, "N55/S55/N13 (MEVD17.2) — XDF verified"),

    // =====================================================================
    // S63 old — MEVD17.2.8 (TC1797), flash_end=0xC40000
    // Source: BMW-XDFs/S63/, pre-F90 (F10 M5, F12/F13 M6)
    // =====================================================================
    rom!(S63, "000010CA3B8C01", Mevd172, MEVD172_MEMORY_MAP, "S63 OLD (F10 M5 / F12 M6) — MEVD17.2.8"),
    rom!(S63, "000010CA598C01", Mevd172, MEVD172_MEMORY_MAP, "S63 OLD (F10 M5 / F12 M6) — MEVD17.2.8"),

    // =====================================================================
    // S63 new — MG1CS201 (TC298), flash_end=0x910000
    // Source: BMW-XDFs/S63/, F90 M5 and later
    // =====================================================================
    rom!(S63, "00004ACF0A3204", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF147803", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF1E6E05", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF1E7805", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF1E9605", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF1EA006", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF1EAA05", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF1EB405", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF286E05", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF287806", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF288205", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),
    rom!(S63, "00004ACF289605", Mg1, MG1_MEMORY_MAP, "S63 NEW (F90 M5) — MG1CS201, XDF verified"),

    // =====================================================================
    // S58 — MD1 (TC298), flash_end=0x1E60000
    // Source: BMW-XDFs/s58/, G80 M3 / G82 M4
    // =====================================================================
    rom!(S58, "00005C640A6405", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C640A8205", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C640A8C05", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C64143206", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C64143C05", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C64144606", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C64145007", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C64145A05", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C64146E06", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C64148205", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),
    rom!(S58, "00005C64148706", Md1, MD1_MEMORY_MAP, "S58 (MD1) — XDF verified"),

    // =====================================================================
    // N54 — MSD80/MSD81 (TC1796), flash_end=0x810000
    // Source: BMW-XDFs/N54/, E9x 335i
    // N54 ROMs use letter-code identifiers, not numeric
    // =====================================================================
    rom!(N54, "I8A0S", Msd80, MSD80_MEMORY_MAP, "N54 (MSD80) — XDF verified"),
    rom!(N54, "IJE0S", Msd80, MSD80_MEMORY_MAP, "N54 (MSD80) — XDF verified"),
    rom!(N54, "IKM0S", Msd81, MSD81_MEMORY_MAP, "N54 (MSD81) — XDF verified"),
    rom!(N54, "INA0S", Msd81, MSD81_MEMORY_MAP, "N54 (MSD81) — XDF verified"),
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
/// Matches engine family + SW version. HW part number matches if either
/// the database entry is `MATCH_ANY` or it equals the provided value.
pub fn lookup_by_strings(
    engine_family: EngineFamily,
    hw_part_number: &str,
    sw_version: &str,
) -> Option<&'static RomDefinition> {
    ROMS.iter().find(|rom| {
        rom.key.engine_family == engine_family
            && (rom.key.hw_part_number == MATCH_ANY || rom.key.hw_part_number == hw_part_number)
            && rom.key.sw_version == sw_version
    })
}

/// Total number of ROM definitions in the database.
pub fn rom_count() -> usize {
    ROMS.len()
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

    #[test]
    fn rom_count_is_populated() {
        assert!(rom_count() >= 98, "Expected at least 98 ROMs, got {}", rom_count());
    }

    #[test]
    fn b58_gen1_found() {
        let r = lookup_by_strings(EngineFamily::B58, "anything", "00003076501103");
        assert!(r.is_some(), "B58 Gen1 ROM not found");
        let r = r.unwrap();
        assert_eq!(r.ecu_type, EcuType::Mg1);
        assert_eq!(r.memory_map.flash_size, 0x78_0000);
        assert_eq!(r.memory_map.calibration_sector().unwrap().start, 0x68_0000);
    }

    #[test]
    fn b58_gen1_without_dump_keeps_mhd_extent() {
        let r = lookup_by_strings(EngineFamily::B58, "anything", "000030765A3205").unwrap();
        assert_eq!(r.memory_map.flash_size, 0x91_0000);
    }

    #[test]
    fn b58_gen2_uses_larger_flash() {
        let r = lookup_by_strings(EngineFamily::B58, "anything", "00005D55289606");
        assert!(r.is_some(), "B58 Gen2 ROM not found");
        let r = r.unwrap();
        assert_eq!(r.ecu_type, EcuType::Mg1);
        assert_eq!(r.memory_map.flash_size, 0x1C4_0000);
    }

    #[test]
    fn n55_found() {
        let r = lookup_by_strings(EngineFamily::N55, "anything", "00000D07596401");
        assert!(r.is_some(), "N55 ROM not found");
        assert_eq!(r.unwrap().ecu_type, EcuType::Mevd172);
    }

    #[test]
    fn s58_found() {
        let r = lookup_by_strings(EngineFamily::S58, "anything", "00005C640A6405");
        assert!(r.is_some(), "S58 ROM not found");
        assert_eq!(r.unwrap().ecu_type, EcuType::Md1);
    }

    #[test]
    fn s63_old_found() {
        let r = lookup_by_strings(EngineFamily::S63, "anything", "000010CA3B8C01");
        assert!(r.is_some(), "S63 old ROM not found");
        assert_eq!(r.unwrap().ecu_type, EcuType::Mevd172);
    }

    #[test]
    fn s63_new_found() {
        let r = lookup_by_strings(EngineFamily::S63, "anything", "00004ACF0A3204");
        assert!(r.is_some(), "S63 new ROM not found");
        assert_eq!(r.unwrap().ecu_type, EcuType::Mg1);
    }

    #[test]
    fn n54_found() {
        let r = lookup_by_strings(EngineFamily::N54, "anything", "I8A0S");
        assert!(r.is_some(), "N54 MSD80 ROM not found");
        assert_eq!(r.unwrap().ecu_type, EcuType::Msd80);

        let r = lookup_by_strings(EngineFamily::N54, "anything", "IKM0S");
        assert!(r.is_some(), "N54 MSD81 ROM not found");
        assert_eq!(r.unwrap().ecu_type, EcuType::Msd81);
    }

    #[test]
    fn match_any_works() {
        let r1 = lookup_by_strings(EngineFamily::B58, "some_hw_123", "00003076501103");
        let r2 = lookup_by_strings(EngineFamily::B58, "other_hw_456", "00003076501103");
        assert!(r1.is_some());
        assert!(r2.is_some());
        assert_eq!(r1.unwrap().key.sw_version, r2.unwrap().key.sw_version);
    }

    #[test]
    fn exact_hw_still_matches_test_entries() {
        let r = lookup_by_strings(EngineFamily::B58, "8631711", "1.0.0-test");
        assert!(r.is_some(), "Test ROM with exact HW should match");
    }
}
