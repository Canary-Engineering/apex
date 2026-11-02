//! ECU type definitions, memory maps, and protocol parameters.
//!
//! Contains hardware-specific information for each supported BMW ECU type.
//!
//! # Safety — Memory Map Verification Status
//!
//! Memory maps in this module combine data from three sources:
//! - RFTX flasher (original, **partially incorrect**)
//! - MHD Flasher v5.18.0 (commercial, 207 ROM definitions extracted)
//! - Bootmod3 v3.1.1 (commercial, Go agent with intact symbols)
//!
//! MHD and bootmod3 agree on the UDS address model: all TriCore-based BMW
//! ECUs use `0x80000000` (PFlash cached mirror) as the base address.
//! The full UDS address for `RequestDownload (0x34)` is
//! `PFLASH_BASE + offset`, where `offset` is the linear flash offset.
//!
//! **The calibration start address varies per ROM software version.** It is
//! NOT a fixed constant per ECU type. Each ROM version has a different PST/DST
//! boundary. The `MemorySector` start addresses below represent typical values;
//! the actual cal_start MUST be determined at runtime from either:
//! - SGBM header parsing of the stock firmware backup
//! - DID 0x2501 query (readMemorySegmentationTable)
//! - ROM version lookup table
//!
//! See `docs/ECU_MEMORY_MAPS.md` for full research and cross-validation.
//!
//! # ECU Types
//!
//! | ECU Type | Engine(s) | Protocol | Processor | Notes |
//! |----------|-----------|----------|-----------|-------|
//! | MSD80 | N54 | KWP2000 | TriCore TC1796 | KWP stack not implemented yet |
//! | MSD81 | N54 | KWP2000 | TriCore TC1796 | KWP stack not implemented yet |
//! | MEVD17.2 | N55, S55 | UDS | TriCore TC1797 | UDS supported; also covers old S63 as MEVD17.2.8 |
//! | MG1 | B58, B48 | UDS | MPC5777M or AURIX TC298 (varies) | Sub-variants: MG1CS003, MG1CS024, MG1CS201 |
//! | MD1 | S58 | UDS | AURIX TC298 (probable) | UDS supported; bench unlock typically required |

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
    /// UDS protocol, CRC security. Unlock requirement varies by production
    /// date / firmware version:
    /// - **Pre-03/2019**: no unlock needed (bootloader doesn't enforce RSA)
    /// - **03/2019–06/2020**: OBD unlock (RSA present, bypassable)
    /// - **Post-06/2020**: full bench unlock (HSM-protected)
    ///
    /// See [`crate::unlock::Mg1UnlockTier`] for details.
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
            // S63 maps to MG1 for newer F90 M5 / G-series.
            // Old S63 (F10 M5, F12/F13 M6) uses MEVD17.2.8 — the caller
            // must use EcuSubVariant::from_firmware() for correct detection.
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

    /// Whether this ECU type *might* require a bench unlock (**conservative**).
    ///
    /// Returns `true` for all MG1 and MD1 ECUs. However, early-production
    /// MG1CS003 ECUs (pre-03/2019 firmware) don't actually need any unlock.
    ///
    /// For precise results, use [`crate::unlock::unlock_requirement_for_firmware`]
    /// with the ECU sub-variant and software version / production date.
    pub fn requires_bench_unlock(&self) -> bool {
        matches!(self, Self::Mg1 | Self::Md1)
    }

    /// Whether this ECU supports NRV2B compressed data transfers.
    ///
    /// MG1 and MD1 ECUs accept NRV2B-compressed data in TransferData (0x36),
    /// reducing OBD transfer time. MSD80/81 and MEVD17.2 use uncompressed
    /// transfers.
    pub fn supports_compressed_transfer(&self) -> bool {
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

/// ECU hardware sub-variant, determined from SGBM firmware headers.
///
/// Different sub-variants of the same ECU type may use different processors
/// with different flash architectures. The sub-variant determines the actual
/// memory layout and is critical for safe flash operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EcuSubVariant {
    /// Bosch MG1CS003 — NXP MPC5777M.
    /// Used by B58 Gen1 (340i, 440i, 240i, M140i, etc.).
    Mg1cs003,
    /// Bosch MG1CS024 — Infineon AURIX TC298.
    /// Used by B58 Gen2, S58 (M3/M4 G8x).
    Mg1cs024,
    /// Bosch MG1CS201 — Infineon AURIX TC298.
    /// Used by S63 (new F90 M5), B48 Gen2.
    Mg1cs201,
    /// Bosch MEVD17.2 — Infineon TriCore TC1797.
    /// Used by N55, S55, N13 (F-series).
    Mevd172,
    /// Bosch MEVD17.2.8 — Infineon TriCore TC1797.
    /// Sub-variant of MEVD17.2 used by old S63 (F10 M5, F12/F13 M6).
    Mevd1728,
    /// Siemens MSD80 — Infineon TriCore TC1796.
    /// Used by N54 (E-series, early production).
    Msd80,
    /// Siemens MSD81 — Infineon TriCore TC1796.
    /// Used by N54 (E-series, later production).
    Msd81,
    /// Bosch MD1CP002 — Infineon AURIX TC298.
    /// Used by S58 (G80 M3, G82 M4).
    Md1,
}

impl EcuSubVariant {
    /// The parent ECU type for this sub-variant.
    pub fn ecu_type(&self) -> EcuType {
        match self {
            Self::Mg1cs003 | Self::Mg1cs024 | Self::Mg1cs201 => EcuType::Mg1,
            Self::Mevd172 | Self::Mevd1728 => EcuType::Mevd172,
            Self::Msd80 => EcuType::Msd80,
            Self::Msd81 => EcuType::Msd81,
            Self::Md1 => EcuType::Md1,
        }
    }

    /// Processor family for this sub-variant.
    pub fn processor(&self) -> &'static str {
        match self {
            Self::Mg1cs003 => "NXP MPC5777M",
            Self::Mg1cs024 | Self::Mg1cs201 | Self::Md1 => "Infineon AURIX TC298",
            Self::Mevd172 | Self::Mevd1728 => "Infineon TriCore TC1797",
            Self::Msd80 | Self::Msd81 => "Infineon TriCore TC1796",
        }
    }

    /// Try to detect ECU sub-variant from a firmware binary using SGBM headers.
    ///
    /// Returns `None` if no recognized header is found.
    pub fn from_firmware(firmware: &[u8]) -> Option<Self> {
        let id = crate::sgbm::detect_ecu_subvariant(firmware)?;
        Self::from_sgbm_id(&id)
    }

    /// Map an SGBM ID string to a sub-variant enum value.
    pub fn from_sgbm_id(id: &str) -> Option<Self> {
        match id {
            "MG1CS003" => Some(Self::Mg1cs003),
            "MG1CS024" => Some(Self::Mg1cs024),
            "MG1CS201" => Some(Self::Mg1cs201),
            s if s.starts_with("MEVD17.2.8") => Some(Self::Mevd1728),
            s if s.starts_with("MEVD17.2") => Some(Self::Mevd172),
            "MSD80" => Some(Self::Msd80),
            "MSD81" => Some(Self::Msd81),
            "MD1CP002" | "MD1" => Some(Self::Md1),
            _ => None,
        }
    }

    /// Whether this sub-variant uses big-endian checksum layout.
    ///
    /// MPC5777M (PowerPC) is big-endian; all TriCore variants are little-endian.
    /// This determines Bosch10 checksum byte order during calibration patching.
    pub fn is_big_endian(&self) -> bool {
        matches!(self, Self::Mg1cs003)
    }

    /// Memory map for this specific sub-variant.
    ///
    /// More precise than `EcuType::memory_map()` which uses a default
    /// for the entire ECU family. Prefer this when the sub-variant is known.
    pub fn memory_map(&self) -> EcuMemoryMap {
        match self {
            Self::Mg1cs003 => MG1CS003_MPC5777M_MEMORY_MAP,
            Self::Mg1cs024 => MG1CS024_MEMORY_MAP,
            Self::Mg1cs201 => MG1_MEMORY_MAP, // same flash extent as CS003
            Self::Mevd172 | Self::Mevd1728 => MEVD172_MEMORY_MAP,
            Self::Msd80 => MSD80_MEMORY_MAP,
            Self::Msd81 => MSD81_MEMORY_MAP,
            Self::Md1 => MD1_MEMORY_MAP,
        }
    }
}

impl std::fmt::Display for EcuSubVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Mg1cs003 => write!(f, "MG1CS003"),
            Self::Mg1cs024 => write!(f, "MG1CS024"),
            Self::Mg1cs201 => write!(f, "MG1CS201"),
            Self::Mevd172 => write!(f, "MEVD17.2"),
            Self::Mevd1728 => write!(f, "MEVD17.2.8"),
            Self::Msd80 => write!(f, "MSD80"),
            Self::Msd81 => write!(f, "MSD81"),
            Self::Md1 => write!(f, "MD1CP002"),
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
    /// Flash offset for this sector (relative to `flash_start`, NOT a UDS address).
    ///
    /// To get the UDS address for `RequestDownload (0x34)` / `RequestUpload (0x35)`,
    /// add [`PFLASH_BASE`]: `uds_address = PFLASH_BASE + start`.
    ///
    /// This is a linear flash offset matching the firmware binary file layout,
    /// NOT a physical processor address or a UDS logical address.
    pub start: u32,
    /// Size of the sector in bytes.
    pub size: u32,
    /// Whether this sector is protected (read-only under normal conditions).
    ///
    /// Protected sectors include the bootloader and program code. The
    /// calibration sector is typically writable after security access.
    pub protected: bool,
}

impl MemorySector {
    /// Compute the UDS address for this sector.
    ///
    /// UDS `RequestDownload` and `RequestUpload` expect addresses in the
    /// `0x80xxxxxx` range (TriCore PFlash cached mirror). This adds
    /// [`PFLASH_BASE`] to the flash offset.
    ///
    /// # Precondition
    ///
    /// `self.start` must be less than `u32::MAX - PFLASH_BASE` (i.e. the
    /// sector start must fit within the PFlash address space). All known
    /// ECU memory maps satisfy this. Uses `wrapping_add` to make overflow
    /// behaviour explicit rather than panicking.
    pub const fn uds_address(&self) -> u32 {
        PFLASH_BASE.wrapping_add(self.start)
    }

    /// Checked variant of [`uds_address`](Self::uds_address).
    ///
    /// Returns `None` if `PFLASH_BASE + self.start` would overflow `u32`.
    pub fn checked_uds_address(&self) -> Option<u32> {
        PFLASH_BASE.checked_add(self.start)
    }
}

/// ECU flash memory layout and communication parameters.
///
/// Verified via cross-validation of MHD v5.18.0 (207 ROMs), BM3 v3.1.1, and
/// MG Flasher v478 (11 stock bootloader binaries). See `docs/ECU_MEMORY_MAPS.md`.
///
/// The "Bootloader" sector represents the entire **protected region** (bootloader
/// binary + program code) up to `cal_start`. The actual bootloader executable is
/// smaller (e.g. 229,088 bytes for MG1/MD1 — see
/// [`apex_flash::bootloader::MG1_BOOTLOADER_BINARY_SIZE`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EcuMemoryMap {
    /// UDS logical start address of the ECU's flash region.
    pub flash_start: u32,
    /// Total size of the flash region in bytes.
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
    /// Returns `None` if no sector named "Calibration" is found.
    pub fn calibration_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| s.name == "Calibration")
    }

    /// Get the bootloader sector.
    pub fn bootloader_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| s.name == "Bootloader")
    }

    /// Get the program sector.
    pub fn program_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| s.name == "Program")
    }

    /// Create a runtime-adjusted memory map with the actual `cal_start` offset.
    ///
    /// The static memory maps use *typical* cal_start values, but the real
    /// cal_start varies per ROM software version. This method creates an
    /// `OwnedEcuMemoryMap` with the calibration sector adjusted to start at
    /// `cal_start_offset` and extend to `flash_end` (= `flash_start + flash_size`).
    ///
    /// `cal_start_offset` is a flash offset (NOT a PFlash address). If you have
    /// a PFlash address like `0x80200000`, subtract [`PFLASH_BASE`] first.
    pub fn with_cal_start(&self, cal_start_offset: u32) -> Option<OwnedEcuMemoryMap> {
        let flash_end = self.flash_start.checked_add(self.flash_size)?;

        if cal_start_offset >= flash_end {
            return None;
        }

        let cal_size = flash_end.saturating_sub(cal_start_offset);
        let cal_end = cal_start_offset.checked_add(cal_size)?;

        for sector in self.sectors.iter() {
            if sector.name == "Calibration" {
                continue;
            }
            let sector_end = match sector.start.checked_add(sector.size) {
                Some(end) => end,
                None => return None, // overflow = invalid sector, reject
            };
            // Reject if cal_start falls inside this sector
            if cal_start_offset >= sector.start && cal_start_offset < sector_end {
                return None;
            }
            // Reject if this sector falls inside the new calibration region
            if sector.start >= cal_start_offset && sector.start < cal_end {
                return None;
            }
        }

        let mut sectors: Vec<MemorySector> = self
            .sectors
            .iter()
            .filter(|s| s.name != "Calibration")
            .copied()
            .collect();

        sectors.push(MemorySector {
            name: "Calibration",
            start: cal_start_offset,
            size: cal_size,
            protected: false,
        });

        Some(OwnedEcuMemoryMap {
            flash_start: self.flash_start,
            flash_size: self.flash_size,
            block_size: self.block_size,
            transfer_size: self.transfer_size,
            erase_required: self.erase_required,
            sectors,
        })
    }
}

/// Owned variant of [`EcuMemoryMap`] with heap-allocated sectors.
///
/// Created by [`EcuMemoryMap::with_cal_start`] for runtime-adjusted memory
/// maps. Provides the same accessor API as `EcuMemoryMap`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedEcuMemoryMap {
    pub flash_start: u32,
    pub flash_size: u32,
    pub block_size: u32,
    pub transfer_size: u32,
    pub erase_required: bool,
    pub sectors: Vec<MemorySector>,
}

impl OwnedEcuMemoryMap {
    pub fn calibration_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| s.name == "Calibration")
    }

    pub fn bootloader_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| s.name == "Bootloader")
    }

    pub fn program_sector(&self) -> Option<&MemorySector> {
        self.sectors.iter().find(|s| s.name == "Program")
    }
}

// ---------------------------------------------------------------------------
// PFlash Base Address
// ---------------------------------------------------------------------------

/// TriCore PFlash cached mirror base address.
///
/// All TriCore-based BMW ECUs (MSD80/81, MEVD17.2, MG1/MD1) use this as the
/// base for UDS `RequestDownload` addresses. Confirmed by cross-referencing
/// MHD Flasher (5.18.0) and Bootmod3 (3.1.1) address tables.
///
/// The full UDS memory address = `PFLASH_BASE + flash_offset`.
pub const PFLASH_BASE: u32 = 0x8000_0000;

// ---------------------------------------------------------------------------
// Flash Extents per ECU Type (from MHD v5.18.0, 207 ROM definitions)
//
// These are the total extent of the bootloader-managed linear address space
// (internal PFlash + external QSPI flash). Cross-validated with bootmod3.
// ---------------------------------------------------------------------------

/// Total flash extent for MSD80/MSD81 (N54, TC1796).
/// MHD table: 13 ROMs, flash_end = 0x810000, cal_start range 0x080000–0x220000.
pub const MSD80_FLASH_EXTENT: u32 = 0x81_0000;

/// Total flash extent for MEVD17.2 (N55, TC1797).
/// MHD table: 8 ROMs, flash_end = 0xC40000, cal_start range 0x090000–0x9C0000.
pub const MEVD172_FLASH_EXTENT: u32 = 0xC4_0000;

/// Total flash extent for MG1CS003 (B58/B48 Gen1, MPC5777M or TC298).
/// MHD table: 30 ROMs, flash_end = 0x910000, cal_start range 0x130000–0xA40000.
pub const MG1_FLASH_EXTENT: u32 = 0x91_0000;

/// Total flash extent for MG1CS024 (B58 Gen2, TC298).
/// MHD table: 4 ROMs, flash_end = 0x1C40000, cal_start range 0x0A0000–0x0E0000.
pub const MG1CS024_FLASH_EXTENT: u32 = 0x1C4_0000;

/// Total flash extent for MD1 / S58 (TC298, latest generation).
/// MHD table: 13 ROMs (latest variant), flash_end = 0x1E60000.
pub const MD1_FLASH_EXTENT: u32 = 0x1E6_0000;

// ---------------------------------------------------------------------------
// ECU Memory Maps
//
// Sector addresses below are offsets from PFLASH_BASE (0x80000000).
// The calibration sector start/size are TYPICAL values — actual cal_start
// varies per ROM version and must be determined at runtime.
//
// Sources: MHD v5.18.0 (primary), BM3 v3.1.1 (cross-validation),
//          RFTX (legacy, partially incorrect).
// ---------------------------------------------------------------------------

/// MSD80 (N54) memory sectors.
///
/// Processor: Infineon TriCore TC1796.
/// Total flash: 8.06 MB (internal PFlash + external NOR).
/// MHD cal_start for typical ROMs: 0x080000 (512 KB into flash).
/// UDS address = PFLASH_BASE + offset.
const MSD80_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x00_0000,
        size: 0x8_0000, // 512 KB (protected region before cal_start)
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x08_0000,
        size: 0x79_0000, // variable; this is max (flash_end - typical cal_start)
        protected: false,
    },
];

/// MSD80 memory map.
///
/// **Cal_start varies per ROM.** The sector definition uses the typical
/// MHD value of 0x080000. For a specific ROM, determine the actual
/// cal_start from SGBM headers or ROM version lookup.
pub const MSD80_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x00_0000,
    flash_size: MSD80_FLASH_EXTENT,
    block_size: 0x4000,    // 16 KB (TriCore PFlash sector size)
    transfer_size: 0x200,  // 512 bytes
    erase_required: true,
    sectors: MSD80_SECTORS,
};

/// MSD81 (N54 late) — same flash architecture as MSD80.
pub const MSD81_MEMORY_MAP: EcuMemoryMap = MSD80_MEMORY_MAP;

/// MEVD17.2 (N55, S55, old S63) memory sectors.
///
/// Processor: Infineon TriCore TC1797.
/// Total flash: 12.25 MB (0xC40000).
/// MHD cal_start range: 0x090000–0x9C0000 depending on SW version.
const MEVD172_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x00_0000,
        size: 0x9_0000, // protected region up to typical cal_start
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x09_0000,
        size: 0xBB_0000, // variable; flash_end(0xC40000) - typical cal_start(0x090000)
        protected: false,
    },
];

/// MEVD17.2 memory map.
pub const MEVD172_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x00_0000,
    flash_size: MEVD172_FLASH_EXTENT,
    block_size: 0x4000,    // 16 KB
    transfer_size: 0x800,  // 2 KB
    erase_required: true,
    sectors: MEVD172_SECTORS,
};

/// MG1 (B58, B48 Gen1) memory sectors.
///
/// Sub-variants: MG1CS003 (MPC5777M), MG1CS024 (TC298), MG1CS201 (TC298).
/// Total flash for CS003: 9.06 MB (0x910000).
/// MHD cal_start range: 0x130000–0xA40000 (30 different ROM versions).
///
/// The calibration size varies MASSIVELY per ROM: from 192 KB (oldest ROMs
/// with cal_start near 0x8E0000) to 7.8 MB (newest ROMs with cal_start
/// near 0x130000). MHD always flashes from cal_start to flash_end.
///
/// # MPC5777M vs TC298 note
///
/// MG1CS003 can use either NXP MPC5777M (PowerPC, big-endian) or Infineon
/// AURIX TC298 (TriCore, little-endian). BM3 has separate flash modules
/// (`fl5777` vs `fl298`) and checksum modules (`ck5777` vs `ck298`) for each.
///
/// The MPC5777M physical code flash is at 0x00800000, but the bootloader
/// virtualizes it: both variants use the same UDS address model with base
/// 0x80000000. BM3's `fl5777.flConf` and `fl298.flConf` both default to
/// `TargetAddressOffset = 0`, confirming identical UDS addresses.
///
/// Key difference: MPC5777M PFlash is 7.5 MB (0x780000) vs TC298's 8 MB
/// (0x800000). Endianness affects checksum computation but not addressing.
///
/// The ECU sub-variant must be detected at runtime via SGBM header parsing.
const MG1_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x00_0000,
        size: 0x13_0000, // protected region up to earliest known cal_start
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x13_0000,
        size: 0x7E_0000, // flash_end(0x910000) - earliest cal_start(0x130000)
        protected: false,
    },
];

/// MG1 memory map (CS003 / Gen1).
pub const MG1_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x00_0000,
    flash_size: MG1_FLASH_EXTENT,
    block_size: 0x4000,    // 16 KB
    transfer_size: 0x400,  // 1 KB
    erase_required: true,
    sectors: MG1_SECTORS,
};

/// Total flash extent for MG1CS003 on NXP MPC5777M (B58 Gen1).
///
/// Verified from real full-flash dumps (MHD backup of a 2019 440i, ROM
/// `00003076501D02`) and every B58 Gen1 reference bin in `BMW-XDFs/B58gen1/`:
/// the image is exactly 7.5 MB and its last SGBM block (DST) ends here.
pub const MG1CS003_MPC5777M_FLASH_EXTENT: u32 = 0x78_0000;

/// Calibration (DST) start for MG1CS003 on MPC5777M.
///
/// SGBM layout seen in every verified dump: BTL `0x000000..0x040000`,
/// PST `0x040000..0x680000`, DST `0x680000..0x780000`.
pub const MG1CS003_MPC5777M_CAL_START: u32 = 0x68_0000;

/// MG1CS003 (MPC5777M) memory sectors.
///
/// As with the other maps, "Bootloader" is the whole protected region below
/// `cal_start` — here the SGBM BTL block plus the PST (program) block.
const MG1CS003_MPC5777M_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x00_0000,
        size: MG1CS003_MPC5777M_CAL_START, // BTL 0x000000..0x040000 + PST 0x040000..0x680000
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: MG1CS003_MPC5777M_CAL_START,
        size: MG1CS003_MPC5777M_FLASH_EXTENT - MG1CS003_MPC5777M_CAL_START, // DST, 1 MB
        protected: false,
    },
];

/// MG1CS003 memory map for the NXP MPC5777M (big-endian) hardware.
///
/// Unlike [`MG1_MEMORY_MAP`] (the MHD-table extent across all CS003 ROMs),
/// this matches the actual flash image: 7.5 MB with a fixed 1 MB DST block.
/// Each SGBM block carries a CRC-32 trailer — see
/// [`crate::checksum::verify_sgbm_block_crcs`].
pub const MG1CS003_MPC5777M_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x00_0000,
    flash_size: MG1CS003_MPC5777M_FLASH_EXTENT,
    block_size: 0x4000,    // 16 KB
    transfer_size: 0x400,  // 1 KB
    erase_required: true,
    sectors: MG1CS003_MPC5777M_SECTORS,
};

/// MG1CS024 (B58 Gen2, TC298) memory sectors.
///
/// Processor: Infineon AURIX TC298.
/// Total flash: 28.25 MB (0x1C40000).
/// MHD cal_start range: 0x0A0000–0x0E0000 across 4 ROM versions.
const MG1CS024_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x00_0000,
        size: 0x0A_0000, // protected region up to earliest known cal_start
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x0A_0000,
        size: 0x1BA_0000, // flash_end(0x1C40000) - earliest cal_start(0x0A0000)
        protected: false,
    },
];

/// MG1CS024 memory map (B58 Gen2, TC298 — 28.25 MB flash).
pub const MG1CS024_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x00_0000,
    flash_size: MG1CS024_FLASH_EXTENT,
    block_size: 0x4000,    // 16 KB
    transfer_size: 0x400,  // 1 KB
    erase_required: true,
    sectors: MG1CS024_SECTORS,
};

/// MD1 (S58) memory sectors.
///
/// Processor: Infineon AURIX TC298.
/// Total flash: 30.38 MB (0x1E60000) for latest variant.
/// MHD cal_start range: 0x160000–0x980000 across variants.
const MD1_SECTORS: &[MemorySector] = &[
    MemorySector {
        name: "Bootloader",
        start: 0x00_0000,
        size: 0x16_0000, // protected region up to earliest known cal_start
        protected: true,
    },
    MemorySector {
        name: "Calibration",
        start: 0x16_0000,
        size: 0x1D0_0000, // flash_end(0x1E60000) - earliest cal_start(0x160000)
        protected: false,
    },
];

/// MD1 memory map (S58).
pub const MD1_MEMORY_MAP: EcuMemoryMap = EcuMemoryMap {
    flash_start: 0x00_0000,
    flash_size: MD1_FLASH_EXTENT,
    block_size: 0x4000,    // 16 KB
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

// ---------------------------------------------------------------------------
// Runtime cal_start determination
// ---------------------------------------------------------------------------

/// How the calibration start address was determined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalStartSource {
    /// Extracted from the ERCOSEK DEADBEEF header in the firmware binary.
    Ercosek,
    /// Matched against the ROM database by ECU ID.
    RomDatabase,
    /// Fell back to the static memory map default for the ECU type.
    MemoryMapDefault,
}

impl std::fmt::Display for CalStartSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ercosek => write!(f, "ERCOSEK DEADBEEF header"),
            Self::RomDatabase => write!(f, "ROM database lookup"),
            Self::MemoryMapDefault => write!(f, "memory map default"),
        }
    }
}

/// Result of runtime calibration start address determination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalStartInfo {
    /// Flash offset of the calibration start (NOT a PFlash address).
    pub cal_start_offset: u32,
    /// How this value was determined.
    pub source: CalStartSource,
    /// PFlash address (= `PFLASH_BASE + cal_start_offset`), for UDS calls.
    pub pflash_address: u32,
}

/// Determine the calibration start address from a firmware binary.
///
/// Priority cascade:
/// 1. **ERCOSEK DEADBEEF header** -- scans the firmware for the self-describing
///    checksum table header, which contains the cal_start as a PFlash address.
///    This is the most authoritative source because it comes directly from the
///    firmware itself.
/// 2. **Memory map default** -- falls back to the static `EcuMemoryMap`
///    calibration sector start for this ECU type.
///
/// The ROM database lookup (priority 2 in the full cascade) is handled
/// separately via [`crate::rom_db::lookup`] since it requires `EcuId`,
/// not just firmware bytes.
pub fn determine_cal_start(
    firmware: &[u8],
    ecu_type: EcuType,
) -> Result<CalStartInfo, crate::CanaryError> {
    if let (Some(pflash_addr), _) = crate::checksum::extract_cal_start_from_deadbeef(firmware) {
        if let Some(offset) = crate::checksum::pflash_to_offset(pflash_addr) {
            return Ok(CalStartInfo {
                cal_start_offset: offset as u32,
                source: CalStartSource::Ercosek,
                pflash_address: pflash_addr,
            });
        }
    }

    let map = ecu_type.memory_map();
    let default_offset = map
        .calibration_sector()
        .map(|s| s.start)
        .ok_or_else(|| {
            crate::CanaryError::Internal("ECU memory map has no Calibration sector".into())
        })?;

    Ok(CalStartInfo {
        cal_start_offset: default_offset,
        source: CalStartSource::MemoryMapDefault,
        pflash_address: PFLASH_BASE.wrapping_add(default_offset),
    })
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

    /// Read Memory Segmentation Table.
    ///
    /// Returns the ECU's memory block layout (start addresses, sizes,
    /// erase/program granularity). Used for runtime verification of
    /// hardcoded memory maps before flash operations.
    pub const MEMORY_SEGMENTATION_TABLE: u16 = 0x2501;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mg1_memory_map_is_consistent() {
        let map = MG1_MEMORY_MAP;
        assert_eq!(map.flash_start, 0x00_0000);
        assert_eq!(map.flash_size, MG1_FLASH_EXTENT);

        let cal = map.calibration_sector().unwrap();
        assert_eq!(cal.start, 0x13_0000);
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
            assert!(map.flash_size > 0, "{ecu_type} flash_size is 0");
            assert!(map.block_size > 0, "{ecu_type} block_size is 0");
            assert!(map.transfer_size > 0, "{ecu_type} transfer_size is 0");
            assert!(
                map.calibration_sector().is_some(),
                "{ecu_type} has no calibration sector"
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
    fn flash_extents_match_mhd_values() {
        // Flash extent values from MHD v5.18.0 (207 ROM definitions).
        // Cross-validated with bootmod3 v3.1.1.
        assert_eq!(MSD80_MEMORY_MAP.flash_size, 0x81_0000);
        assert_eq!(MSD81_MEMORY_MAP.flash_size, 0x81_0000);
        assert_eq!(MEVD172_MEMORY_MAP.flash_size, 0xC4_0000);
        assert_eq!(MG1_MEMORY_MAP.flash_size, 0x91_0000);
        assert_eq!(MG1CS024_MEMORY_MAP.flash_size, 0x1C4_0000);
        assert_eq!(MD1_MEMORY_MAP.flash_size, 0x1E6_0000);
    }

    #[test]
    fn sectors_dont_overlap() {
        let maps = [
            ("MSD80", MSD80_MEMORY_MAP),
            ("MSD81", MSD81_MEMORY_MAP),
            ("MEVD172", MEVD172_MEMORY_MAP),
            ("MG1", MG1_MEMORY_MAP),
            ("MG1CS024", MG1CS024_MEMORY_MAP),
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
            MG1CS024_MEMORY_MAP,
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

    #[test]
    fn with_cal_start_adjusts_calibration_sector() {
        let map = MG1_MEMORY_MAP;
        let adjusted = map.with_cal_start(0x20_0000).unwrap();
        let cal = adjusted.calibration_sector().unwrap();
        assert_eq!(cal.start, 0x20_0000);
        assert_eq!(cal.size, MG1_FLASH_EXTENT - 0x20_0000);
        assert!(!cal.protected);
        assert!(adjusted.bootloader_sector().is_some());
    }

    #[test]
    fn with_cal_start_rejects_out_of_range() {
        let map = MG1_MEMORY_MAP;
        assert!(map.with_cal_start(MG1_FLASH_EXTENT).is_none());
        assert!(map.with_cal_start(u32::MAX).is_none());
    }

    #[test]
    fn with_cal_start_rejects_bootloader_overlap() {
        let map = MG1_MEMORY_MAP;
        assert!(map.with_cal_start(0x00_0001).is_none());
    }

    #[test]
    fn with_cal_start_preserves_non_calibration_sectors() {
        static SECTORS: [MemorySector; 3] = [
            MemorySector { name: "Bootloader", start: 0, size: 0x10000, protected: true },
            MemorySector { name: "Program", start: 0x10000, size: 0x20000, protected: true },
            MemorySector { name: "Calibration", start: 0x30000, size: 0x50000, protected: false },
        ];
        let map = EcuMemoryMap {
            flash_start: 0,
            flash_size: 0x80000,
            block_size: 0x4000,
            transfer_size: 0x400,
            erase_required: true,
            sectors: &SECTORS,
        };

        let adjusted = map.with_cal_start(0x40000).unwrap();
        assert!(adjusted.bootloader_sector().is_some());
        assert!(adjusted.program_sector().is_some(), "Program sector should be preserved");
        let cal = adjusted.calibration_sector().unwrap();
        assert_eq!(cal.start, 0x40000);
        assert_eq!(cal.size, 0x80000 - 0x40000);
    }

    #[test]
    fn determine_cal_start_from_deadbeef() {
        let mut firmware = vec![0u8; 64];
        firmware[0..4].copy_from_slice(&crate::checksum::ERCOSEK_SENTINEL.to_le_bytes());
        firmware[32..36].copy_from_slice(&0x0015_FC04u32.to_le_bytes());
        firmware[36..40].copy_from_slice(&0x8020_0000u32.to_le_bytes());

        let info = determine_cal_start(&firmware, EcuType::Mg1).unwrap();
        assert_eq!(info.cal_start_offset, 0x20_0000);
        assert_eq!(info.source, CalStartSource::Ercosek);
        assert_eq!(info.pflash_address, 0x8020_0000);
    }

    #[test]
    fn determine_cal_start_fallback_to_default() {
        let firmware = vec![0u8; 64];
        let info = determine_cal_start(&firmware, EcuType::Mg1).unwrap();
        assert_eq!(info.cal_start_offset, 0x13_0000);
        assert_eq!(info.source, CalStartSource::MemoryMapDefault);
    }

    #[test]
    fn subvariant_endianness() {
        assert!(EcuSubVariant::Mg1cs003.is_big_endian());
        assert!(!EcuSubVariant::Mg1cs024.is_big_endian());
        assert!(!EcuSubVariant::Mg1cs201.is_big_endian());
        assert!(!EcuSubVariant::Md1.is_big_endian());
        assert!(!EcuSubVariant::Mevd172.is_big_endian());
        assert!(!EcuSubVariant::Msd80.is_big_endian());
    }
}
