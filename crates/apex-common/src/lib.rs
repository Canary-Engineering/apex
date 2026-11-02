//! # apex-common
//!
//! Shared types, error enums, and domain models for Canary Apex.
//!
//! This crate provides the foundational types used across all Canary Apex crates:
//!
//! - [`EngineFamily`] and [`EcuId`] for identifying vehicles and ECUs
//! - [`EcuType`] and [`EcuMemoryMap`] for ECU hardware definitions
//! - [`EcuStatus`] for ECU operational state
//! - [`RomInfo`] for ROM metadata
//! - [`UnlockType`] and [`UnlockRequirement`] for ECU unlock state
//! - [`PreFlashCondition`] for pre-flash safety checks
//! - [`AdaptationType`] for ECU learned value categories
//! - [`ProgressEvent`] for reporting long-operation progress to callers
//! - Common error types shared across the workspace
//!
//! # Disclaimer
//!
//! This software is provided for educational and research purposes. Modifying
//! vehicle ECU software carries inherent risk. The authors are not liable for
//! any damage to vehicles, ECUs, or other property. Use at your own risk.

pub mod adaptation;
pub mod antilag;
pub mod btld;
pub mod checksum;
pub mod ecu;
pub mod ecu_status;
pub mod ecu_type;
pub mod error;
pub mod menu;
pub mod multimap;
pub mod preflash;
pub mod progress;
pub mod rom_db;
pub mod sgbm;
pub mod unlock;
pub mod vehicle_db;

pub use adaptation::{AdaptationResetConfig, AdaptationResetResult, AdaptationType};
pub use ecu::{EcuId, EngineFamily, Platform, RomInfo};
pub use ecu_status::EcuStatus;
pub use ecu_type::{
    CalStartInfo, CalStartSource, DiagProtocol, EcuMemoryMap, EcuSubVariant, EcuType,
    MG1CS003_MPC5777M_CAL_START, MG1CS003_MPC5777M_FLASH_EXTENT, MG1CS003_MPC5777M_MEMORY_MAP,
    MG1CS024_MEMORY_MAP, MemorySector, OwnedEcuMemoryMap, PFLASH_BASE, determine_cal_start,
};
pub use error::CanaryError;
pub use sgbm::{
    detect_ecu_subvariant, parse_sgbm_headers, FirmwareFormat, SgbmAnalysis, SgbmBlock,
    SgbmBlockType,
};
pub use menu::{
    cel_pattern_for_page, exhaust_flap_to_selection, menu_transition, rpm_for_selection,
    selection_to_exhaust_flap, CelBlinkPattern, ExhaustFlapMode, MenuEvent, MenuPage, MenuState,
};
pub use multimap::{
    multimap_capability, MapSlot, MapSwitchMethod, MapSwitchRequest, MultiMapCapability,
    MAX_MAP_SLOTS,
};
pub use preflash::{
    default_conditions, validate_preflash, PreFlashCheckResult, PreFlashCondition,
    PreFlashConditionId, PreFlashWarnings, MIN_BATTERY_VOLTAGE, RECOMMENDED_BATTERY_VOLTAGE,
};
pub use progress::{ProgressCallback, ProgressEvent, ProgressPhase};
pub use rom_db::{lookup as rom_lookup, RomDefinition, RomKey};
pub use btld::{
    generation_from_hw_id, identify_bootloader, parse_boot_ctrl_version, parse_btld_version,
    unlock_requirement_for_wave, BootloaderInfo, BootloaderVersion, BtldSecurityLevel,
    Mg1Generation, SecurityWave, KNOWN_GEN1_HW_IDS, KNOWN_GEN2_HW_IDS,
};
pub use unlock::{
    mg1_tier_from_istep, mg1_tier_from_production_date, unlock_requirement,
    unlock_requirement_for_firmware, Mg1UnlockTier, UnlockMethod, UnlockRequirement, UnlockType,
};
pub use antilag::{antilag_activation, AntilagActivation};
pub use vehicle_db::{
    is_chassis_supported, supported_vehicles, vehicles_for_engine, ChassisGeneration, VehicleEntry,
};
pub use checksum::{
    crc32_ieee, extract_cal_start_from_deadbeef, fix_bosch10_be, fix_bosch10_le,
    fix_offset_for_external_flash, parse_ercosek, parse_tc298_checksums, pflash_to_offset,
    fix_sgbm_block_crc, sgbm_block_crc, sum16_le, sum32_be, sum32_le, verify_bosch10_be,
    verify_bosch10_le, verify_sgbm_block_crcs, ChecksumAlgorithm, SgbmBlockCrc,
    ChecksumRecord, ChecksumResult, ErcosekAnalysis, FirmwareSegment, SegmentHeader,
    Tc298Analysis, Tc298ChecksumRecord, COMMON_CHECKSUM_MASK, ERCOSEK_SENTINEL, FLAGS_BOOTLOADER,
    FLAGS_CALIBRATION, FLAGS_PROGRAM, SEGMENT_DELIM_A, SEGMENT_DELIM_B,
    SENTINEL_FEEDAFFE, SENTINEL_TC298_MARKER, TC298_TYPE_BOSCH10, TC298_TYPE_CRC32,
};