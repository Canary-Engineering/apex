//! ENET (Ethernet-to-OBD) transport implementation.
//!
//! Many BMW F/G-series vehicles expose diagnostics over Ethernet using a TCP
//! socket (commonly port 6801). The on-wire framing used by BMW tooling and
//! community stacks is often referred to as **HSFZ** (High Speed Fahrzeug Zugang).
//!
//! This adapter implements the [`apex_transport::Transport`] trait by wrapping
//! raw UDS PDUs in a minimal HSFZ header:
//!
//! ```text
//! | LENGTH (u32 BE) | TYPE (u16 BE) | SRC (u8) | DST (u8) | PAYLOAD... |
//! ```
//!
//! Where:
//! - `LENGTH = payload_len + 2` (accounts for SRC + DST bytes)
//! - `TYPE = 0x0001` is a diagnostic message
//! - `TYPE = 0x0002` is an echo/ack (ignored)
//! - `TYPE = 0x0040` is an error
//!
//! Note: ECU logical addresses (SRC/DST) are vehicle-specific. This adapter
//! defaults to a common tester address (`0xF4`) and a placeholder target
//! address (`0x10`), but callers should set the correct destination via
//! [`EnetAdapter::with_logical_addrs`].

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use apex_common::CanaryError;
use apex_transport::{AdapterInfo, ConnectionType, Transport};
use bytes::Bytes;

use crate::hsfz;

/// Default ENET port used by many BMW diagnostic stacks.
pub const ENET_DEFAULT_PORT: u16 = 6801;

/// Default logical address used by many tester implementations (community convention).
pub const DEFAULT_TESTER_ADDR: u8 = 0xF4;

/// Default target logical address. This is a placeholder; set explicitly per vehicle.
pub const DEFAULT_TARGET_ADDR: u8 = 0x10;

pub struct EnetAdapter {
    connected: AtomicBool,
    info: AdapterInfo,
    address: IpAddr,
    port: u16,
    src_addr: u8,
    dst_addr: u8,
    stream: Option<tokio::sync::Mutex<tokio::net::TcpStream>>,
}

impl EnetAdapter {
    /// Create a new ENET adapter for the given ECU/gateway IP address.
    ///
    /// Defaults:
    /// - port: [`ENET_DEFAULT_PORT`]
    /// - logical addrs: tester=`0xF4`, target=`0x10` (override this!)
    pub fn new(address: IpAddr) -> Self {
        Self {
            connected: AtomicBool::new(false),
            info: AdapterInfo {
                name: "ENET / HSFZ".into(),
                connection_type: ConnectionType::Enet {
                    address,
                    port: ENET_DEFAULT_PORT,
                },
                firmware_version: None,
                identifier: None,
            },
            address,
            port: ENET_DEFAULT_PORT,
            src_addr: DEFAULT_TESTER_ADDR,
            dst_addr: DEFAULT_TARGET_ADDR,
            stream: None,
        }
    }

    /// Override the TCP port (default: 6801).
    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self.info.connection_type = ConnectionType::Enet {
            address: self.address,
            port,
        };
        self
    }

    /// Set HSFZ logical addresses (SRC = tester, DST = target ECU).
    pub fn with_logical_addrs(mut self, tester_src: u8, ecu_dst: u8) -> Self {
        self.src_addr = tester_src;
        self.dst_addr = ecu_dst;
        self
    }

    /// Update the destination ECU logical address (DST).
    ///
    /// Useful for app-side probing/scanning without reconnecting.
    pub fn set_target_addr(&mut self, ecu_dst: u8) {
        self.dst_addr = ecu_dst;
    }

    /// Get the current destination ECU logical address (DST).
    pub fn target_addr(&self) -> u8 {
        self.dst_addr
    }
}

impl Transport for EnetAdapter {
    async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError> {
        Ok(vec![self.info.clone()])
    }

    async fn connect(&mut self) -> Result<(), CanaryError> {
        let stream = hsfz::hsfz_connect(self.address, self.port).await?;
        self.stream = Some(tokio::sync::Mutex::new(stream));
        self.connected.store(true, Ordering::Release);
        Ok(())
    }

    async fn disconnect(&mut self) -> Result<(), CanaryError> {
        self.stream = None;
        self.connected.store(false, Ordering::Release);
        Ok(())
    }

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    async fn send_receive(&self, request: &Bytes, timeout: Duration) -> Result<Bytes, CanaryError> {
        if !self.is_connected() {
            return Err(CanaryError::ConnectionLost {
                reason: "adapter not connected".into(),
            });
        }
        let stream_mutex = self
            .stream
            .as_ref()
            .ok_or_else(|| CanaryError::Internal("not connected".into()))?;
        hsfz::hsfz_send_receive(
            stream_mutex,
            &self.connected,
            self.src_addr,
            self.dst_addr,
            request,
            timeout,
        )
        .await
    }

    async fn send(&self, request: &Bytes) -> Result<(), CanaryError> {
        if !self.is_connected() {
            return Err(CanaryError::ConnectionLost {
                reason: "adapter not connected".into(),
            });
        }
        let stream_mutex = self
            .stream
            .as_ref()
            .ok_or_else(|| CanaryError::Internal("not connected".into()))?;
        hsfz::hsfz_send(
            stream_mutex,
            &self.connected,
            self.src_addr,
            self.dst_addr,
            request,
        )
        .await
    }

    fn adapter_info(&self) -> Option<&AdapterInfo> {
        if self.connected.load(Ordering::Acquire) {
            Some(&self.info)
        } else {
            None
        }
    }
}
