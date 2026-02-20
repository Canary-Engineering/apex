//! Wireless OBD adapter transport implementation.
//!
//! For a common universal WiFi adapter class, the on-wire diagnostic protocol
//! matches ENET/HSFZ framing (UDS over TCP, typically port 6801) while the physical
//! link is WiFi.
//!
//! The host must be connected to the adapter's WiFi AP first; the adapter is typically
//! reachable at `192.168.4.1`.
//!
//! Notes:
//! - ECU logical destination address (`dst`) is vehicle-specific; set it explicitly.
//! - This transport ignores echo frames and unrelated module frames.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use apex_common::CanaryError;
use apex_transport::{AdapterInfo, ConnectionType, Transport};
use bytes::Bytes;

use crate::hsfz;

/// Default IP address for the wireless adapter AP.
pub const WIFI_ADAPTER_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 1);

/// Default TCP port used by many BMW diagnostic stacks (HSFZ over TCP).
pub const WIFI_DEFAULT_PORT: u16 = 6801;

/// Default logical address used by many tester implementations (community convention).
pub const DEFAULT_TESTER_ADDR: u8 = crate::enet::DEFAULT_TESTER_ADDR;

/// Default target logical address. This is a placeholder; set explicitly per vehicle.
pub const DEFAULT_TARGET_ADDR: u8 = crate::enet::DEFAULT_TARGET_ADDR;

/// Wireless OBD adapter transport (HSFZ over TCP).
pub struct WifiAdapter {
    connected: AtomicBool,
    info: AdapterInfo,
    address: IpAddr,
    port: u16,
    src_addr: u8,
    dst_addr: u8,
    stream: Option<tokio::sync::Mutex<tokio::net::TcpStream>>,
}

impl WifiAdapter {
    /// Create a new WiFi adapter instance using the default address (`192.168.4.1:6801`).
    ///
    /// Defaults:
    /// - logical addrs: tester=`0xF4`, target=`0x10` (override this!)
    pub fn new() -> Self {
        Self::new_with(IpAddr::V4(WIFI_ADAPTER_IP))
    }

    /// Create a new WiFi adapter instance for the given adapter IP address.
    pub fn new_with(address: IpAddr) -> Self {
        Self {
            connected: AtomicBool::new(false),
            info: AdapterInfo {
                name: "WiFi / HSFZ".into(),
                connection_type: ConnectionType::Wifi {
                    address,
                    port: WIFI_DEFAULT_PORT,
                },
                firmware_version: None,
                identifier: None,
            },
            address,
            port: WIFI_DEFAULT_PORT,
            src_addr: DEFAULT_TESTER_ADDR,
            dst_addr: DEFAULT_TARGET_ADDR,
            stream: None,
        }
    }

    /// Override the TCP port (default: 6801).
    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self.info.connection_type = ConnectionType::Wifi {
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
    pub fn set_target_addr(&mut self, ecu_dst: u8) {
        self.dst_addr = ecu_dst;
    }

    /// Get the current destination ECU logical address (DST).
    pub fn target_addr(&self) -> u8 {
        self.dst_addr
    }
}

impl Default for WifiAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for WifiAdapter {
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
