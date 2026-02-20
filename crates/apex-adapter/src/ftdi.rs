//! FTDI / K+DCAN USB adapter transport implementation.
//!
//! With feature `serial`: full ISO-TP over serial at 500k baud (K+DCAN format).
//! Without: stub for mobile FFI (app provides bytes via native layer).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use apex_common::CanaryError;
use apex_transport::{AdapterInfo, ConnectionType, Transport};
use bytes::Bytes;

#[cfg(feature = "serial")]
use crate::isotp::{
    encode_consecutive_frame, encode_first_frame, encode_single_frame, flow_control_frame,
    pack_kdcan_frame, parse_response_frame,
};

#[cfg(feature = "serial")]
use tokio_serial::SerialPortBuilderExt;

/// BMW DME diagnostic request CAN ID (used when feature "serial" is enabled).
#[allow(dead_code)]
const CAN_ID_REQUEST: u32 = 0x6F1;
/// BMW DME diagnostic response CAN ID (used when feature "serial" is enabled).
#[allow(dead_code)]
const CAN_ID_RESPONSE: u32 = 0x6F9;

/// Maximum number of NRC 0x78 (ResponsePending) replies before aborting.
#[cfg(feature = "serial")]
const MAX_PENDING_RETRIES: usize = 200;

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
    connected: AtomicBool,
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
            connected: AtomicBool::new(false),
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
            .map(|p| p.port_name)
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
    fn stmin_to_duration(stmin: u8) -> Duration {
        match stmin {
            // 0x00..=0x7F: milliseconds
            0x00..=0x7F => Duration::from_millis(stmin as u64),
            // 0xF1..=0xF9: 100..900 microseconds
            0xF1..=0xF9 => Duration::from_micros((stmin as u64 - 0xF0) * 100),
            // Reserved/unsupported: treat as 0 delay.
            _ => Duration::from_millis(127),
        }
    }

    async fn write_can_frame(
        port: &mut tokio::sync::MutexGuard<'_, tokio_serial::SerialStream>,
        can_id: u32,
        data: &[u8; 8],
    ) -> Result<(), CanaryError> {
        use tokio::io::AsyncWriteExt;
        let frame = pack_kdcan_frame(can_id, data);
        port.write_all(&frame)
            .await
            .map_err(|e| CanaryError::ConnectionLost {
                reason: format!("serial write: {e}"),
            })?;
        port.flush()
            .await
            .map_err(|e| CanaryError::ConnectionLost {
                reason: format!("serial flush: {e}"),
            })?;
        Ok(())
    }

    async fn read_can_frame(
        port: &mut tokio::sync::MutexGuard<'_, tokio_serial::SerialStream>,
        expected_id: u32,
        timeout: Duration,
    ) -> Result<[u8; 8], CanaryError> {
        use tokio::io::AsyncReadExt;

        // K+DCAN adapters can produce frames for multiple modules. For safety,
        // ignore any CAN IDs that are not the expected diagnostic response ID.
        let start = std::time::Instant::now();
        loop {
            let elapsed = start.elapsed();
            if elapsed >= timeout {
                return Err(CanaryError::Timeout {
                    timeout_ms: timeout.as_millis() as u64,
                });
            }
            let remaining = timeout.saturating_sub(elapsed);

            let mut header = [0u8; 5];
            tokio::time::timeout(remaining, port.read_exact(&mut header))
                .await
                .map_err(|_| CanaryError::Timeout {
                    timeout_ms: timeout.as_millis() as u64,
                })?
                .map_err(|e| CanaryError::ConnectionLost {
                    reason: format!("serial read header: {e}"),
                })?;
            let can_id = (header[0] as u32) << 24
                | (header[1] as u32) << 16
                | (header[2] as u32) << 8
                | header[3] as u32;
            let dlc = header[4];
            if dlc == 0 || dlc > 8 {
                return Err(CanaryError::ConnectionLost {
                    reason: format!("invalid CAN DLC: {dlc}, serial stream may be desynchronized"),
                });
            }

            let elapsed = start.elapsed();
            if elapsed >= timeout {
                return Err(CanaryError::Timeout {
                    timeout_ms: timeout.as_millis() as u64,
                });
            }
            let remaining = timeout.saturating_sub(elapsed);

            let mut data = [0u8; 8];
            let n = (dlc as usize).min(8);
            tokio::time::timeout(remaining, port.read_exact(&mut data[..n]))
                .await
                .map_err(|_| CanaryError::Timeout {
                    timeout_ms: timeout.as_millis() as u64,
                })?
                .map_err(|e| CanaryError::ConnectionLost {
                    reason: format!("serial read data: {e}"),
                })?;

            if can_id != expected_id {
                tracing::debug!(
                    "ignoring CAN ID 0x{:X}, expected 0x{:X}",
                    can_id,
                    expected_id
                );
                continue;
            }
            return Ok(data);
        }
    }

    async fn send_isotp_pdu(
        port: &mut tokio::sync::MutexGuard<'_, tokio_serial::SerialStream>,
        pdu: &[u8],
        timeout: Duration,
    ) -> Result<(), CanaryError> {
        if pdu.len() <= 7 {
            let frame = encode_single_frame(pdu)
                .ok_or_else(|| CanaryError::Internal("single frame encode".into()))?;
            Self::write_can_frame(port, CAN_ID_REQUEST, &frame).await?;
            return Ok(());
        }

        let (first, mut rest) = encode_first_frame(pdu)
            .ok_or_else(|| CanaryError::Internal("first frame encode".into()))?;
        Self::write_can_frame(port, CAN_ID_REQUEST, &first).await?;

        // Read FlowControl (ISO-TP): 0x30 FS BS STmin.
        const MAX_FC_WAITS: usize = 1000;
        let mut bs: u8;
        let mut stmin: Duration;
        let mut fc_wait_count = 0usize;
        loop {
            let fc = Self::read_can_frame(port, CAN_ID_RESPONSE, timeout).await?;
            if (fc[0] & 0xF0) != 0x30 {
                return Err(CanaryError::Internal("expected flow control".into()));
            }
            let fs = fc[0] & 0x0F;
            match fs {
                0x00 => {
                    // Continue to send
                    bs = fc[1];
                    stmin = Self::stmin_to_duration(fc[2]);
                    break;
                }
                0x01 => {
                    fc_wait_count += 1;
                    if fc_wait_count > MAX_FC_WAITS {
                        return Err(CanaryError::Internal(
                            "ECU sent too many FlowControl Wait frames".into(),
                        ));
                    }
                    continue;
                }
                0x02 => {
                    return Err(CanaryError::Internal(
                        "ISO-TP flow control overflow/abort".into(),
                    ));
                }
                _ => {
                    return Err(CanaryError::Internal(format!(
                        "unknown ISO-TP flow status 0x{fs:02X}"
                    )));
                }
            }
        }

        let mut seq: u8 = 1;
        let mut sent_in_block: u8 = 0;
        while !rest.is_empty() {
            // If ECU requested block segmentation, stop and wait for the next FlowControl.
            if bs != 0 && sent_in_block >= bs {
                sent_in_block = 0;
                let mut fc_wait_count2 = 0usize;
                loop {
                    let fc = Self::read_can_frame(port, CAN_ID_RESPONSE, timeout).await?;
                    if (fc[0] & 0xF0) != 0x30 {
                        return Err(CanaryError::Internal("expected flow control".into()));
                    }
                    let fs = fc[0] & 0x0F;
                    match fs {
                        0x00 => {
                            bs = fc[1];
                            stmin = Self::stmin_to_duration(fc[2]);
                            break;
                        }
                        0x01 => {
                            fc_wait_count2 += 1;
                            if fc_wait_count2 > MAX_FC_WAITS {
                                return Err(CanaryError::Internal(
                                    "ECU sent too many FlowControl Wait frames".into(),
                                ));
                            }
                            continue;
                        }
                        0x02 => {
                            return Err(CanaryError::Internal(
                                "ISO-TP flow control overflow/abort".into(),
                            ));
                        }
                        _ => {
                            return Err(CanaryError::Internal(format!(
                                "unknown ISO-TP flow status 0x{fs:02X}"
                            )));
                        }
                    }
                }
            }

            let chunk = if rest.len() >= 7 { &rest[..7] } else { rest };
            let frame = encode_consecutive_frame(seq, chunk);
            Self::write_can_frame(port, CAN_ID_REQUEST, &frame).await?;
            sent_in_block = sent_in_block.saturating_add(1);
            rest = if rest.len() > 7 { &rest[7..] } else { &[] };
            seq = (seq + 1) & 0x0F;
            if !rest.is_empty() && !stmin.is_zero() {
                tokio::time::sleep(stmin).await;
            }
        }

        Ok(())
    }

    async fn read_isotp_pdu(
        port: &mut tokio::sync::MutexGuard<'_, tokio_serial::SerialStream>,
        timeout: Duration,
    ) -> Result<Bytes, CanaryError> {
        let rx = Self::read_can_frame(port, CAN_ID_RESPONSE, timeout).await?;
        let (single, total_or_len, first_chunk) = parse_response_frame(&rx)?;

        if single {
            return Ok(Bytes::copy_from_slice(first_chunk));
        }

        let total_len = total_or_len;
        const MAX_ISOTP_LEN: usize = 4095;
        if total_len > MAX_ISOTP_LEN || total_len == 0 {
            return Err(CanaryError::Internal(format!(
                "ISO-TP first frame length out of range: {total_len}"
            )));
        }
        let mut out = Vec::with_capacity(total_len);
        out.extend_from_slice(first_chunk);

        // Receiver must send FlowControl before ECU will send consecutive frames.
        let fc = flow_control_frame();
        Self::write_can_frame(port, CAN_ID_REQUEST, &fc).await?;

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut expected_seq = 1u8;
        while out.len() < total_len {
            let remaining = deadline
                .checked_duration_since(tokio::time::Instant::now())
                .unwrap_or_default()
                .min(timeout);
            if remaining.is_zero() {
                return Err(CanaryError::Timeout { timeout_ms: 30000 });
            }
            let cf = Self::read_can_frame(port, CAN_ID_RESPONSE, remaining).await?;
            if (cf[0] & 0xF0) != 0x20 {
                return Err(CanaryError::Internal("expected consecutive frame".into()));
            }
            if (cf[0] & 0x0F) != expected_seq {
                return Err(CanaryError::Internal("wrong consecutive sequence".into()));
            }
            expected_seq = (expected_seq + 1) & 0x0F;
            let need = (total_len - out.len()).min(7);
            out.extend_from_slice(&cf[1..1 + need]);
        }
        Ok(Bytes::from(out))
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
            let detected = Self::list_ports();
            let path = self
                .port_path
                .as_deref()
                .or_else(|| detected.first().map(String::as_str))
                .ok_or_else(|| CanaryError::Internal("no serial port specified or found".into()))?;
            let stream = tokio_serial::new(path, 500_000)
                .data_bits(tokio_serial::DataBits::Eight)
                .stop_bits(tokio_serial::StopBits::One)
                .parity(tokio_serial::Parity::None)
                .open_native_async()
                .map_err(|e| CanaryError::ConnectionLost {
                    reason: format!("open {path}: {e}"),
                })?;
            self.port = Some(tokio::sync::Mutex::new(stream));
            self.connected.store(true, Ordering::Release);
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
        #[cfg(feature = "serial")]
        {
            let mut port_guard = self
                .port
                .as_ref()
                .ok_or_else(|| CanaryError::Internal("not connected".into()))?
                .lock()
                .await;

            Self::send_isotp_pdu(&mut port_guard, request.as_ref(), timeout)
                .await
                .map_err(|e| {
                    if matches!(&e, CanaryError::ConnectionLost { .. }) {
                        self.connected.store(false, Ordering::Release);
                    }
                    e
                })?;

            // UDS "response pending" (NRC 0x78) is a valid intermediate response
            // for long-running operations (e.g., erase routines). Keep reading until
            // the final positive/negative response is received.
            let mut resp = Self::read_isotp_pdu(&mut port_guard, timeout)
                .await
                .map_err(|e| {
                    if matches!(&e, CanaryError::ConnectionLost { .. }) {
                        self.connected.store(false, Ordering::Release);
                    }
                    e
                })?;
            let mut pending_count = 0usize;
            while resp.len() >= 3 && resp[0] == 0x7F && resp[2] == 0x78 {
                pending_count += 1;
                if pending_count > MAX_PENDING_RETRIES {
                    return Err(CanaryError::Internal(
                        "ECU sent too many ResponsePending (0x78) NRCs".into(),
                    ));
                }
                resp = Self::read_isotp_pdu(&mut port_guard, timeout)
                    .await
                    .map_err(|e| {
                        if matches!(&e, CanaryError::ConnectionLost { .. }) {
                            self.connected.store(false, Ordering::Release);
                        }
                        e
                    })?;
            }
            Ok(resp)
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
        if !self.is_connected() {
            return Err(CanaryError::ConnectionLost {
                reason: "adapter not connected".into(),
            });
        }
        #[cfg(feature = "serial")]
        {
            let mut port_guard = self
                .port
                .as_ref()
                .ok_or_else(|| CanaryError::Internal("not connected".into()))?
                .lock()
                .await;
            // `send()` is used for silent keep-alives (TesterPresent 0x3E 0x80) and
            // similar fire-and-forget messages. We still need to complete ISO-TP
            // framing, including FlowControl handling for multi-frame requests.
            Self::send_isotp_pdu(&mut port_guard, request.as_ref(), Duration::from_secs(2))
                .await
                .map_err(|e| {
                    if matches!(&e, CanaryError::ConnectionLost { .. }) {
                        self.connected.store(false, Ordering::Release);
                    }
                    e
                })?;
            Ok(())
        }
        #[cfg(not(feature = "serial"))]
        {
            let _ = (self, request);
            Err(CanaryError::Internal(
                "FTDI send requires 'serial' feature".into(),
            ))
        }
    }

    fn adapter_info(&self) -> Option<&AdapterInfo> {
        if self.connected.load(Ordering::Acquire) {
            Some(&self.info)
        } else {
            None
        }
    }
}
