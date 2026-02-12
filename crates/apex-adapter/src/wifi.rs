//! Wireless OBD adapter transport implementation.
//!
//! A common wireless adapter creates a WiFi access point. Once connected,
//! the adapter is typically reachable at `192.168.4.1`. The exact protocol
//! (HTTP, raw TCP, etc.) will be determined during reverse engineering.
//!
//! # Status
//!
//! **Scaffold only.** The protocol is not yet documented. This module will
//! be populated after adapter protocol RE is complete.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use apex_common::CanaryError;
use apex_transport::{AdapterInfo, ConnectionType, Transport};
use bytes::Bytes;

/// Default IP address for the wireless adapter.
pub const WIFI_ADAPTER_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 1);

/// Default port for the wireless adapter (to be confirmed by RE).
pub const WIFI_ADAPTER_PORT: u16 = 35000;

/// Wireless OBD adapter transport.
///
/// Communicates with the adapter over WiFi at [`WIFI_ADAPTER_IP`].
/// The phone/host must be connected to the adapter's WiFi AP first.
pub struct WifiAdapter {
    connected: bool,
    info: AdapterInfo,
}

impl WifiAdapter {
    /// Create a new WiFi adapter instance using the default address.
    pub fn new() -> Self {
        Self {
            connected: false,
            info: AdapterInfo {
                name: "Wireless adapter".into(),
                connection_type: ConnectionType::Wifi {
                    address: IpAddr::V4(WIFI_ADAPTER_IP),
                    port: WIFI_ADAPTER_PORT,
                },
                firmware_version: None,
                identifier: None,
            },
        }
    }
}

impl Default for WifiAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for WifiAdapter {
    async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError> {
        // TODO: Implement adapter discovery (ping 192.168.4.1, check response)
        // after protocol RE is complete.
        Ok(vec![])
    }

    async fn connect(&mut self) -> Result<(), CanaryError> {
        // TODO: Implement connection handshake after protocol RE.
        Err(CanaryError::Internal(
            "WiFi adapter protocol not yet implemented — pending RE".into(),
        ))
    }

    async fn disconnect(&mut self) -> Result<(), CanaryError> {
        self.connected = false;
        Ok(())
    }

    fn is_connected(&self) -> bool {
        self.connected
    }

    async fn send_receive(
        &self,
        _request: &Bytes,
        _timeout: Duration,
    ) -> Result<Bytes, CanaryError> {
        Err(CanaryError::Internal(
            "WiFi adapter protocol not yet implemented — pending RE".into(),
        ))
    }

    async fn send(&self, _request: &Bytes) -> Result<(), CanaryError> {
        Err(CanaryError::Internal(
            "WiFi adapter protocol not yet implemented — pending RE".into(),
        ))
    }

    fn adapter_info(&self) -> Option<&AdapterInfo> {
        if self.connected {
            Some(&self.info)
        } else {
            None
        }
    }
}
