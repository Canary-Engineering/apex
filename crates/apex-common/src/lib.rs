//! # apex-common
//!
//! Shared types, error enums, and domain models for Canary Apex.
//!
//! This crate provides the foundational types used across all Canary Apex crates:
//!
//! - [`EngineFamily`] and [`EcuId`] for identifying vehicles and ECUs
//! - [`EcuType`] and [`EcuMemoryMap`] for ECU hardware definitions
//! - [`RomInfo`] for ROM metadata
//! - [`ProgressEvent`] for reporting long-operation progress to callers
//! - Common error types shared across the workspace
//!
//! # Disclaimer
//!
//! This software is provided for educational and research purposes. Modifying
//! vehicle ECU software carries inherent risk. The authors are not liable for
//! any damage to vehicles, ECUs, or other property. Use at your own risk.

pub mod ecu;
pub mod ecu_type;
pub mod error;
pub mod multimap;
pub mod progress;

pub use ecu::{EcuId, EngineFamily, Platform, RomInfo};
pub use ecu_type::{DiagProtocol, EcuMemoryMap, EcuType, MemorySector};
pub use error::CanaryError;
pub use multimap::{
    multimap_capability, MapSlot, MapSwitchMethod, MapSwitchRequest, MultiMapCapability,
    MAX_MAP_SLOTS,
};
pub use progress::{ProgressCallback, ProgressEvent, ProgressPhase};
