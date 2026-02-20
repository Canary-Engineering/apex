//! Shared HSFZ (High Speed Fahrzeug Zugang) framing logic.
//!
//! Both [`EnetAdapter`](super::enet::EnetAdapter) and
//! [`WifiAdapter`](super::wifi::WifiAdapter) use the same on-wire HSFZ
//! protocol over TCP. This module provides the common constants and I/O
//! functions so the adapter modules only contain connection-specific
//! configuration.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use apex_common::CanaryError;
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub(crate) const HSFZ_TYPE_MESSAGE: u16 = 0x0001;
pub(crate) const HSFZ_TYPE_ECHO: u16 = 0x0002;
pub(crate) const HSFZ_TYPE_ERROR: u16 = 0x0040;

/// Cap frame sizes to avoid allocating unbounded buffers on corrupted streams.
pub(crate) const MAX_HSFZ_LEN: usize = 0x20_000;

/// Maximum NRC 0x78 ("response pending") retries before treating as timeout.
const MAX_PENDING_RETRIES: u32 = 200;

/// Serialize an HSFZ frame: `[LENGTH(u32 BE)][TYPE(u16 BE)][SRC][DST][PAYLOAD...]`.
pub(crate) fn build_hsfz_frame(
    src: u8,
    dst: u8,
    ty: u16,
    payload: &[u8],
) -> Result<Vec<u8>, CanaryError> {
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
    out.push(src);
    out.push(dst);
    out.extend_from_slice(payload);
    Ok(out)
}

/// Read a single HSFZ frame from `stream`.
///
/// Returns `(type, src, dst, payload)`. Marks `connected` as `false` on any
/// partial read that would leave the TCP stream desynchronized.
pub(crate) async fn read_hsfz_frame(
    stream: &mut TcpStream,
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

/// Read frames until one is a `HSFZ_TYPE_MESSAGE` addressed from
/// `expected_src` to `expected_dst`. Echo and unknown frames are silently
/// skipped; error frames produce an error.
pub(crate) async fn read_matching_hsfz_response(
    stream: &mut TcpStream,
    timeout: Duration,
    connected: &AtomicBool,
    expected_src: u8,
    expected_dst: u8,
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

        let (ty, src, dst, payload) = read_hsfz_frame(stream, remaining, connected).await?;

        match ty {
            HSFZ_TYPE_ECHO => continue,
            HSFZ_TYPE_ERROR => {
                return Err(CanaryError::Internal(format!(
                    "HSFZ error frame (src=0x{src:02X} dst=0x{dst:02X})"
                )));
            }
            HSFZ_TYPE_MESSAGE => {
                if src == expected_src && dst == expected_dst {
                    return Ok(payload);
                }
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

/// Send a UDS request and wait for the final response, handling NRC 0x78
/// ("response pending") automatically.
///
/// `src` is the tester logical address; `dst` is the target ECU address.
pub(crate) async fn hsfz_send_receive(
    stream_mutex: &tokio::sync::Mutex<TcpStream>,
    connected: &AtomicBool,
    src: u8,
    dst: u8,
    request: &Bytes,
    timeout: Duration,
) -> Result<Bytes, CanaryError> {
    let mut guard = stream_mutex.lock().await;

    let frame = build_hsfz_frame(src, dst, HSFZ_TYPE_MESSAGE, request.as_ref())?;
    guard.write_all(&frame).await.map_err(|e| {
        connected.store(false, Ordering::Release);
        CanaryError::ConnectionLost {
            reason: format!("tcp write: {e}"),
        }
    })?;
    guard.flush().await.map_err(|e| {
        connected.store(false, Ordering::Release);
        CanaryError::ConnectionLost {
            reason: format!("tcp flush: {e}"),
        }
    })?;

    // Response comes FROM the target (dst) TO the tester (src).
    let mut resp =
        read_matching_hsfz_response(&mut guard, timeout, connected, dst, src)
            .await
            .map_err(|e| {
                if matches!(&e, CanaryError::ConnectionLost { .. }) {
                    connected.store(false, Ordering::Release);
                }
                e
            })?;

    // UDS "response pending" (NRC 0x78) — keep reading until the final
    // response arrives, with a retry cap to prevent infinite loops.
    let mut pending_count = 0u32;
    while resp.len() >= 3 && resp[0] == 0x7F && resp[2] == 0x78 {
        pending_count += 1;
        if pending_count >= MAX_PENDING_RETRIES {
            return Err(CanaryError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
            });
        }
        resp = read_matching_hsfz_response(&mut guard, timeout, connected, dst, src)
            .await
            .map_err(|e| {
                if matches!(&e, CanaryError::ConnectionLost { .. }) {
                    connected.store(false, Ordering::Release);
                }
                e
            })?;
    }

    Ok(resp)
}

/// Send a UDS request (fire-and-forget, no response expected).
///
/// `src` is the tester logical address; `dst` is the target ECU address.
pub(crate) async fn hsfz_send(
    stream_mutex: &tokio::sync::Mutex<TcpStream>,
    connected: &AtomicBool,
    src: u8,
    dst: u8,
    request: &Bytes,
) -> Result<(), CanaryError> {
    let mut guard = stream_mutex.lock().await;

    let frame = build_hsfz_frame(src, dst, HSFZ_TYPE_MESSAGE, request.as_ref())?;
    guard.write_all(&frame).await.map_err(|e| {
        connected.store(false, Ordering::Release);
        CanaryError::ConnectionLost {
            reason: format!("tcp write: {e}"),
        }
    })?;
    guard.flush().await.map_err(|e| {
        connected.store(false, Ordering::Release);
        CanaryError::ConnectionLost {
            reason: format!("tcp flush: {e}"),
        }
    })?;
    Ok(())
}

/// Establish a TCP connection with a 5-second timeout and enable `TCP_NODELAY`.
pub(crate) async fn hsfz_connect(
    address: IpAddr,
    port: u16,
) -> Result<TcpStream, CanaryError> {
    let addr = (address, port);
    let stream = tokio::time::timeout(
        Duration::from_secs(5),
        TcpStream::connect(addr),
    )
    .await
    .map_err(|_| CanaryError::Timeout { timeout_ms: 5000 })?
    .map_err(|e| CanaryError::ConnectionLost {
        reason: format!("connect {addr:?}: {e}"),
    })?;
    if let Err(e) = stream.set_nodelay(true) {
        tracing::warn!("TCP_NODELAY set failed: {e}");
    }
    Ok(stream)
}
