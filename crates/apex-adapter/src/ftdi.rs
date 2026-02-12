//! FTDI / K+DCAN USB adapter transport implementation.
//!
//! With feature `serial`: full ISO-TP over serial at 500k baud (K+DCAN format).
//! Without: stub for mobile FFI (app provides bytes via native layer).

use std::time::Duration;

use apex_common::CanaryError;
use apex_transport::{AdapterInfo, ConnectionType, Transport};
use bytes::Bytes;

#[cfg(feature = "serial")]
use crate::isotp::{
    encode_consecutive_frame, encode_first_frame, encode_single_frame, pack_kdcan_frame,
    parse_response_frame,
};

/// BMW DME diagnostic request CAN ID (used when feature "serial" is enabled).
#[allow(dead_code)]
const CAN_ID_REQUEST: u32 = 0x6F1;
/// BMW DME diagnostic response CAN ID (used when feature "serial" is enabled).
#[allow(dead_code)]
const CAN_ID_RESPONSE: u32 = 0x6F9;

/// FTDI USB vendor ID.
pub const FTDI_VENDOR_ID: u16 = 0x0403;

/// FTDI standard product ID.
pub const FTDI_PRODUCT_ID_STANDARD: u16 = 0x6001;

/// FTDI alternate product ID (seen in some KDCAN cables).
pub const FTDI_PRODUCT_ID_ALT: u16 = 0x0000;

/// FTDI / KDCAN USB adapter transport.
///
/// With feature `serial`: connects to a serial port (e.g. `/dev/ttyUSB0`, `COM3`)
/// and performs ISO-TP over K+DCAN frame format. Without the feature, this is
/// a stub for the closed app's FFI layer.
pub struct FtdiAdapter {
    connected: bool,
    info: AdapterInfo,
    #[cfg(feature = "serial")]
    port: Option<tokio::sync::Mutex<tokio_serial::SerialStream>>,
    #[cfg(feature = "serial")]
    port_path: Option<String>,
}

impl FtdiAdapter {
    /// Create a new FTDI adapter instance.
    pub fn new() -> Self {
        Self {
            connected: false,
            info: AdapterInfo {
                name: "K+DCAN / FTDI USB".into(),
                connection_type: ConnectionType::Usb {
                    vendor_id: FTDI_VENDOR_ID,
                    product_id: FTDI_PRODUCT_ID_STANDARD,
                },
                firmware_version: None,
                identifier: None,
            },
            #[cfg(feature = "serial")]
            port: None,
            #[cfg(feature = "serial")]
            port_path: None,
        }
    }

    #[cfg(feature = "serial")]
    /// Connect using a specific serial port path (e.g. `/dev/ttyUSB0`, `COM3`).
    pub fn with_port(mut self, path: &str) -> Self {
        self.port_path = Some(path.to_string());
        self
    }

    #[cfg(feature = "serial")]
    /// List serial ports that may be K+DCAN adapters.
    pub fn list_ports() -> Vec<String> {
        serialport::available_ports()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| {
                match &p.port_type {
                    serialport::SerialPortType::UsbPort(usb) => {
                        if usb.vid == FTDI_VENDOR_ID {
                            Some(p.port_name.clone())
                        } else {
                            // CH340, CP2102, etc. often used for K+DCAN clones
                            Some(p.port_name.clone())
                        }
                    }
                    _ => Some(p.port_name),
                }
            })
            .collect()
    }
}

impl Default for FtdiAdapter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "serial")]
impl FtdiAdapter {
    async fn write_can_frame(
        port: &tokio::sync::MutexGuard<tokio_serial::SerialStream>,
        can_id: u32,
        data: &[u8; 8],
    ) -> Result<(), CanaryError> {
        use tokio::io::AsyncWriteExt;
        let frame = pack_kdcan_frame(can_id, data);
        let mut p = port;
        p.write_all(&frame)
            .await
            .map_err(|e| CanaryError::Internal(format!("serial write: {}", e)))?;
        p.flush()
            .await
            .map_err(|e| CanaryError::Internal(format!("serial flush: {}", e)))?;
        Ok(())
    }

    async fn read_can_frame(
        port: &tokio::sync::MutexGuard<tokio_serial::SerialStream>,
        expected_id: u32,
        timeout: Duration,
    ) -> Result<[u8; 8], CanaryError> {
        use tokio::io::AsyncReadExt;
        let mut header = [0u8; 5];
        let mut p = port;
        let _ = tokio::time::timeout(timeout, p.read_exact(&mut header))
            .await
            .map_err(|_| CanaryError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
            })??;
        let can_id = (header[0] as u32) << 24
            | (header[1] as u32) << 16
            | (header[2] as u32) << 8
            | header[3] as u32;
        let dlc = header[4];
        if can_id != expected_id {
            tracing::warn!(
                "unexpected CAN ID 0x{:X}, expected 0x{:X}",
                can_id,
                expected_id
            );
        }
        let mut data = [0u8; 8];
        let n = (dlc as usize).min(8);
        let _ = tokio::time::timeout(timeout, p.read_exact(&mut data[..n]))
            .await
            .map_err(|_| CanaryError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
            })??;
        Ok(data)
    }
}

impl Transport for FtdiAdapter {
    async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError> {
        #[cfg(feature = "serial")]
        {
            let paths = Self::list_ports();
            Ok(paths
                .into_iter()
                .map(|p| AdapterInfo {
                    name: format!("K+DCAN ({})", p),
                    connection_type: ConnectionType::Usb {
                        vendor_id: FTDI_VENDOR_ID,
                        product_id: FTDI_PRODUCT_ID_STANDARD,
                    },
                    firmware_version: None,
                    identifier: Some(p),
                })
                .collect())
        }
        #[cfg(not(feature = "serial"))]
        {
            let _ = self;
            Ok(vec![])
        }
    }

    async fn connect(&mut self) -> Result<(), CanaryError> {
        #[cfg(feature = "serial")]
        {
            let path = self
                .port_path
                .as_deref()
                .or_else(|| Self::list_ports().first().map(String::as_str))
                .ok_or_else(|| CanaryError::Internal("no serial port specified or found".into()))?;
            let stream = tokio_serial::new(path, 500_000)
                .data_bits(tokio_serial::DataBits::Eight)
                .stop_bits(tokio_serial::StopBits::One)
                .parity(tokio_serial::Parity::None)
                .open_native_async()
                .map_err(|e| CanaryError::Transport(format!("open {}: {}", path, e)))?;
            self.port = Some(tokio::sync::Mutex::new(stream));
            self.connected = true;
            if self.port_path.is_none() {
                self.port_path = Some(path.to_string());
            }
            Ok(())
        }
        #[cfg(not(feature = "serial"))]
        {
            let _ = self;
            Err(CanaryError::Internal(
                "FTDI adapter requires 'serial' feature or use FFI from app".into(),
            ))
        }
    }

    async fn disconnect(&mut self) -> Result<(), CanaryError> {
        #[cfg(feature = "serial")]
        {
            self.port = None;
        }
        self.connected = false;
        Ok(())
    }

    fn is_connected(&self) -> bool {
        self.connected
    }

    async fn send_receive(&self, request: &Bytes, timeout: Duration) -> Result<Bytes, CanaryError> {
        #[cfg(feature = "serial")]
        {
            let port_guard = self
                .port
                .as_ref()
                .ok_or_else(|| CanaryError::Internal("not connected".into()))?
                .lock()
                .await;

            let req = request.as_ref();
            if req.len() <= 7 {
                let frame = encode_single_frame(req)
                    .ok_or_else(|| CanaryError::Internal("single frame encode".into()))?;
                Self::write_can_frame(&port_guard, CAN_ID_REQUEST, &frame).await?;
                let rx = Self::read_can_frame(&port_guard, CAN_ID_RESPONSE, timeout).await?;
                let (single, len, data) = parse_response_frame(&rx)?;
                if !single {
                    return Err(CanaryError::Internal(
                        "expected single frame response".into(),
                    ));
                }
                let mut out = Vec::with_capacity(len);
                out.extend_from_slice(data);
                return Ok(Bytes::from(out));
            }

            // Multi-frame send
            let (first, mut rest) = encode_first_frame(req)
                .ok_or_else(|| CanaryError::Internal("first frame encode".into()))?;
            Self::write_can_frame(&port_guard, CAN_ID_REQUEST, &first).await?;

            let fc = Self::read_can_frame(&port_guard, CAN_ID_RESPONSE, timeout).await?;
            if fc[0] != 0x30 {
                return Err(CanaryError::Internal("expected flow control".into()));
            }

            let mut seq: u8 = 1;
            while !rest.is_empty() {
                let chunk = if rest.len() >= 7 { &rest[..7] } else { rest };
                let frame = encode_consecutive_frame(seq, chunk);
                Self::write_can_frame(&port_guard, CAN_ID_REQUEST, &frame).await?;
                rest = if rest.len() > 7 { &rest[7..] } else { &[] };
                seq = (seq % 15) + 1;
            }

            // Receive response
            let rx = Self::read_can_frame(&port_guard, CAN_ID_RESPONSE, timeout).await?;
            let (single, total_len, first_chunk) = parse_response_frame(&rx)?;

            if single {
                return Ok(Bytes::copy_from_slice(first_chunk));
            }

            let mut out = Vec::with_capacity(total_len);
            out.extend_from_slice(first_chunk);
            let mut expected_seq = 1u8;
            while out.len() < total_len {
                let cf = Self::read_can_frame(&port_guard, CAN_ID_RESPONSE, timeout).await?;
                if (cf[0] & 0xF0) != 0x20 {
                    return Err(CanaryError::Internal("expected consecutive frame".into()));
                }
                if (cf[0] & 0x0F) != expected_seq {
                    return Err(CanaryError::Internal("wrong consecutive sequence".into()));
                }
                expected_seq = (expected_seq % 15) + 1;
                let need = (total_len - out.len()).min(7);
                out.extend_from_slice(&cf[1..1 + need]);
            }
            Ok(Bytes::from(out))
        }
        #[cfg(not(feature = "serial"))]
        {
            let _ = (self, request, timeout);
            Err(CanaryError::Internal(
                "FTDI send_receive requires 'serial' feature".into(),
            ))
        }
    }

    async fn send(&self, request: &Bytes) -> Result<(), CanaryError> {
        let _ = request;
        // Fire-and-forget not used for standard UDS; could implement if needed.
        Err(CanaryError::Internal(
            "send without response not implemented".into(),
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
