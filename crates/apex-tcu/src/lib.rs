//! # apex-tcu
//!
//! BMW **transmission** (TCU) tuning — the EGS / VGS mechatronic module for ZF
//! 6HP/8HP, plus Aisin and BMW DKG. This is the apex equivalent of the xHP
//! Flashtool, built on apex's existing UDS client and FTDI transport.
//!
//! ## Status: skeleton
//!
//! This crate models the **complete xHP function set** ([`features::TcuFeature`])
//! and wires the flash flow on top of `apex-uds` + `apex-adapter` (both reusable
//! as-is for the EGS module). The **transmission-specific** pieces are gated
//! behind clear errors until they are reverse engineered from owned TCU dumps:
//!
//! - per-feature **map edits** ([`flash::apply_tune`]) — needs the ZF/Aisin TCU
//!   table addresses (no tool ships these; xHP sources them from its backend),
//! - the **TCU / coding checksums** ([`checksum`]) — needs a stock-vs-edited diff,
//! - EGS **security access** seed/key and download specifics — need hardware.
//!
//! Nothing here emits an ECU write: the gated functions return errors rather than
//! guessed values, because a wrong TCU checksum can brick the module.
//!
//! RE reference: `dev/xHP/XHP_FLASHTOOL_RE.md`.
//!
//! ## Shape
//!
//! 1. [`transmission::identify_vgs`] — read the module (`VgsgHwNumber`, etc.).
//! 2. Build a [`features::TcuTune`] from the desired functions.
//! 3. [`flash::flash_tcu`] — session → security access → apply → checksum →
//!    flash → adaptation reset (middle steps gated, see above).

pub mod checksum;
pub mod features;
pub mod flash;
pub mod transmission;

pub use checksum::ChecksumKind;
pub use features::{TcuFeature, TcuTune};
pub use flash::{flash_tcu, TcuFlashConfig};
pub use transmission::{identify_vgs, TransmissionFamily, VgsModuleInfo};
