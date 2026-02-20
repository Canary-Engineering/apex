//! # apex-adapter
//!
//! Concrete [`Transport`](apex_transport::Transport) implementations for
//! communicating with BMW ECUs through physical adapters.
//!
//! ## Supported adapters
//!
//! | Adapter | Module | Connection |
//! |---------|--------|------------|
//! | Wireless adapter | [`wifi`] | WiFi (192.168.4.1) |
//! | KDCAN / FTDI cable | [`ftdi`] | USB (vendor 0x0403) |
//! | ENET cable | [`enet`] | TCP (typically port 6801) |
//!
//! ## Adding a new adapter
//!
//! 1. Create a new module in this crate.
//! 2. Implement [`apex_transport::Transport`] for your adapter type.
//! 3. That's it — all higher crates (UDS, flash, backup, metrics) work
//!    automatically through the trait.

pub mod enet;
pub mod ftdi;
mod hsfz;
mod isotp;
pub mod wifi;
