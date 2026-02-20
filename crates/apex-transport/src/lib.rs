//! # apex-transport
//!
//! Async transport trait for ECU adapter communication.
//!
//! This crate defines the [`Transport`] trait — the abstraction layer between
//! the diagnostic protocol stack (UDS, flash, metrics) and the physical adapter
//! hardware (WiFi adapter, FTDI/KDCAN USB, future own hardware).
//!
//! Adding support for a new adapter means implementing [`Transport`] for it;
//! no other crate in the workspace needs to change.
//!
//! # Architecture
//!
//! ```text
//! ┌─────────────┐   ┌─────────────┐   ┌─────────────┐
//! │ apex-flash   │   │ apex-backup │   │ apex-metrics │
//! └──────┬──────┘   └──────┬──────┘   └──────┬──────┘
//!        │                 │                  │
//!        └────────┬────────┴──────────────────┘
//!                 │
//!          ┌──────▼──────┐
//!          │   apex-uds   │
//!          └──────┬──────┘
//!                 │
//!        ┌────────▼────────┐    <-- This crate defines this boundary
//!        │ apex-transport   │
//!        │   (trait only)   │
//!        └────────┬────────┘
//!                 │
//!          ┌──────▼──────┐
//!          │ apex-adapter │   WiFi / FTDI / Future
//!          └─────────────┘
//! ```

use std::net::IpAddr;
use std::time::Duration;

use apex_common::CanaryError;
use bytes::Bytes;

pub mod trace;

/// Information about a discovered adapter.
///
/// Returned by [`Transport::discover`] when scanning for available adapters
/// on the network or USB bus.
#[derive(Debug, Clone)]
pub struct AdapterInfo {
    /// Human-readable name for this adapter (e.g., "Wireless adapter").
    pub name: String,

    /// The type of connection this adapter uses.
    pub connection_type: ConnectionType,

    /// Adapter firmware version, if reported during discovery.
    pub firmware_version: Option<String>,

    /// Unique identifier for this adapter instance (e.g., serial number, MAC address).
    pub identifier: Option<String>,
}

/// How the adapter connects to the host device.
///
/// From RE — supported cable types:
/// - WiFi adapter (current, universal)
/// - ENET cable (Ethernet-to-OBD)
/// - K+DCAN cable (legacy, limited support)
/// - Orange WiFi adapter (legacy, limited support)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionType {
    /// WiFi connection (e.g., wireless adapter at 192.168.4.1).
    Wifi {
        /// IP address of the adapter.
        address: IpAddr,
        /// TCP port number.
        port: u16,
    },
    /// USB connection via FTDI/KDCAN cable.
    Usb {
        /// USB vendor ID (e.g., 0x0403 for FTDI).
        vendor_id: u16,
        /// USB product ID.
        product_id: u16,
    },
    /// ENET (Ethernet-to-OBD) cable connection.
    ///
    /// Direct TCP connection to the ECU's diagnostic interface via
    /// the vehicle's Ethernet port. Used on F/G-series BMWs.
    Enet {
        /// IP address of the ECU on the ENET interface.
        address: IpAddr,
        /// TCP port number (typically 6801).
        port: u16,
    },
    /// Legacy WiFi adapter (limited support, deprecated).
    ///
    /// Orange WiFi adapters are no longer supported for newer engines.
    LegacyWifi {
        /// IP address of the legacy adapter.
        address: IpAddr,
        /// TCP port number.
        port: u16,
    },
}

/// Async transport trait for sending and receiving raw diagnostic frames.
///
/// All communication with the ECU goes through this trait. Implementations
/// handle the physical connection details (WiFi HTTP, USB serial, etc.)
/// while the UDS layer and higher crates work with raw byte frames.
///
/// # Dyn Compatibility
///
/// This trait uses `async fn` methods. That makes it **not** dyn-compatible
/// (you cannot use `Box<dyn Transport>` directly on stable Rust).
///
/// The intended usage in this workspace is:
/// - keep transports as concrete types and pass them via generics
/// - if runtime selection is needed, wrap adapters in an enum and implement
///   `Transport` for the enum (static dispatch)
///
/// # Implementors
///
/// - `apex-adapter::wifi::WifiAdapter` — wireless adapter (192.168.4.1)
/// - `apex-adapter::ftdi::FtdiAdapter` — KDCAN / FTDI USB
///
/// # Example
///
/// ```rust,no_run
/// use apex_transport::{Transport, AdapterInfo};
///
/// async fn example<T: Transport>(transport: &T) {
///     let request = bytes::Bytes::from_static(&[0x10, 0x03]); // DiagnosticSessionControl
///     match transport.send_receive(&request, std::time::Duration::from_secs(2)).await {
///         Ok(response) => println!("ECU responded: {:02X?}", response),
///         Err(e) => eprintln!("Communication error: {e}"),
///     }
/// }
/// ```
#[allow(async_fn_in_trait)]
pub trait Transport: Send + Sync {
    /// Scan for available adapters of this type.
    ///
    /// Returns a list of adapters found on the network or USB bus.
    /// An empty list means no adapters were detected.
    ///
    /// Some transports (WiFi, ENET) return a single hardcoded entry without
    /// performing actual network scanning, since the caller typically already
    /// knows the adapter address. This is valid — the method exists primarily
    /// for USB/serial adapters where enumeration is meaningful.
    async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError>;

    /// Open a connection to the adapter.
    ///
    /// Must be called before [`send_receive`](Transport::send_receive).
    /// Returns an error if the adapter is unreachable or busy.
    async fn connect(&mut self) -> Result<(), CanaryError>;

    /// Close the connection to the adapter.
    ///
    /// Safe to call multiple times. After disconnect, the transport can
    /// be reconnected by calling [`connect`](Transport::connect) again.
    async fn disconnect(&mut self) -> Result<(), CanaryError>;

    /// Check whether the transport is currently connected.
    fn is_connected(&self) -> bool;

    /// Send a raw diagnostic request and wait for the response.
    ///
    /// The `timeout` parameter sets the maximum time to wait for a response
    /// from the ECU. If the ECU does not respond in time, returns
    /// [`CanaryError::Timeout`].
    ///
    /// # Parameters
    ///
    /// - `request`: Raw diagnostic frame bytes (e.g., UDS request PDU).
    /// - `timeout`: Maximum time to wait for a response.
    ///
    /// # Returns
    ///
    /// The raw response bytes from the ECU, or an error.
    async fn send_receive(&self, request: &Bytes, timeout: Duration) -> Result<Bytes, CanaryError>;

    /// Send a raw diagnostic request without waiting for a response.
    ///
    /// Used for broadcast messages or fire-and-forget commands
    /// (e.g., ECU reset where no response is expected).
    async fn send(&self, request: &Bytes) -> Result<(), CanaryError>;

    /// Receive a response frame without sending a new request.
    ///
    /// # NRC 0x78 dual-layer contract
    ///
    /// NRC 0x78 (ResponsePending) is handled at two layers:
    ///
    /// 1. **Transport layer** (preferred): WiFi, ENET, and FTDI adapters
    ///    consume NRC 0x78 internally in `send_receive`, reading additional
    ///    frames until the ECU's final response arrives (capped at 200
    ///    retries). The UDS layer never sees 0x78 from these transports.
    ///
    /// 2. **UDS layer** (fallback): If a transport does NOT handle 0x78
    ///    internally and the UDS client sees it in the response, it calls
    ///    `receive()` in a loop (P2* timeout, up to 200 retries). This
    ///    path only activates for transports that override `receive()`.
    ///
    /// Custom transports should either:
    /// - Handle 0x78 internally (like WiFi/ENET/FTDI) and never surface it
    /// - Override `receive()` and let 0x78 pass through from `send_receive`
    ///
    /// The default implementation returns an error, which causes the UDS
    /// layer to surface 0x78 as a normal NRC error.
    async fn receive(&self, _timeout: Duration) -> Result<Bytes, CanaryError> {
        Err(CanaryError::Internal(
            "standalone receive not supported by this transport".into(),
        ))
    }

    /// Get information about the currently connected adapter.
    ///
    /// Returns `None` if not connected.
    fn adapter_info(&self) -> Option<&AdapterInfo>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_info_debug() {
        let info = AdapterInfo {
            name: "Test Adapter".into(),
            connection_type: ConnectionType::Wifi {
                address: "192.168.4.1".parse().unwrap(),
                port: 6801,
            },
            firmware_version: Some("1.2.3".into()),
            identifier: Some("SERIAL-001".into()),
        };
        let debug = format!("{info:?}");
        assert!(debug.contains("Test Adapter"));
        assert!(debug.contains("192.168.4.1"));
    }

    #[test]
    fn connection_type_equality() {
        let wifi1 = ConnectionType::Wifi {
            address: "192.168.4.1".parse().unwrap(),
            port: 6801,
        };
        let wifi2 = ConnectionType::Wifi {
            address: "192.168.4.1".parse().unwrap(),
            port: 6801,
        };
        let wifi_diff = ConnectionType::Wifi {
            address: "192.168.4.2".parse().unwrap(),
            port: 6801,
        };
        let usb = ConnectionType::Usb {
            vendor_id: 0x0403,
            product_id: 0x6001,
        };
        assert_eq!(wifi1, wifi2);
        assert_ne!(wifi1, wifi_diff);
        assert_ne!(wifi1, usb);
    }

    #[test]
    fn connection_type_usb_equality() {
        let usb1 = ConnectionType::Usb {
            vendor_id: 0x0403,
            product_id: 0x6001,
        };
        let usb2 = ConnectionType::Usb {
            vendor_id: 0x0403,
            product_id: 0x6001,
        };
        let usb_diff = ConnectionType::Usb {
            vendor_id: 0x0403,
            product_id: 0x6015,
        };
        assert_eq!(usb1, usb2);
        assert_ne!(usb1, usb_diff);
    }

    #[test]
    fn adapter_info_clone() {
        let info = AdapterInfo {
            name: "Test".into(),
            connection_type: ConnectionType::Usb {
                vendor_id: 0x0403,
                product_id: 0x6001,
            },
            firmware_version: None,
            identifier: None,
        };
        let cloned = info.clone();
        assert_eq!(cloned.name, "Test");
        assert_eq!(cloned.firmware_version, None);
    }

    #[test]
    fn connection_type_enet() {
        let enet = ConnectionType::Enet {
            address: "169.254.0.1".parse().unwrap(),
            port: 6801,
        };
        let debug = format!("{enet:?}");
        assert!(debug.contains("Enet"));
        assert!(debug.contains("169.254.0.1"));
    }

    #[test]
    fn connection_type_legacy_wifi() {
        let legacy = ConnectionType::LegacyWifi {
            address: "192.168.1.100".parse().unwrap(),
            port: 35000,
        };
        let legacy2 = legacy.clone();
        assert_eq!(legacy, legacy2);
        assert_ne!(
            legacy,
            ConnectionType::Wifi {
                address: "192.168.1.100".parse().unwrap(),
                port: 35000,
            }
        );
    }
}
