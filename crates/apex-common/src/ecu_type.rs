//! ECU type definitions, memory maps, and protocol parameters.
//!
//! Contains hardware-specific information for each supported BMW ECU type,
//! derived from reverse engineering of the RFTX flasher and community
//! documentation.
//!
//! # ECU Types
//!
//! | ECU Type | Engine(s) | Protocol | Processor | Notes |
//! |----------|-----------|----------|-----------|-------|
//! | MSD80 | N54 | KWP2000 | MPC5xx | Protocol modeled; KWP stack not implemented in this workspace yet |
//! | MSD81 | N54 | KWP2000 | MPC5xx | Protocol modeled; KWP stack not implemented in this workspace yet |
//! | MEVD17.2 | N55, S55 | UDS | TriCore | UDS supported |
//! | MG1 | B58, B48 | UDS | TriCore TC277 | UDS supported; bench unlock typically required |
//! | MD1 | S58 | UDS | TriCore TC277 | UDS supported; bench unlock typically required |

use serde::{Deserialize, Serialize};

/// BMW ECU type (DME hardware variant).
///
/// Determines the communication protocol, memory layout, security algorithm,
/// and flash procedure to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EcuType {
    /// Bosch MSD80 (N54 engine, E-series).
    ///
    /// KWP2000 protocol, XOR security, direct OBD flash with RSA bypass.
    Msd80,
    /// Bosch MSD81 (N54 engine, E-series).
    ///
    /// Same as MSD80 but later production. KWP2000, XOR security.
    Msd81,
    /// Bosch MEVD17.2 (N55, S55 engines, F-series).
    ///
    /// UDS protocol, CRC security, direct OBD flash with RSA bypass.
    Mevd172,
    /// Bosch MG1 / MDG1 (B58, B48 engines, F/G-series).
    ///
    /// UDS protocol, CRC security, **bench unlock required** before OBD flash.
    /// Supported up to ~06/2020 production. Post-06/2020 may have additional
    /// HSM protections.
    Mg1,
    /// Bosch MD1 (S58 engine, G-series).
    ///
    /// UDS protocol, CRC security, **bench unlock required** before OBD flash.
    Md1,
}

impl EcuType {
    /// Best-effort mapping from engine family to ECU type.
    ///
    /// Some engine families map to multiple ECU types (e.g. B48/B58 both use MG1);
    /// this returns a default for flash/backup logic.
    pub fn from_engine_family(family: crate::EngineFamily) -> Self {
        match family {
            crate::EngineFamily::B58 | crate::EngineFamily::B48Gen2 => EcuType::Mg1,
            crate::EngineFamily::N54 => EcuType::Msd80,
            crate::EngineFamily::N55 => EcuType::Mevd172,
            crate::EngineFamily::S55 => EcuType::Mevd172,
            crate::EngineFamily::S58 => EcuType::Md1,
            crate::EngineFamily::S63 => EcuType::Mg1,
            crate::EngineFamily::N13 => EcuType::Mevd172,
        }
    }

    /// The diagnostic protocol used by this ECU type.
    pub fn protocol(&self) -> DiagProtocol {
        match self {
            Self::Msd80 | Self::Msd81 => DiagProtocol::Kwp2000,
            Self::Mevd172 | Self::Mg1 | Self::Md1 => DiagProtocol::Uds,
        }
    }

    /// Whether this ECU requires a bench unlock before OBD flashing.
    ///
    /// MG1 and MD1 ECUs typically require a one-time physical bench unlock
    /// before OBD flashing is possible/safe.
    pub fn requires_bench_unlock(&self) -> bool {
        matches!(self, Self::Mg1 | Self::Md1)
    }

    /// Get the memory map for this ECU type.
    pub fn memory_map(&self) -> EcuMemoryMap {
        match self {
            Self::Msd80 => MSD80_MEMORY_MAP,
            Self::Msd81 => MSD81_MEMORY_MAP,
            Self::Mevd172 => MEVD172_MEMORY_MAP,
            Self::Mg1 => MG1_MEMORY_MAP,
            Self::Md1 => MD1_MEMORY_MAP,
        }
    }
}

impl std::fmt::Display for EcuType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Msd80 => write!(f, "MSD80"),
            Self::Msd81 => write!(f, "MSD81"),
            Self::Mevd172 => write!(f, "MEVD17.2"),
            Self::Mg1 => write!(f, "MG1"),
            Self::Md1 => write!(f, "MD1"),
        }
    }
}

/// Diagnostic protocol used for ECU communication.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiagProtocol {
    /// KWP2000 (Keyword Protocol 2000) — used by older ECUs (MSD80/81).
    ///
    /// Uses service IDs like 0x10 (StartDiagnosticSession with 0x85),
    /// 0x1A (ReadEcuIdentification), 0x23 (ReadMemoryByAddress).
    Kwp2000,
    /// UDS (Unified Diagnostic Services, ISO 14229) — used by newer ECUs.
    ///
    /// Uses standard ISO 14229 service IDs: 0x10, 0x22, 0x27, 0x34, etc.
    Uds,
}

impl std::fmt::Display for DiagProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Kwp2000 => write!(f, "KWP2000"),
            Self::Uds => write!(f, "UDS"),
        }
    }
}

/// A named memory sector within the ECU flash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemorySector {
    /// Human-readable sector name.
    pub name: &'static str,
    /// Start address in ECU flash.
    pub start: u32,
    /// Size of the sector in bytes.
    pub size: u32,
    /// Whether this sector is protected (read-only under normal conditions).
    ///
    /// Protected sectors include the bootloader and program code. The
    /// calibration sector is typically writable after security access.
    pub protected: bool,
}

/// ECU flash memory layout and communication parameters.
///
/// Data derived from RFTX flasher source and community reverse engineering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EcuMemoryMap {
    /// Start address of the ECU's flash memory.
    pub flash_start: u32,
    /// Total size of flash memory in bytes.
    pub flash_size: u32,
    /// Erase/program block size in bytes.
    pub block_size: u32,
    /// Maximum transfer data payload size for UDS 0x36 TransferData.
    pub transfer_size: u32,
    /// Whether erase is required before writing.
    pub erase_required: bool,
    /// Memory sector definitions (bootloader, calibration, program).
    pub sectors: &'static [MemorySector],
}

impl EcuMemoryMap {
    /// Get the calibration sector (the writable tune data area).
    ///
    /// Returns `None` if no unprotected sector is found.
    pub fn calibration_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| !s.protected)
    }

    /// Get the bootloader sector.
    pub fn bootloader_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| s.name == "Bootloader")
    }

    /// Get the program sector.
    pub fn program_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| s.name == "Program")
    }
}

// ---------------------------------------------------------------------------
// ECU Memory Maps (from RFTX Flasher reverse engineering)
// ---------------------------------------------------------------------------

/// MSD80 (N54) memory sectors.
const MSD80_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x80_0000,
        size: 0x1_0000, // 64 KB
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x81_0000,
        size: 0x4_0000, // 256 KB
        protected: false,
    },
    MemorySector {
        name: "Program",
        start: 0x85_0000,
        size: 0xB_0000, // 704 KB
        protected: true,
    },
];

/// MSD80 memory map.
pub const MSD80_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x80_0000,
    flash_size: 0x10_0000, // 1 MB
    block_size: 0x1000,    // 4 KB
    transfer_size: 0x200,  // 512 bytes
    erase_required: true,
    sectors: MSD80_SECTORS,
};

/// MSD81 (N54 late) memory sectors.
const MSD81_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x80_0000,
        size: 0x1_0000, // 64 KB
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x81_0000,
        size: 0x4_0000, // 256 KB
        protected: false,
    },
    MemorySector {
        name: "Program",
        start: 0x85_0000,
        size: 0xB_0000, // 704 KB
        protected: true,
    },
];

/// MSD81 memory map.
pub const MSD81_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x80_0000,
    flash_size: 0x10_0000, // 1 MB
    block_size: 0x1000,    // 4 KB
    transfer_size: 0x200,  // 512 bytes
    erase_required: true,
    sectors: MSD81_SECTORS,
};

/// MEVD17.2 (N55, S55) memory sectors.
const MEVD172_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x80_0000,
        size: 0x1_0000, // 64 KB
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x81_0000,
        size: 0x8_0000, // 512 KB
        protected: false,
    },
    MemorySector {
        name: "Program",
        start: 0x89_0000,
        size: 0x17_0000, // 1472 KB
        protected: true,
    },
];

/// MEVD17.2 memory map.
pub const MEVD172_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x80_0000,
    flash_size: 0x20_0000, // 2 MB
    block_size: 0x1000,    // 4 KB
    transfer_size: 0x800,  // 2 KB
    erase_required: true,
    sectors: MEVD172_SECTORS,
};

/// MG1 (B58, B48) memory sectors.
const MG1_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x80_0000,
        size: 0x1_0000, // 64 KB
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x81_0000,
        size: 0x3_0000, // 192 KB
        protected: false,
    },
    MemorySector {
        name: "Program",
        start: 0x84_0000,
        size: 0xC_0000, // 768 KB
        protected: true,
    },
];

/// MG1 memory map.
pub const MG1_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x80_0000,
    flash_size: 0x10_0000, // 1 MB
    block_size: 0x1000,    // 4 KB
    transfer_size: 0x400,  // 1 KB
    erase_required: true,
    sectors: MG1_SECTORS,
};

/// MD1 (S58) memory sectors.
const MD1_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x80_0000,
        size: 0x1_0000, // 64 KB
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x81_0000,
        size: 0x3_0000, // 192 KB
        protected: false,
    },
    MemorySector {
        name: "Program",
        start: 0x84_0000,
        size: 0xC_0000, // 768 KB
        protected: true,
    },
];

/// MD1 memory map.
pub const MD1_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x80_0000,
    flash_size: 0x10_0000, // 1 MB
    block_size: 0x1000,    // 4 KB
    transfer_size: 0x400,  // 1 KB
    erase_required: true,
    sectors: MD1_SECTORS,
};

/// CAN arbitration IDs for BMW diagnostic communication.
///
/// These are the standard CAN IDs used by BMW's DCAN protocol.
pub mod can_ids {
    /// Tester → ECU request CAN ID.
    pub const DIAG_REQUEST: u32 = 0x6F1;
    /// ECU → Tester response CAN ID (DME).
    pub const DIAG_RESPONSE_DME: u32 = 0x6F9;
}

/// BMW-specific UDS routine IDs used during flash operations.
pub mod routines {
    /// Erase flash memory (RoutineControl 0x31).
    pub const ERASE_MEMORY: u16 = 0xFF00;
    /// Check programming dependencies after flash.
    pub const CHECK_PROGRAMMING_DEPENDENCIES: u16 = 0xFF01;
    /// Erase a specific flash sector.
    pub const ERASE_MEMORY_SECTOR: u16 = 0xFF02;
    /// Verify programming integrity (checksum/hash).
    pub const CHECK_PROGRAMMING_INTEGRITY: u16 = 0xFF03;
}

/// BMW-specific UDS Data Identifiers (DIDs).
pub mod dids {
    /// ECU Spare Part Number.
    ///
    /// Often a BMW part number string (e.g. digits).
    pub const SPARE_PART_NUMBER: u16 = 0xF187;
    /// ECU Software Number (implementation-specific; often an identifier string).
    pub const ECU_SW_NUMBER: u16 = 0xF188;
    /// Vehicle Identification Number (VIN) — 17 ASCII chars.
    pub const VIN: u16 = 0xF190;
    /// ECU System Supplier Identifier.
    pub const SYSTEM_SUPPLIER_ID: u16 = 0xF18A;
    /// Application Software Identification (SW version).
    pub const SW_VERSION: u16 = 0xF189;
    /// Hardware Version.
    pub const HW_VERSION: u16 = 0xF191;
    /// Boot Software Identification.
    pub const BOOT_SW_ID: u16 = 0xF180;
    /// Battery Voltage (2 bytes, value / 10.0 = volts).
    pub const BATTERY_VOLTAGE: u16 = 0xF405;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mg1_memory_map_is_consistent() {
        let map = MG1_MEMORY_MAP;
        assert_eq!(map.flash_start, 0x80_0000);
        assert_eq!(map.flash_size, 0x10_0000);

        let cal = map.calibration_sector().unwrap();
        assert_eq!(cal.start, 0x81_0000);
        assert_eq!(cal.size, 0x3_0000);
        assert!(!cal.protected);
    }

    #[test]
    fn mevd172_is_larger_than_mg1() {
        let mevd = MEVD172_MEMORY_MAP.flash_size;
        let mg1 = MG1_MEMORY_MAP.flash_size;
        assert!(
            mevd > mg1,
            "MEVD17.2 ({mevd}) should be larger than MG1 ({mg1})"
        );
    }

    #[test]
    fn bench_unlock_required_for_mg1_md1() {
        assert!(EcuType::Mg1.requires_bench_unlock());
        assert!(EcuType::Md1.requires_bench_unlock());
        assert!(!EcuType::Msd80.requires_bench_unlock());
        assert!(!EcuType::Msd81.requires_bench_unlock());
        assert!(!EcuType::Mevd172.requires_bench_unlock());
    }

    #[test]
    fn protocol_detection() {
        assert_eq!(EcuType::Msd80.protocol(), DiagProtocol::Kwp2000);
        assert_eq!(EcuType::Msd81.protocol(), DiagProtocol::Kwp2000);
        assert_eq!(EcuType::Mevd172.protocol(), DiagProtocol::Uds);
        assert_eq!(EcuType::Mg1.protocol(), DiagProtocol::Uds);
        assert_eq!(EcuType::Md1.protocol(), DiagProtocol::Uds);
    }

    #[test]
    fn all_ecu_types_have_memory_maps() {
        let types = [
            EcuType::Msd80,
            EcuType::Msd81,
            EcuType::Mevd172,
            EcuType::Mg1,
            EcuType::Md1,
        ];
        for ecu_type in &types {
            let map = ecu_type.memory_map();
            assert!(map.flash_start > 0, "{ecu_type} flash_start is 0");
            assert!(map.flash_size > 0, "{ecu_type} flash_size is 0");
            assert!(map.block_size > 0, "{ecu_type} block_size is 0");
            assert!(map.transfer_size > 0, "{ecu_type} transfer_size is 0");
            assert!(
                map.calibration_sector().is_some(),
                "{ecu_type} has no calibration sector"
            );
            assert!(
                map.bootloader_sector().is_some(),
                "{ecu_type} has no bootloader sector"
            );
            assert!(
                map.program_sector().is_some(),
                "{ecu_type} has no program sector"
            );
        }
    }

    #[test]
    fn all_engine_families_map_to_ecu_type() {
        let families = [
            crate::EngineFamily::B58,
            crate::EngineFamily::N54,
            crate::EngineFamily::N55,
            crate::EngineFamily::S55,
            crate::EngineFamily::S58,
            crate::EngineFamily::S63,
            crate::EngineFamily::N13,
            crate::EngineFamily::B48Gen2,
        ];
        for family in &families {
            let ecu_type = EcuType::from_engine_family(*family);
            let map = ecu_type.memory_map();
            assert!(
                map.calibration_sector().is_some(),
                "no cal sector for {family}"
            );
        }
    }

    #[test]
    fn calibration_sizes_match_known_values() {
        // MSD80/81: 256 KB cal
        assert_eq!(
            MSD80_MEMORY_MAP.calibration_sector().unwrap().size,
            0x4_0000
        );
        assert_eq!(
            MSD81_MEMORY_MAP.calibration_sector().unwrap().size,
            0x4_0000
        );
        // MEVD17.2: 512 KB cal
        assert_eq!(
            MEVD172_MEMORY_MAP.calibration_sector().unwrap().size,
            0x8_0000
        );
        // MG1: 192 KB cal
        assert_eq!(MG1_MEMORY_MAP.calibration_sector().unwrap().size, 0x3_0000);
        // MD1: 192 KB cal
        assert_eq!(MD1_MEMORY_MAP.calibration_sector().unwrap().size, 0x3_0000);
    }

    #[test]
    fn sectors_dont_overlap() {
        let maps = [
            ("MSD80", MSD80_MEMORY_MAP),
            ("MSD81", MSD81_MEMORY_MAP),
            ("MEVD172", MEVD172_MEMORY_MAP),
            ("MG1", MG1_MEMORY_MAP),
            ("MD1", MD1_MEMORY_MAP),
        ];
        for (name, map) in &maps {
            for (i, s1) in map.sectors.iter().enumerate() {
                for s2 in map.sectors.iter().skip(i + 1) {
                    let s1_end = s1.start + s1.size;
                    let s2_end = s2.start + s2.size;
                    assert!(
                        s1_end <= s2.start || s2_end <= s1.start,
                        "{name}: sectors '{}' and '{}' overlap",
                        s1.name,
                        s2.name
                    );
                }
            }
        }
    }

    #[test]
    fn ecu_type_display() {
        assert_eq!(format!("{}", EcuType::Msd80), "MSD80");
        assert_eq!(format!("{}", EcuType::Msd81), "MSD81");
        assert_eq!(format!("{}", EcuType::Mevd172), "MEVD17.2");
        assert_eq!(format!("{}", EcuType::Mg1), "MG1");
        assert_eq!(format!("{}", EcuType::Md1), "MD1");
    }

    #[test]
    fn diag_protocol_display() {
        assert_eq!(format!("{}", DiagProtocol::Kwp2000), "KWP2000");
        assert_eq!(format!("{}", DiagProtocol::Uds), "UDS");
    }

    #[test]
    fn ecu_type_serde_roundtrip() {
        let types = [
            EcuType::Msd80,
            EcuType::Msd81,
            EcuType::Mevd172,
            EcuType::Mg1,
            EcuType::Md1,
        ];
        for t in &types {
            let json = serde_json::to_string(t).expect("serialize");
            let decoded: EcuType = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, t);
        }
    }

    #[test]
    fn transfer_size_is_power_of_two() {
        let maps = [
            MSD80_MEMORY_MAP,
            MSD81_MEMORY_MAP,
            MEVD172_MEMORY_MAP,
            MG1_MEMORY_MAP,
            MD1_MEMORY_MAP,
        ];
        for map in &maps {
            assert!(
                map.transfer_size.is_power_of_two(),
                "transfer_size {} is not a power of 2",
                map.transfer_size
            );
        }
    }

    #[test]
    fn can_ids_are_correct() {
        assert_eq!(can_ids::DIAG_REQUEST, 0x6F1);
        assert_eq!(can_ids::DIAG_RESPONSE_DME, 0x6F9);
    }

    #[test]
    fn routine_ids_are_correct() {
        assert_eq!(routines::ERASE_MEMORY, 0xFF00);
        assert_eq!(routines::CHECK_PROGRAMMING_DEPENDENCIES, 0xFF01);
    }

    #[test]
    fn dids_vin_is_standard() {
        assert_eq!(dids::VIN, 0xF190);
    }
}
