//! Transport tracing wrapper.
//!
//! This is intentionally simple: it records request/response bytes to a file
//! so that early bring-up can be debugged without external sniffing tools.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use apex_common::CanaryError;
use bytes::Bytes;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

use crate::{AdapterInfo, Transport};

/// Append-only trace configuration.
#[derive(Debug, Clone)]
pub struct TraceConfig {
    /// File path to append trace lines to (e.g. `apex_trace.log`).
    pub path: PathBuf,
}

impl TraceConfig {
    /// Create a new trace configuration with the given log file path.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

/// A [`Transport`] wrapper that logs TX/RX bytes to a file.
///
/// Log format (one line per event):
/// - `{ts_ms} tx {hex} timeout_ms={timeout}`
/// - `{ts_ms} rx {hex}`
/// - `{ts_ms} err {message}`
pub struct TracedTransport<T: Transport> {
    inner: T,
    cfg: TraceConfig,
    file: Mutex<Option<tokio::fs::File>>,
}

impl<T: Transport> TracedTransport<T> {
    pub fn new(inner: T, cfg: TraceConfig) -> Self {
        Self {
            inner,
            cfg,
            file: Mutex::new(None),
        }
    }

    pub fn inner(&self) -> &T {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut T {
        &mut self.inner
    }

    fn now_ms() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_else(|_| Duration::from_secs(0))
            .as_millis()
    }

    fn hex_upper(bytes: &[u8]) -> String {
        use std::fmt::Write;
        let mut out = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            // Writing to a `String` can't fail.
            let _ = write!(&mut out, "{:02X}", b);
        }
        out
    }

    async fn log_line(&self, line: &str) -> Result<(), CanaryError> {
        let mut guard = self.file.lock().await;
        if guard.is_none() {
            let f = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.cfg.path)
                .await?;
            *guard = Some(f);
        }
        let Some(f) = guard.as_mut() else {
            return Ok(());
        };
        f.write_all(line.as_bytes()).await?;
        f.write_all(b"\n").await?;
        Ok(())
    }

    async fn log_tx(&self, bytes: &[u8], timeout: Duration) -> Result<(), CanaryError> {
        let ts = Self::now_ms();
        let hex = Self::hex_upper(bytes);
        self.log_line(&format!("{ts} tx {hex} timeout_ms={}", timeout.as_millis()))
            .await
    }

    async fn log_rx(&self, bytes: &[u8]) -> Result<(), CanaryError> {
        let ts = Self::now_ms();
        let hex = Self::hex_upper(bytes);
        self.log_line(&format!("{ts} rx {hex}")).await
    }

    async fn log_err(&self, message: &str) -> Result<(), CanaryError> {
        let ts = Self::now_ms();
        self.log_line(&format!("{ts} err {message}")).await
    }
}

impl<T: Transport> std::fmt::Debug for TracedTransport<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TracedTransport")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

impl<T: Transport> Transport for TracedTransport<T> {
    async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError> {
        self.inner.discover().await
    }

    async fn connect(&mut self) -> Result<(), CanaryError> {
        let res = self.inner.connect().await;
        match &res {
            Ok(()) => {
                if let Err(e) = self
                    .log_line(&format!("{} connect ok", Self::now_ms()))
                    .await
                {
                    tracing::warn!("trace log write failed: {e}");
                }
            }
            Err(e) => {
                if let Err(log_err) = self
                    .log_line(&format!("{} connect err {}", Self::now_ms(), e))
                    .await
                {
                    tracing::warn!("trace log write failed: {log_err}");
                }
            }
        }
        res
    }

    async fn disconnect(&mut self) -> Result<(), CanaryError> {
        let res = self.inner.disconnect().await;
        if let Err(e) = self
            .log_line(&format!("{} disconnect {}", Self::now_ms(), res.is_ok()))
            .await
        {
            tracing::warn!("trace log write failed: {e}");
        }

        // Flush/close the log file on disconnect.
        let mut guard = self.file.lock().await;
        if let Some(mut f) = guard.take() {
            if let Err(e) = f.flush().await {
                tracing::warn!("trace log flush failed on disconnect: {e}");
            }
        }

        res
    }

    fn is_connected(&self) -> bool {
        self.inner.is_connected()
    }

    async fn send_receive(&self, request: &Bytes, timeout: Duration) -> Result<Bytes, CanaryError> {
        if let Err(e) = self.log_tx(request.as_ref(), timeout).await {
            tracing::warn!("trace log write failed: {e}");
        }
        let res = self.inner.send_receive(request, timeout).await;
        match &res {
            Ok(resp) => {
                if let Err(e) = self.log_rx(resp.as_ref()).await {
                    tracing::warn!("trace log write failed: {e}");
                }
            }
            Err(e) => {
                if let Err(log_err) = self.log_err(&format!("send_receive: {e}")).await {
                    tracing::warn!("trace log write failed: {log_err}");
                }
            }
        }
        res
    }

    async fn send(&self, request: &Bytes) -> Result<(), CanaryError> {
        if let Err(e) = self
            .log_tx(request.as_ref(), Duration::from_millis(0))
            .await
        {
            tracing::warn!("trace log write failed: {e}");
        }
        let res = self.inner.send(request).await;
        if let Err(e) = &res {
            if let Err(log_err) = self.log_err(&format!("send: {e}")).await {
                tracing::warn!("trace log write failed: {log_err}");
            }
        }
        res
    }

    async fn receive(&self, timeout: Duration) -> Result<Bytes, CanaryError> {
        let res = self.inner.receive(timeout).await;
        match &res {
            Ok(resp) => {
                if let Err(e) = self.log_rx(resp.as_ref()).await {
                    tracing::warn!("trace log write failed: {e}");
                }
            }
            Err(e) => {
                if let Err(log_err) = self.log_err(&format!("receive: {e}")).await {
                    tracing::warn!("trace log write failed: {log_err}");
                }
            }
        }
        res
    }

    fn adapter_info(&self) -> Option<&AdapterInfo> {
        self.inner.adapter_info()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct DummyTransport;

    impl DummyTransport {
        fn new() -> Self {
            Self
        }
    }

    impl Transport for DummyTransport {
        async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError> {
            Ok(vec![])
        }

        async fn connect(&mut self) -> Result<(), CanaryError> {
            Ok(())
        }

        async fn disconnect(&mut self) -> Result<(), CanaryError> {
            Ok(())
        }

        fn is_connected(&self) -> bool {
            true
        }

        async fn send_receive(
            &self,
            request: &Bytes,
            _timeout: Duration,
        ) -> Result<Bytes, CanaryError> {
            // Echo back, but with a marker byte.
            let mut out = Vec::with_capacity(request.len() + 1);
            out.push(0xAA);
            out.extend_from_slice(request.as_ref());
            Ok(Bytes::from(out))
        }

        async fn send(&self, _request: &Bytes) -> Result<(), CanaryError> {
            Ok(())
        }

        fn adapter_info(&self) -> Option<&AdapterInfo> {
            None
        }
    }

    #[tokio::test]
    async fn traced_transport_records_tx_rx() {
        let path = std::env::temp_dir().join(format!(
            "apex_transport_trace_test_{}.log",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_else(|_| Duration::from_secs(0))
                .as_nanos()
        ));
        let cfg = TraceConfig::new(&path);
        let mut t = TracedTransport::new(DummyTransport::new(), cfg);
        t.connect().await.unwrap();

        let req = Bytes::from_static(b"\x10\x02");
        let resp = t
            .send_receive(&req, Duration::from_millis(50))
            .await
            .unwrap();
        assert_eq!(resp.as_ref(), b"\xAA\x10\x02");

        t.disconnect().await.unwrap();

        let log = tokio::fs::read_to_string(&path).await.unwrap();
        assert!(log.contains(" tx "), "log missing tx line: {log}");
        assert!(log.contains(" rx "), "log missing rx line: {log}");

        // Best-effort cleanup.
        if let Err(e) = tokio::fs::remove_file(&path).await {
            tracing::warn!("trace test temp file cleanup failed: {e}");
        }
    }
}
