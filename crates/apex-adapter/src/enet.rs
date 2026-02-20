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
use std::time::{Duration, Instant};

use apex_common::CanaryError;
use apex_transport::{AdapterInfo, ConnectionType, Transport};
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Default ENET port used by many BMW diagnostic stacks.
pub const ENET_DEFAULT_PORT: u16 = 6801;

/// Default logical address used by many tester implementations (community convention).
pub const DEFAULT_TESTER_ADDR: u8 = 0xF4;

/// Default target logical address. This is a placeholder; set explicitly per vehicle.
pub const DEFAULT_TARGET_ADDR: u8 = 0x10;

const HSFZ_TYPE_MESSAGE: u16 = 0x0001;
const HSFZ_TYPE_ECHO: u16 = 0x0002;
const HSFZ_TYPE_ERROR: u16 = 0x0040;

/// Cap frame sizes to avoid allocating unbounded buffers on corrupted streams.
const MAX_HSFZ_LEN: usize = 0x20_000;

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

    fn build_frame(&self, ty: u16, payload: &[u8]) -> Result<Vec<u8>, CanaryError> {
        if payload.len() + 2 > MAX_HSFZ_LEN {
            return Err(CanaryError::Internal(format!(
                "HSFZ payload too large: {} bytes (max {})",
                payload.len(),
                MAX_HSFZ_LEN - 2
            )));
        }
        // LENGTH counts [SRC, DST, PAYLOAD...]
        let len = (payload.len() + 2) as u32;
        let mut out = Vec::with_capacity(4 + 2 + 2 + payload.len());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&ty.to_be_bytes());
        out.push(self.src_addr);
        out.push(self.dst_addr);
        out.extend_from_slice(payload);
        Ok(out)
    }

    async fn read_frame(
        stream: &mut tokio::net::TcpStream,
        timeout: Duration,
        connected: &AtomicBool,
    ) -> Result<(u16, u8, u8, Bytes), CanaryError> {
        let start = Instant::now();

        let mut len_buf = [0u8; 4];
        tokio::time::timeout(timeout, stream.read_exact(&mut len_buf))
            .await
            .map_err(|_| CanaryError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
            })?
            .map_err(|e| {
                connected.store(false, Ordering::Release);
                CanaryError::ConnectionLost {
                    reason: format!("tcp read length: {e}"),
                }
            })?;
        let len = u32::from_be_bytes(len_buf) as usize;
        if len > MAX_HSFZ_LEN {
            connected.store(false, Ordering::Release);
            return Err(CanaryError::Internal(format!(
                "HSFZ frame too large: len={len} > max={MAX_HSFZ_LEN}"
            )));
        }

        // Past this point the length header has been consumed. Any read
        // failure leaves the TCP stream desynchronized — mark the
        // connection as broken so callers don't attempt further I/O.

        let elapsed = start.elapsed();
        if elapsed >= timeout {
            return Err(CanaryError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
            });
        }
        let remaining = timeout.saturating_sub(elapsed);

        let mut ty_buf = [0u8; 2];
        tokio::time::timeout(remaining, stream.read_exact(&mut ty_buf))
            .await
            .map_err(|_| {
                connected.store(false, Ordering::Release);
                CanaryError::Timeout {
                    timeout_ms: timeout.as_millis() as u64,
                }
            })?
            .map_err(|e| {
                connected.store(false, Ordering::Release);
                CanaryError::ConnectionLost {
                    reason: format!("partial HSFZ frame read (type), stream desynchronized: {e}"),
                }
            })?;
        let ty = u16::from_be_bytes(ty_buf);

        let elapsed = start.elapsed();
        if elapsed >= timeout {
            connected.store(false, Ordering::Release);
            return Err(CanaryError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
            });
        }
        let remaining = timeout.saturating_sub(elapsed);

        if len < 2 {
            connected.store(false, Ordering::Release);
            return Err(CanaryError::Internal(format!(
                "HSFZ frame length too small: {len}"
            )));
        }
        let mut body = vec![0u8; len];
        tokio::time::timeout(remaining, stream.read_exact(&mut body))
            .await
            .map_err(|_| {
                connected.store(false, Ordering::Release);
                CanaryError::Timeout {
                    timeout_ms: timeout.as_millis() as u64,
                }
            })?
            .map_err(|e| {
                connected.store(false, Ordering::Release);
                CanaryError::ConnectionLost {
                    reason: format!("partial HSFZ frame read (body), stream desynchronized: {e}"),
                }
            })?;

        let src = body[0];
        let dst = body[1];
        let payload = Bytes::copy_from_slice(&body[2..]);
        Ok((ty, src, dst, payload))
    }

    async fn read_matching_response(
        &self,
        stream: &mut tokio::net::TcpStream,
        timeout: Duration,
    ) -> Result<Bytes, CanaryError> {
        let start = Instant::now();
        loop {
            let elapsed = start.elapsed();
            if elapsed >= timeout {
                return Err(CanaryError::Timeout {
                    timeout_ms: timeout.as_millis() as u64,
                });
            }
            let remaining = timeout.saturating_sub(elapsed);

            let (ty, src, dst, payload) =
                Self::read_frame(stream, remaining, &self.connected).await?;

            match ty {
                HSFZ_TYPE_ECHO => {
                    // ignore
                    continue;
                }
                HSFZ_TYPE_ERROR => {
                    return Err(CanaryError::Internal(format!(
                        "HSFZ error frame (src=0x{src:02X} dst=0x{dst:02X})"
                    )));
                }
                HSFZ_TYPE_MESSAGE => {
                    // Expect response to be addressed to the tester, coming from the target.
                    if src == self.dst_addr && dst == self.src_addr {
                        return Ok(payload);
                    }
                    // Some gateways may forward other frames; ignore those.
                    continue;
                }
                other => {
                    tracing::debug!(
                        "ignoring unknown HSFZ type=0x{other:04X} src=0x{src:02X} dst=0x{dst:02X}"
                    );
                    continue;
                }
            }
        }
    }
}

impl Transport for EnetAdapter {
    async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError> {
        // ENET "adapters" are typically just a cable + network interface, not something
        // we can reliably discover from userland without platform-specific scanning.
        Ok(vec![self.info.clone()])
    }

    async fn connect(&mut self) -> Result<(), CanaryError> {
        let addr = (self.address, self.port);
        let stream = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::TcpStream::connect(addr),
        )
        .await
        .map_err(|_| CanaryError::Timeout { timeout_ms: 5000 })?
        .map_err(|e| CanaryError::ConnectionLost {
            reason: format!("connect {addr:?}: {e}"),
        })?;
        let _ = stream.set_nodelay(true);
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
        let mut guard = self
            .stream
            .as_ref()
            .ok_or_else(|| CanaryError::Internal("not connected".into()))?
            .lock()
            .await;

        let frame = self.build_frame(HSFZ_TYPE_MESSAGE, request.as_ref())?;
        guard
            .write_all(&frame)
            .await
            .map_err(|e| {
                self.connected.store(false, Ordering::Release);
                CanaryError::ConnectionLost {
                    reason: format!("tcp write: {e}"),
                }
            })?;
        guard
            .flush()
            .await
            .map_err(|e| {
                self.connected.store(false, Ordering::Release);
                CanaryError::ConnectionLost {
                    reason: format!("tcp flush: {e}"),
                }
            })?;

        // Read until we get the matching response, skipping echoes/other modules.
        let mut resp = self
            .read_matching_response(&mut guard, timeout)
            .await
            .map_err(|e| {
                if matches!(&e, CanaryError::ConnectionLost { .. }) {
                    self.connected.store(false, Ordering::Release);
                }
                e
            })?;

        // UDS "response pending" (NRC 0x78) is a valid intermediate response for
        // long-running operations. Keep reading until the final response arrives.
        // Limit retries to prevent infinite loops if the ECU never sends a final response.
        let mut pending_count = 0u32;
        const MAX_PENDING_RETRIES: u32 = 200;
        while resp.len() >= 3 && resp[0] == 0x7F && resp[2] == 0x78 {
            pending_count += 1;
            if pending_count >= MAX_PENDING_RETRIES {
                return Err(CanaryError::Timeout {
                    timeout_ms: timeout.as_millis() as u64,
                });
            }
            resp = self
                .read_matching_response(&mut guard, timeout)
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

    async fn send(&self, request: &Bytes) -> Result<(), CanaryError> {
        if !self.is_connected() {
            return Err(CanaryError::ConnectionLost {
                reason: "adapter not connected".into(),
            });
        }
        let mut guard = self
            .stream
            .as_ref()
            .ok_or_else(|| CanaryError::Internal("not connected".into()))?
            .lock()
            .await;
        let frame = self.build_frame(HSFZ_TYPE_MESSAGE, request.as_ref())?;
        guard
            .write_all(&frame)
            .await
            .map_err(|e| {
                self.connected.store(false, Ordering::Release);
                CanaryError::ConnectionLost {
                    reason: format!("tcp write: {e}"),
                }
            })?;
        guard
            .flush()
            .await
            .map_err(|e| {
                self.connected.store(false, Ordering::Release);
                CanaryError::ConnectionLost {
                    reason: format!("tcp flush: {e}"),
                }
            })?;
        Ok(())
    }

    fn adapter_info(&self) -> Option<&AdapterInfo> {
        if self.connected.load(Ordering::Acquire) {
            Some(&self.info)
        } else {
            None
        }
    }
}
