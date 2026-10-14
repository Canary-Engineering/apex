//! # apex-uds
//!
//! UDS (Unified Diagnostic Services) protocol layer for BMW ECU communication.
//!
//! This crate implements the ISO 14229 UDS protocol on top of the
//! `apex-transport` abstraction. All higher crates (`apex-flash`,
//! `apex-backup`, `apex-metrics`) use this instead of sending raw bytes.
//!
//! ## Supported UDS services
//!
//! | Service ID | Name | Module |
//! |------------|------|--------|
//! | 0x10 | DiagnosticSessionControl | [`session`] |
//! | 0x11 | ECUReset | [`session`] |
//! | 0x22 | ReadDataByIdentifier | [`data`] |
//! | 0x27 | SecurityAccess | [`security_access`] |
//! | 0x2E | WriteDataByIdentifier | [`data`] |
//! | 0x34 | RequestDownload | [`transfer`] |
//! | 0x36 | TransferData | [`transfer`] |
//! | 0x37 | RequestTransferExit | [`transfer`] |
//! | 0x3E | TesterPresent | [`session`] |
//! | 0x14 | ClearDiagnosticInformation | [`dtc`] |
//! | 0x19 | ReadDTCInformation | [`dtc`] |
//! | 0x23 | ReadMemoryByAddress | [`memory`] |
//! | 0x2F | InputOutputControlByIdentifier | [`io_control`] |
//! | 0x31 | RoutineControl | [`routine`] |
//! | 0x3D | WriteMemoryByAddress | [`memory`] |

pub mod coding;
pub mod data;
pub mod dtc;
pub mod identify;
pub mod io_control;
pub mod keys;
pub mod kwp2000;
pub mod live_adjust;
pub mod memory;
pub mod routine;
pub mod security_access;
pub mod session;
pub mod transfer;

use std::time::Duration;

use apex_common::CanaryError;
use apex_transport::Transport;
use bytes::Bytes;

/// Default UDS response timeout.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// UDS Negative Response service ID.
const NRC_SERVICE_ID: u8 = 0x7F;

/// NRC 0x78 — Request correctly received, response pending.
const NRC_RESPONSE_PENDING: u8 = 0x78;

/// Maximum NRC 0x78 retries before giving up.
///
/// Each retry waits up to P2* (5 seconds), so 100 retries covers ~8 minutes
/// worst-case — enough for long ECU operations like flash erase.
const MAX_RESPONSE_PENDING_LOOPS: u32 = 100;

/// P2* extended timeout used when polling after NRC 0x78 (ISO 14229).
const P2_STAR_TIMEOUT: Duration = Duration::from_secs(5);

/// A UDS client bound to a [`Transport`] implementation.
///
/// Provides typed methods for each UDS service, handling request construction,
/// response parsing, negative response detection, and tester-present keepalive.
///
/// The client is generic over the transport type `T`, which must implement
/// [`Transport`]. This avoids dyn-compatibility issues with async traits.
///
/// # Example
///
/// ```rust,ignore
/// use apex_uds::UdsClient;
/// use apex_uds::session::DiagnosticSession;
///
/// // With any type that implements apex_transport::Transport:
/// let client = UdsClient::new(adapter);
/// ```
pub struct UdsClient<T: Transport> {
    transport: T,
    /// Current diagnostic session type.
    current_session: session::DiagnosticSession,
    /// Default timeout for UDS requests.
    timeout: Duration,
}

impl<T: Transport> UdsClient<T> {
    /// Create a new UDS client using the given transport.
    ///
    /// The client starts in the `DiagnosticSession::Default` session.
    /// Call [`enter_session`](Self::enter_session) to switch to extended
    /// or programming sessions as needed.
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            current_session: session::DiagnosticSession::Default,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// Set the default timeout for UDS requests.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// Get the current timeout used for UDS requests.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Get the current diagnostic session type.
    pub fn current_session(&self) -> session::DiagnosticSession {
        self.current_session
    }

    /// Send a raw UDS request and parse the response.
    ///
    /// Handles negative response detection (NRC 0x7F) and converts them
    /// into [`CanaryError::UdsNegativeResponse`].
    ///
    /// NRC 0x78 (ResponsePending) is handled transparently: if the
    /// transport does not consume 0x78 internally, the UDS client will
    /// poll `transport.receive()` until the ECU sends the real response
    /// or retries are exhausted.
    ///
    /// # Parameters
    ///
    /// - `request`: Raw UDS request bytes (service ID + data).
    ///
    /// # Returns
    ///
    /// The raw positive response bytes, or an error.
    pub async fn send_request(&self, request: &[u8]) -> Result<Bytes, CanaryError> {
        let request_bytes = Bytes::copy_from_slice(request);
        let mut response: Bytes = self
            .transport
            .send_receive(&request_bytes, self.timeout)
            .await?;

        // Handle NRC 0x78 (ResponsePending): the ECU accepted the request
        // but needs more processing time. Poll transport.receive() for
        // the real response, transparently to the caller.
        //
        // Most adapters (WiFi, ENET, FTDI) already handle 0x78 internally,
        // so this path is a safety net for transports that don't.
        if response.len() >= 3
            && response[0] == NRC_SERVICE_ID
            && response[2] == NRC_RESPONSE_PENDING
        {
            return self.poll_pending_response(response[1]).await;
        }

        // Handle NRC 0x21 (BusyRepeatRequest) — retry with short delay
        if response.len() >= 3 && response[0] == NRC_SERVICE_ID && response[2] == 0x21 {
            for _ in 0..3 {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                response = self
                    .transport
                    .send_receive(&request_bytes, self.timeout)
                    .await?;
                if !(response.len() >= 3 && response[0] == NRC_SERVICE_ID && response[2] == 0x21) {
                    break;
                }
            }
        }

        if response.len() >= 3
            && response[0] == NRC_SERVICE_ID
            && response[2] == NRC_RESPONSE_PENDING
        {
            return self.poll_pending_response(response[1]).await;
        }

        // Check for negative response (0x7F <service> <NRC>)
        if response.len() >= 3 && response[0] == NRC_SERVICE_ID {
            let service = response[1];
            let nrc = response[2];
            let description = describe_nrc(nrc);
            return Err(CanaryError::UdsNegativeResponse {
                service,
                nrc,
                description,
            });
        }

        Ok(response)
    }

    /// Poll the transport for the real response after NRC 0x78.
    ///
    /// The ECU has acknowledged the request but is still processing.
    /// We call `transport.receive()` repeatedly until we get the real
    /// response, another NRC (error), or exhaust retries.
    ///
    /// If the transport does not support standalone `receive()`, we
    /// fall back to surfacing 0x78 as a normal NRC error.
    async fn poll_pending_response(&self, service: u8) -> Result<Bytes, CanaryError> {
        for _ in 0..MAX_RESPONSE_PENDING_LOOPS {
            match self.transport.receive(P2_STAR_TIMEOUT).await {
                Ok(resp) => {
                    // Another 0x78 — ECU still processing, loop again.
                    if resp.len() >= 3
                        && resp[0] == NRC_SERVICE_ID
                        && resp[2] == NRC_RESPONSE_PENDING
                    {
                        continue;
                    }
                    // Real negative response — surface the error.
                    if resp.len() >= 3 && resp[0] == NRC_SERVICE_ID {
                        return Err(CanaryError::UdsNegativeResponse {
                            service: resp[1],
                            nrc: resp[2],
                            description: describe_nrc(resp[2]),
                        });
                    }
                    // Positive response.
                    return Ok(resp);
                }
                Err(CanaryError::Internal(_)) => {
                    // transport.receive() not supported — the adapter should
                    // have handled NRC 0x78 internally but didn't. Surface
                    // the 0x78 as an error so the caller knows.
                    return Err(CanaryError::UdsNegativeResponse {
                        service,
                        nrc: NRC_RESPONSE_PENDING,
                        description: describe_nrc(NRC_RESPONSE_PENDING),
                    });
                }
                Err(e) => return Err(e),
            }
        }

        // Exhausted retries — likely a stuck ECU.
        Err(CanaryError::Timeout {
            timeout_ms: MAX_RESPONSE_PENDING_LOOPS as u64 * P2_STAR_TIMEOUT.as_millis() as u64,
        })
    }

    /// Enter a diagnostic session (e.g. Programming for flash).
    pub async fn enter_session(
        &mut self,
        session: session::DiagnosticSession,
    ) -> Result<(), CanaryError> {
        let req = [
            session::UDS_DIAGNOSTIC_SESSION_CONTROL,
            session.sub_function(),
        ];
        let resp = self.send_request(&req).await?;
        if resp.len() < 2 || resp[0] != 0x50 {
            return Err(CanaryError::Internal(format!(
                "unexpected DiagnosticSessionControl response: expected SID 0x50, got {:02X?}",
                resp.get(0)
            )));
        }
        if resp.len() >= 2 && resp[1] != session.sub_function() {
            return Err(CanaryError::Internal(format!(
                "ECU entered session 0x{:02X} instead of requested 0x{:02X}",
                resp[1],
                session.sub_function()
            )));
        }
        self.current_session = session;
        Ok(())
    }

    /// Perform UDS Security Access (0x27) using the given key derivation.
    pub async fn security_access(
        &self,
        level: security_access::SecurityLevel,
        key_derivation: &dyn security_access::KeyDerivation,
    ) -> Result<(), CanaryError> {
        let seed_sub = level.request_seed_sub();
        let key_sub = level.send_key_sub();
        let mut req = vec![0x27u8, seed_sub];
        if let Some(payload) = key_derivation.request_seed_payload() {
            req.extend(payload);
        }
        let resp = self.send_request(&req).await?;
        // ISO 14229: positive response SID = request SID + 0x40 = 0x67.
        if resp.len() < 2 {
            return Err(CanaryError::Internal(
                "security access response too short".into(),
            ));
        }
        if resp[0] != 0x67 {
            return Err(CanaryError::Internal(format!(
                "unexpected security access response SID: expected 0x67, got 0x{:02X}",
                resp[0]
            )));
        }
        if resp.len() >= 2 && resp[1] != seed_sub {
            return Err(CanaryError::Internal(format!(
                "SecurityAccess seed sub-function mismatch: expected 0x{:02X}, got 0x{:02X}",
                seed_sub, resp[1]
            )));
        }
        let seed_len = key_derivation.algorithm().seed_length();
        if resp.len() < 2 + seed_len {
            return Err(CanaryError::Internal("seed length mismatch".into()));
        }
        let seed = &resp[2..2 + seed_len];
        if seed.iter().all(|&b| b == 0) {
            tracing::info!("Security access: ECU returned zero seed (already unlocked)");
            return Ok(());
        }
        let key = key_derivation.derive_key(seed)?;
        let mut req_key = vec![0x27, key_sub];
        req_key.extend(&key);
        let key_resp = self.send_request(&req_key).await?;
        if key_resp.is_empty() || key_resp[0] != 0x67 {
            return Err(CanaryError::Internal(format!(
                "unexpected SecurityAccess key response: expected SID 0x67, got {:02X?}",
                key_resp.get(0)
            )));
        }
        if key_resp.len() >= 2 && key_resp[1] != key_sub {
            return Err(CanaryError::Internal(format!(
                "SecurityAccess key sub-function mismatch: expected 0x{:02X}, got 0x{:02X}",
                key_sub, key_resp[1]
            )));
        }
        Ok(())
    }

    /// Perform SecurityAccess (0x27) against an ECU assumed to be **already
    /// unlocked**, without computing or sending a key.
    ///
    /// This is for ECUs whose bootloader already grants access without the
    /// manufacturer's secret seed/key material — e.g. early MG1 bootloaders
    /// that do not enforce RSA, and MG1 ECUs already unlocked by bench
    /// (FEMTO) or OBD tooling (MHD Unlocker). Such ECUs answer `RequestSeed`
    /// with an all-zero seed (or no seed), which means "already unlocked".
    ///
    /// It sends only `RequestSeed` (optionally with a tester-id `payload`,
    /// required at supplier level) and:
    ///
    /// - returns `Ok(())` if the ECU reports an open state (zero/absent seed);
    /// - returns an error if the ECU returns a **non-zero** seed, because that
    ///   means the ECU is still locked and apex cannot open it without either
    ///   a supplier key (see [`security_access`](Self::security_access)) or an
    ///   external unlock. apex does not implement bootloader unlock bypasses.
    ///
    /// This never sends a derived key, so it cannot lock out an ECU with a
    /// wrong-key attempt.
    pub async fn security_access_assume_unlocked(
        &self,
        level: security_access::SecurityLevel,
        payload: Option<&[u8]>,
    ) -> Result<(), CanaryError> {
        let seed_sub = level.request_seed_sub();
        let mut req = vec![0x27u8, seed_sub];
        if let Some(p) = payload {
            req.extend_from_slice(p);
        }
        let resp = self.send_request(&req).await?;
        if resp.len() < 2 || resp[0] != 0x67 {
            return Err(CanaryError::Internal(format!(
                "unexpected SecurityAccess seed response: expected SID 0x67, got {:02X?}",
                resp.first()
            )));
        }
        if resp[1] != seed_sub {
            return Err(CanaryError::Internal(format!(
                "SecurityAccess seed sub-function mismatch: expected 0x{:02X}, got 0x{:02X}",
                seed_sub, resp[1]
            )));
        }
        // Seed is everything after [SID, sub]. No seed, or an all-zero seed,
        // means the ECU is already unlocked.
        let seed = &resp[2..];
        if seed.is_empty() || seed.iter().all(|&b| b == 0) {
            tracing::info!("SecurityAccess (assume-unlocked): ECU reports open (zero seed)");
            return Ok(());
        }
        Err(CanaryError::Internal(format!(
            "ECU returned a non-zero security-access seed ({} bytes): it is locked. \
             Already-unlocked ECUs (early bootloader, FEMTO/bench, or MHD-unlocked) \
             return a zero seed. apex does not perform bootloader unlock bypasses; \
             to flash a locked ECU, unlock it externally first, or supply a supplier \
             key table (APEX_MG1_L3_KEY_TABLE_PATH) if you legitimately hold one.",
            seed.len()
        )))
    }

    /// Read-only probe: send SecurityAccess `RequestSeed` (0x27 `<seed_sub>`)
    /// with an optional tester-id `payload` and return the raw seed bytes.
    ///
    /// This **only** reads — it never derives or sends a key, never changes a
    /// session beyond what the caller set up, and never writes to the ECU. It
    /// is safe to run on any ECU to inspect its lock state before a flash: an
    /// all-zero seed means the ECU is already unlocked (no key needed), a
    /// non-zero seed means it is locked.
    pub async fn request_security_seed(
        &self,
        level: security_access::SecurityLevel,
        payload: Option<&[u8]>,
    ) -> Result<Bytes, CanaryError> {
        let seed_sub = level.request_seed_sub();
        let mut req = vec![0x27u8, seed_sub];
        if let Some(p) = payload {
            req.extend_from_slice(p);
        }
        let resp = self.send_request(&req).await?;
        if resp.len() < 2 || resp[0] != 0x67 {
            return Err(CanaryError::Internal(format!(
                "unexpected SecurityAccess seed response: expected SID 0x67, got {:02X?}",
                resp.first()
            )));
        }
        if resp[1] != seed_sub {
            return Err(CanaryError::Internal(format!(
                "SecurityAccess seed sub-function mismatch: expected 0x{:02X}, got 0x{:02X}",
                seed_sub, resp[1]
            )));
        }
        Ok(resp.slice(2..))
    }

    /// Request download (write): prepare ECU to receive data at address.
    pub async fn request_download(
        &self,
        address: u32,
        size: u32,
        data_format: u8,
    ) -> Result<usize, CanaryError> {
        // UDS RequestDownload format (ISO 14229-1):
        // [0x34] [DataFormatIdentifier] [AddressAndLengthFormatIdentifier] [address...] [size...]
        //
        // DataFormatIdentifier: 0x00 = no compression, no encryption (typical for BMW bootloaders)
        // AddressAndLengthFormatIdentifier: 0x44 = 4-byte address, 4-byte size
        let req: Vec<u8> = vec![
            transfer::REQUEST_DOWNLOAD,
            data_format,
            0x44,
            (address >> 24) as u8,
            (address >> 16) as u8,
            (address >> 8) as u8,
            address as u8,
            (size >> 24) as u8,
            (size >> 16) as u8,
            (size >> 8) as u8,
            size as u8,
        ];
        let resp = self.send_request(&req).await?;
        let max_block_len = parse_transfer_max_block_len(&resp, 0x74)?;
        // maxNumberOfBlockLength applies to TransferData; account for SID + block counter.
        if max_block_len <= 2 {
            return Err(CanaryError::Internal(format!(
                "ECU reported too-small maxNumberOfBlockLength: {max_block_len}"
            )));
        }
        Ok(max_block_len.saturating_sub(2))
    }

    /// Request upload (read): prepare ECU to send data from address.
    pub async fn request_upload(&self, address: u32, size: u32) -> Result<usize, CanaryError> {
        // UDS RequestUpload format mirrors RequestDownload:
        // [0x35] [DataFormatIdentifier] [AddressAndLengthFormatIdentifier] [address...] [size...]
        // For our use-cases, data format is always 0x00 (raw/uncompressed).
        let req: Vec<u8> = vec![
            transfer::REQUEST_UPLOAD,
            0x00,
            0x44,
            (address >> 24) as u8,
            (address >> 16) as u8,
            (address >> 8) as u8,
            address as u8,
            (size >> 24) as u8,
            (size >> 16) as u8,
            (size >> 8) as u8,
            size as u8,
        ];
        let resp = self.send_request(&req).await?;
        let max_block_len = parse_transfer_max_block_len(&resp, 0x75)?;
        if max_block_len <= 2 {
            return Err(CanaryError::Internal(format!(
                "ECU reported too-small maxNumberOfBlockLength: {max_block_len}"
            )));
        }
        Ok(max_block_len.saturating_sub(2))
    }

    /// Transfer one block of data (write). Block counter is 1-based.
    pub async fn transfer_data_write(
        &self,
        block_counter: u8,
        data: &[u8],
    ) -> Result<(), CanaryError> {
        let mut req = vec![transfer::TRANSFER_DATA, block_counter];
        req.extend(data);
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x76 {
            return Err(CanaryError::Internal(format!(
                "unexpected TransferData response: expected SID 0x76, got {:02X?}",
                resp.get(0)
            )));
        }
        if resp.len() >= 2 && resp[1] != block_counter {
            return Err(CanaryError::Internal(format!(
                "TransferData block counter mismatch: sent 0x{:02X}, got 0x{:02X}",
                block_counter, resp[1]
            )));
        }
        Ok(())
    }

    /// Transfer one block of data (read). Returns the data payload from response.
    pub async fn transfer_data_read(&self, block_counter: u8) -> Result<Bytes, CanaryError> {
        let req = [transfer::TRANSFER_DATA, block_counter];
        let resp = self.send_request(&req).await?;
        // ISO 14229: positive response SID = 0x36 + 0x40 = 0x76.
        if resp.len() < 2 {
            return Err(CanaryError::Internal(
                "transfer data response too short".into(),
            ));
        }
        if resp[0] != 0x76 {
            return Err(CanaryError::Internal(format!(
                "unexpected TransferData response SID: expected 0x76, got 0x{:02X}",
                resp[0]
            )));
        }
        if resp.len() >= 2 && resp[1] != block_counter {
            return Err(CanaryError::Internal(format!(
                "TransferData read block counter mismatch: sent 0x{:02X}, got 0x{:02X}",
                block_counter, resp[1]
            )));
        }
        Ok(resp.slice(2..))
    }

    /// Request transfer exit to end download/upload.
    pub async fn request_transfer_exit(&self) -> Result<(), CanaryError> {
        let req = [transfer::REQUEST_TRANSFER_EXIT];
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x77 {
            return Err(CanaryError::Internal(format!(
                "unexpected RequestTransferExit response: expected SID 0x77, got {:02X?}",
                resp.get(0)
            )));
        }
        Ok(())
    }

    /// Start a UDS routine (0x31 0x01). Used e.g. for runtime map switching.
    /// `routine_id` is ROM-specific (see [`routine::ROUTINE_ID_SET_ACTIVE_MAP`] as placeholder).
    /// `params` are routine-specific (e.g. one byte = active map slot index).
    pub async fn start_routine(
        &self,
        routine_id: u16,
        params: &[u8],
    ) -> Result<Bytes, CanaryError> {
        let mut req = vec![routine::ROUTINE_CONTROL, routine::START_ROUTINE];
        req.push((routine_id >> 8) as u8);
        req.push(routine_id as u8);
        req.extend(params);
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x71 {
            return Err(CanaryError::Internal(format!(
                "unexpected RoutineControl response: expected SID 0x71, got {:02X?}",
                resp.get(0)
            )));
        }
        Ok(resp)
    }

    /// Read data by identifier (0x22). Returns the raw response payload after the DID echo.
    pub async fn read_data_by_identifier(&self, did: u16) -> Result<Bytes, CanaryError> {
        let req = [data::READ_DATA_BY_ID, (did >> 8) as u8, did as u8];
        let resp = self.send_request(&req).await?;
        // ISO 14229: positive response SID = 0x22 + 0x40 = 0x62.
        // Format: [0x62] [DID hi] [DID lo] [data...]
        if resp.len() < 3 {
            return Err(CanaryError::Internal(
                "readDataByIdentifier response too short".into(),
            ));
        }
        if resp[0] != 0x62 {
            return Err(CanaryError::Internal(format!(
                "unexpected ReadDataByIdentifier response SID: expected 0x62, got 0x{:02X}",
                resp[0]
            )));
        }
        if resp.len() >= 3 {
            let echoed_did = ((resp[1] as u16) << 8) | (resp[2] as u16);
            if echoed_did != did {
                return Err(CanaryError::Internal(format!(
                    "ReadDataByIdentifier DID mismatch: requested 0x{:04X}, got 0x{:04X}",
                    did, echoed_did
                )));
            }
        }
        Ok(resp.slice(3..))
    }

    /// Query the ECU's memory segmentation table (DID 0x2501).
    ///
    /// Returns the raw bytes of the ECU's reported memory layout. The format
    /// is ECU-specific, but typically contains a list of memory blocks with
    /// start address, size, and erase/program granularity.
    ///
    /// This can be used to verify hardcoded memory maps at runtime before
    /// performing destructive flash operations. If the ECU does not support
    /// this DID, it will return a UDS negative response (typically NRC 0x31
    /// "request out of range").
    pub async fn query_memory_segmentation(&self) -> Result<Bytes, CanaryError> {
        self.read_data_by_identifier(apex_common::ecu_type::dids::MEMORY_SEGMENTATION_TABLE)
            .await
    }

    /// Write data by identifier (0x2E).
    pub async fn write_data_by_identifier(&self, did: u16, data: &[u8]) -> Result<(), CanaryError> {
        let mut req = vec![data::WRITE_DATA_BY_ID, (did >> 8) as u8, did as u8];
        req.extend(data);
        let resp = self.send_request(&req).await?;
        // ISO 14229: positive response SID = 0x2E + 0x40 = 0x6E.
        if resp.is_empty() {
            return Err(CanaryError::Internal(
                "empty WriteDataByIdentifier response".into(),
            ));
        }
        if resp[0] != 0x6E {
            return Err(CanaryError::Internal(format!(
                "unexpected WriteDataByIdentifier response SID: expected 0x6E, got 0x{:02X}",
                resp[0]
            )));
        }
        Ok(())
    }

    /// Read DTC information (0x19). Returns raw response (service echo + sub-function echo + data).
    pub async fn read_dtc_information(
        &self,
        report_type: dtc::DtcReportType,
        status_mask: u8,
    ) -> Result<Bytes, CanaryError> {
        let req = [dtc::READ_DTC_INFO, report_type.sub_function(), status_mask];
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x59 {
            return Err(CanaryError::Internal(format!(
                "unexpected ReadDTCInformation response: expected SID 0x59, got {:02X?}",
                resp.get(0)
            )));
        }
        Ok(resp)
    }

    /// Clear diagnostic information (0x14). Use group 0xFFFFFF to clear all DTCs.
    pub async fn clear_diagnostic_information(&self, group_of_dtc: u32) -> Result<(), CanaryError> {
        if group_of_dtc > 0xFF_FFFF {
            return Err(CanaryError::Internal(format!(
                "DTC group 0x{:08X} exceeds 24-bit range",
                group_of_dtc
            )));
        }
        let req = [
            dtc::CLEAR_DTC,
            (group_of_dtc >> 16) as u8,
            (group_of_dtc >> 8) as u8,
            group_of_dtc as u8,
        ];
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x54 {
            return Err(CanaryError::Internal(format!(
                "unexpected ClearDiagnosticInformation response: expected SID 0x54, got {:02X?}",
                resp.get(0)
            )));
        }
        Ok(())
    }

    /// Reset the ECU (service 0x11).
    ///
    /// Used after a successful flash to apply the new calibration.
    /// The ECU will restart and the diagnostic session will be lost.
    ///
    /// **Warning:** After a hard reset, the transport connection may be lost.
    /// The caller should handle reconnection if needed.
    pub async fn ecu_reset(&mut self, reset_type: session::ResetType) -> Result<(), CanaryError> {
        let req = [0x11u8, reset_type.sub_function()];
        match self.send_request(&req).await {
            Ok(_) => {
                self.current_session = session::DiagnosticSession::Default;
                Ok(())
            }
            Err(CanaryError::Timeout { .. }) => {
                self.current_session = session::DiagnosticSession::Default;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Send TesterPresent (0x3E) to keep the diagnostic session alive.
    ///
    /// Must be sent periodically (typically every 2-3 seconds) during
    /// extended operations to prevent the ECU from timing out and
    /// returning to the default session.
    pub async fn tester_present(&self) -> Result<(), CanaryError> {
        // 0x3E 0x00 = TesterPresent, suppressPositiveResponse = false
        let req = [0x3Eu8, 0x00];
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x7E {
            return Err(CanaryError::Internal(format!(
                "unexpected TesterPresent response: expected SID 0x7E, got {:02X?}",
                resp.get(0)
            )));
        }
        Ok(())
    }

    /// Send TesterPresent with positive response suppressed.
    ///
    /// Same as [`tester_present`](Self::tester_present) but the ECU won't
    /// send a positive response. Useful for reducing bus traffic during
    /// continuous keepalive.
    ///
    /// Transport errors are propagated to the caller.
    pub async fn tester_present_silent(&self) -> Result<(), CanaryError> {
        // 0x3E 0x80 = TesterPresent, suppressPositiveResponse = true
        let req = [0x3Eu8, 0x80];
        self.transport.send(&Bytes::copy_from_slice(&req)).await
    }

    /// Switch the active map slot via UDS RoutineControl (0x31).
    ///
    /// **Alternative approach** — see also [`write_active_map_slot`] which uses
    /// WriteMemoryByAddress (0x3D). The correct method depends on the ECU's
    /// `MapSwitchMethod` (from [`apex_common::multimap_capability`]). Callers
    /// should use [`switch_map`] which dispatches automatically.
    pub async fn switch_active_map(&self, slot: u8) -> Result<(), CanaryError> {
        if slot == 0 {
            return Err(CanaryError::Internal(
                "map slot must be 1-based (1, 2, 3, ...)".into(),
            ));
        }
        self.start_routine(routine::ROUTINE_ID_SET_ACTIVE_MAP, &[slot])
            .await?;
        Ok(())
    }

    // ── Memory access (0x23 / 0x3D) ─────────────────────────────────────

    /// Read bytes from an ECU RAM address via ReadMemoryByAddress (0x23).
    ///
    /// Returns the raw bytes read from the specified address. The ECU must
    /// be in an extended or programming session with appropriate security
    /// access for this to succeed.
    ///
    /// # Arguments
    ///
    /// * `address` — 4-byte RAM address to read from.
    /// * `size` — number of bytes to read (1–255).
    pub async fn read_memory(&self, address: u32, size: u8) -> Result<Bytes, CanaryError> {
        if size == 0 {
            return Err(CanaryError::Internal(
                "ReadMemoryByAddress: size must be >= 1".into(),
            ));
        }
        if memory::is_placeholder_address(address) {
            return Err(CanaryError::Internal(
                "refusing to read from placeholder address 0xFFFFFFFF — real RAM address not yet discovered via RE".into(),
            ));
        }
        let req = memory::build_read_memory_request(address, size);
        let resp = self.send_request(&req).await?;
        if resp.len() < 2 {
            return Err(CanaryError::Internal(
                "ReadMemoryByAddress response too short".into(),
            ));
        }
        if resp[0] != 0x63 {
            return Err(CanaryError::Internal(format!(
                "unexpected ReadMemoryByAddress response SID: expected 0x63, got 0x{:02X}",
                resp[0]
            )));
        }
        let data = resp.slice(1..);
        if data.len() != size as usize {
            return Err(CanaryError::Internal(format!(
                "ReadMemoryByAddress returned {} bytes, expected {}",
                data.len(),
                size
            )));
        }
        Ok(data)
    }

    /// Write bytes to an ECU RAM address via WriteMemoryByAddress (0x3D).
    ///
    /// The ECU must be in an extended or programming session with appropriate
    /// security access for this to succeed. **Use with extreme caution** —
    /// writing to incorrect addresses can brick the ECU.
    ///
    /// # Arguments
    ///
    /// * `address` — 4-byte RAM address to write to.
    /// * `data` — bytes to write (1–255 bytes).
    pub async fn write_memory(&self, address: u32, data: &[u8]) -> Result<(), CanaryError> {
        if memory::is_placeholder_address(address) {
            return Err(CanaryError::Internal(
                "refusing to write to placeholder address 0xFFFFFFFF — real RAM address not yet discovered via RE".into(),
            ));
        }
        let req = memory::build_write_memory_request(address, data)
            .map_err(|e| CanaryError::Internal(e.into()))?;
        let resp = self.send_request(&req).await?;
        if resp.len() < 2 {
            return Err(CanaryError::Internal(
                "WriteMemoryByAddress response too short to validate".into(),
            ));
        }
        if resp[0] != 0x7D {
            return Err(CanaryError::Internal(format!(
                "unexpected WriteMemoryByAddress response SID: expected 0x7D, got 0x{:02X}",
                resp[0]
            )));
        }
        if resp.len() >= 6 {
            let echoed_addr = u32::from_be_bytes([resp[2], resp[3], resp[4], resp[5]]);
            if echoed_addr != address {
                return Err(CanaryError::Internal(format!(
                    "WriteMemoryByAddress address mismatch: sent 0x{:08X}, echoed 0x{:08X}",
                    address, echoed_addr
                )));
            }
        }
        Ok(())
    }

    /// Switch the active map slot via WriteMemoryByAddress (0x3D).
    ///
    /// Writes a 0-based slot index to [`memory::RAM_ACTIVE_MAP_SLOT`].
    /// The `slot` parameter is 1-based (matching [`MapSlot`] convention);
    /// it is converted to 0-based before writing.
    ///
    /// **Alternative approach** — see also [`switch_active_map`] which uses
    /// RoutineControl (0x31). Callers should use [`switch_map`] which
    /// dispatches automatically.
    ///
    /// **Placeholder** — the RAM address is `0xFFFFFFFF` and must be replaced
    /// with the real ROM-specific address from reverse engineering.
    pub async fn write_active_map_slot(&self, slot: u8) -> Result<(), CanaryError> {
        if slot == 0 {
            return Err(CanaryError::Internal(
                "map slot must be 1-based (1, 2, 3, ...)".into(),
            ));
        }
        self.write_memory(memory::RAM_ACTIVE_MAP_SLOT, &[slot.saturating_sub(1)])
            .await
    }

    /// Switch the active map via the appropriate UDS mechanism.
    ///
    /// Dispatches to either RoutineControl (0x31) or WriteMemoryByAddress (0x3D)
    /// based on the engine family's [`MapSwitchMethod`].
    ///
    /// `slot` is 1-based (Map 1, Map 2, etc.).
    pub async fn switch_map(
        &self,
        slot: u8,
        engine_family: apex_common::EngineFamily,
    ) -> Result<(), CanaryError> {
        let cap = apex_common::multimap_capability(engine_family);
        match cap.switch_method {
            apex_common::MapSwitchMethod::UdsRoutine => self.switch_active_map(slot).await,
            apex_common::MapSwitchMethod::CalibrationOffset => {
                self.write_active_map_slot(slot).await
            }
            apex_common::MapSwitchMethod::Unknown => Err(CanaryError::Internal(format!(
                "map switch method not determined for engine family {engine_family}"
            ))),
        }
    }

    /// Read the current active map slot via ReadMemoryByAddress (0x23).
    ///
    /// **Placeholder** — the RAM address is `0xFFFFFFFF` and must be replaced
    /// with the real ROM-specific address from reverse engineering.
    pub async fn read_active_map_slot(&self) -> Result<u8, CanaryError> {
        let data = self.read_memory(memory::RAM_ACTIVE_MAP_SLOT, 1).await?;
        Ok(data.first().copied().unwrap_or(0))
    }

    /// Set exhaust flap override mode via WriteMemoryByAddress (0x3D).
    ///
    /// **Placeholder** — the RAM address is `0xFFFFFFFF` and must be replaced
    /// with the real ROM-specific address from reverse engineering.
    pub async fn write_exhaust_flap_mode(
        &self,
        mode: apex_common::ExhaustFlapMode,
    ) -> Result<(), CanaryError> {
        let byte = apex_common::exhaust_flap_to_selection(mode);
        self.write_memory(memory::RAM_EXHAUST_FLAP_MODE, &[byte])
            .await
    }

    /// Read current ethanol content from ECU RAM.
    ///
    /// **Placeholder** — the RAM address is `0xFFFFFFFF` and must be replaced
    /// with the real ROM-specific address from reverse engineering.
    pub async fn read_ethanol_content(&self) -> Result<u8, CanaryError> {
        let data = self.read_memory(memory::RAM_ETHANOL_CONTENT, 1).await?;
        Ok(data.first().copied().unwrap_or(0))
    }

    // ── Diagnostic reads ──────────────────────────────────────────────────

    /// Read battery voltage from the ECU.
    ///
    /// Reads BMW DID 0xDD5C. The response is 2 bytes big-endian;
    /// the raw value is multiplied by 0.1 to produce volts (e.g. 124 → 12.4 V).
    pub async fn read_battery_voltage(&self) -> Result<f32, CanaryError> {
        let payload = self
            .read_data_by_identifier(data::DID_BATTERY_VOLTAGE)
            .await?;
        if payload.len() < 2 {
            return Err(CanaryError::Internal(
                "battery voltage response too short (need 2 bytes)".into(),
            ));
        }
        let raw = u16::from_be_bytes([payload[0], payload[1]]);
        Ok(raw as f32 * 0.1)
    }

    /// Read the ECU's flash/programming counter.
    ///
    /// Reads BMW DID 0x2504. Returns the number of times the ECU has
    /// been reprogrammed (2 bytes big-endian).
    pub async fn read_flash_counter(&self) -> Result<u16, CanaryError> {
        let payload = self
            .read_data_by_identifier(data::DID_PROGRAMMING_COUNTER)
            .await?;
        if payload.len() < 2 {
            return Err(CanaryError::Internal(
                "programming counter response too short (need 2 bytes)".into(),
            ));
        }
        Ok(u16::from_be_bytes([payload[0], payload[1]]))
    }

    /// Read OBD-II readiness monitor status.
    ///
    /// Reads BMW DID 0xF40B and returns the raw readiness bytes for the
    /// application layer to decode into individual monitor statuses.
    pub async fn read_obd_readiness(&self) -> Result<Bytes, CanaryError> {
        self.read_data_by_identifier(data::DID_OBD_READINESS).await
    }

    // ── IO Control (0x2F) ─────────────────────────────────────────────────

    /// Send an InputOutputControlByIdentifier (0x2F) request.
    ///
    /// Generic low-level method. Prefer the typed wrappers when available.
    pub async fn io_control(
        &self,
        did: u16,
        control_option: u8,
        data: &[u8],
    ) -> Result<Bytes, CanaryError> {
        let req = io_control::build_io_control_request(did, control_option, data);
        self.send_request(&req).await
    }

    /// Return control of an actuator back to the ECU (undo IO override).
    pub async fn io_return_control(&self, did: u16) -> Result<(), CanaryError> {
        let req = io_control::build_return_control_request(did);
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x6F {
            return Err(CanaryError::Internal(format!(
                "unexpected InputOutputControlByIdentifier response: expected SID 0x6F, got {:02X?}",
                resp.get(0)
            )));
        }
        Ok(())
    }

    // ── Coding ────────────────────────────────────────────────────────────

    /// Read ECU coding data.
    ///
    /// Returns the raw coding bytes from the coding DID.
    /// Returns `CodingData { present: false, .. }` if no coding data exists.
    pub async fn read_coding(&self) -> Result<coding::CodingData, CanaryError> {
        match self.read_data_by_identifier(coding::CODING_DATA_DID).await {
            Ok(data) => Ok(coding::CodingData {
                raw: data.to_vec(),
                present: true,
            }),
            Err(CanaryError::UdsNegativeResponse { nrc: 0x31, .. }) => {
                // Request out of range = no coding data
                Ok(coding::CodingData {
                    raw: Vec::new(),
                    present: false,
                })
            }
            Err(e) => Err(e),
        }
    }

    /// Write ECU coding data.
    ///
    /// Writes the provided coding bytes to the ECU's coding DID.
    /// The ECU must be in an extended or programming session.
    pub async fn write_coding(&self, data: &[u8]) -> Result<coding::CodingStatus, CanaryError> {
        if data.is_empty() {
            return Ok(coding::CodingStatus::NoData);
        }
        self.write_data_by_identifier(coding::CODING_DATA_DID, data)
            .await?;
        Ok(coding::CodingStatus::Success)
    }

    /// Stop a running UDS routine (0x31 0x02).
    pub async fn stop_routine(&self, routine_id: u16) -> Result<Bytes, CanaryError> {
        let req = vec![
            routine::ROUTINE_CONTROL,
            routine::STOP_ROUTINE,
            (routine_id >> 8) as u8,
            routine_id as u8,
        ];
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x71 {
            return Err(CanaryError::Internal(format!(
                "unexpected RoutineControl response: expected SID 0x71, got {:02X?}",
                resp.get(0)
            )));
        }
        Ok(resp)
    }

    /// Request routine results (0x31 0x03).
    pub async fn request_routine_results(&self, routine_id: u16) -> Result<Bytes, CanaryError> {
        let req = vec![
            routine::ROUTINE_CONTROL,
            0x03u8, // RequestRoutineResults
            (routine_id >> 8) as u8,
            routine_id as u8,
        ];
        let resp = self.send_request(&req).await?;
        if resp.is_empty() || resp[0] != 0x71 {
            return Err(CanaryError::Internal(format!(
                "unexpected RoutineControl response: expected SID 0x71, got {:02X?}",
                resp.get(0)
            )));
        }
        Ok(resp)
    }

    /// Get a reference to the underlying transport.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Get a mutable reference to the underlying transport.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Consume the client and return the underlying transport.
    pub fn into_transport(self) -> T {
        self.transport
    }
}

fn parse_transfer_max_block_len(
    resp: &[u8],
    expected_positive_sid: u8,
) -> Result<usize, CanaryError> {
    // ISO 14229-1 positive response:
    // - RequestDownload: 0x74 [LengthFormatIdentifier] [maxNumberOfBlockLength...]
    // - RequestUpload:   0x75 [LengthFormatIdentifier] [maxNumberOfBlockLength...]
    //
    // LengthFormatIdentifier typically encodes the byte length of maxNumberOfBlockLength
    // in its high nibble (e.g. 0x20 => 2 bytes, then 0x0F 0x02).
    if resp.len() < 3 {
        return Err(CanaryError::Internal(
            "transfer response too short to contain max block length".into(),
        ));
    }
    if resp[0] != expected_positive_sid {
        return Err(CanaryError::Internal(format!(
            "unexpected transfer response SID: expected 0x{expected_positive_sid:02X}, got 0x{:02X}",
            resp[0]
        )));
    }
    let lfi = resp[1];
    let len_hi = (lfi >> 4) as usize;
    let len_lo = (lfi & 0x0F) as usize;
    let len_bytes = if len_hi != 0 { len_hi } else { len_lo };
    if len_bytes > std::mem::size_of::<usize>() {
        return Err(CanaryError::Internal(format!(
            "maxNumberOfBlockLength field too large: {} bytes exceeds platform usize",
            len_bytes
        )));
    }
    if len_bytes == 0 {
        return Err(CanaryError::Internal(format!(
            "invalid LengthFormatIdentifier 0x{lfi:02X} (len=0)"
        )));
    }
    if resp.len() < 2 + len_bytes {
        return Err(CanaryError::Internal(format!(
            "transfer response truncated: need {} bytes, got {}",
            2 + len_bytes,
            resp.len()
        )));
    }
    let mut out: usize = 0;
    for &b in &resp[2..2 + len_bytes] {
        out = (out << 8) | (b as usize);
    }
    Ok(out)
}

/// Translate a UDS Negative Response Code (NRC) into a human-readable description.
fn describe_nrc(nrc: u8) -> String {
    match nrc {
        0x10 => "General reject".into(),
        0x11 => "Service not supported".into(),
        0x12 => "Sub-function not supported".into(),
        0x13 => "Incorrect message length or invalid format".into(),
        0x14 => "Response too long".into(),
        0x21 => "Busy - repeat request".into(),
        0x22 => "Conditions not correct".into(),
        0x24 => "Request sequence error".into(),
        0x25 => "No response from sub-net component".into(),
        0x26 => "Failure prevents execution of requested action".into(),
        0x31 => "Request out of range".into(),
        0x33 => "Security access denied".into(),
        0x35 => "Invalid key".into(),
        0x36 => "Exceeded number of attempts".into(),
        0x37 => "Required time delay not expired".into(),
        0x70 => "Upload/download not accepted".into(),
        0x71 => "Transfer data suspended".into(),
        0x72 => "General programming failure".into(),
        0x73 => "Wrong block sequence counter".into(),
        0x78 => "Request correctly received - response pending".into(),
        0x7E => "Sub-function not supported in active session".into(),
        0x7F => "Service not supported in active session".into(),
        _ => format!("Unknown NRC 0x{nrc:02X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apex_test_utils::MockTransport;

    #[test]
    fn nrc_descriptions_are_populated() {
        assert_eq!(describe_nrc(0x33), "Security access denied");
        assert_eq!(describe_nrc(0x35), "Invalid key");
        assert!(describe_nrc(0xFF).starts_with("Unknown"));
    }

    #[test]
    fn nrc_descriptions_cover_all_known() {
        let known_nrcs: &[(u8, &str)] = &[
            (0x10, "General reject"),
            (0x11, "Service not supported"),
            (0x12, "Sub-function not supported"),
            (0x13, "Incorrect message length"),
            (0x14, "Response too long"),
            (0x21, "Busy"),
            (0x22, "Conditions not correct"),
            (0x24, "Request sequence error"),
            (0x25, "No response from sub-net"),
            (0x26, "Failure prevents"),
            (0x31, "Request out of range"),
            (0x33, "Security access denied"),
            (0x35, "Invalid key"),
            (0x36, "Exceeded number of attempts"),
            (0x37, "Required time delay"),
            (0x70, "Upload/download not accepted"),
            (0x71, "Transfer data suspended"),
            (0x72, "General programming failure"),
            (0x73, "Wrong block sequence"),
            (0x78, "response pending"),
            (0x7E, "Sub-function not supported in active session"),
            (0x7F, "Service not supported in active session"),
        ];
        for &(nrc, expected_substr) in known_nrcs {
            let desc = describe_nrc(nrc);
            assert!(
                desc.contains(expected_substr),
                "NRC 0x{nrc:02X}: expected '{expected_substr}' in '{desc}'"
            );
        }
    }

    #[test]
    fn uds_client_default_session() {
        let mock = MockTransport::new();
        let client = UdsClient::new(mock);
        assert_eq!(
            client.current_session(),
            session::DiagnosticSession::Default
        );
    }

    #[test]
    fn uds_client_set_timeout() {
        let mock = MockTransport::new();
        let mut client = UdsClient::new(mock);
        client.set_timeout(Duration::from_secs(10));
        // No panic = success
    }

    #[tokio::test]
    async fn send_request_positive_response() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x50, 0x02]);
        let client = UdsClient::new(mock);
        let resp = client.send_request(&[0x10, 0x02]).await.unwrap();
        assert_eq!(resp[0], 0x50);
    }

    #[tokio::test]
    async fn send_request_negative_response() {
        let mock = MockTransport::new();
        mock.push_nrc(0x10, 0x22);
        let client = UdsClient::new(mock);
        let err = client.send_request(&[0x10, 0x02]).await.unwrap_err();
        match err {
            CanaryError::UdsNegativeResponse { service, nrc, .. } => {
                assert_eq!(service, 0x10);
                assert_eq!(nrc, 0x22);
            }
            other => panic!("expected UdsNegativeResponse, got: {other}"),
        }
    }

    #[tokio::test]
    async fn enter_session_programming() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x50, 0x02]);
        let mut client = UdsClient::new(mock);
        client
            .enter_session(session::DiagnosticSession::Programming)
            .await
            .unwrap();
        assert_eq!(
            client.current_session(),
            session::DiagnosticSession::Programming
        );
    }

    #[tokio::test]
    async fn enter_session_extended() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x50, 0x03]);
        let mut client = UdsClient::new(mock);
        client
            .enter_session(session::DiagnosticSession::Extended)
            .await
            .unwrap();
        assert_eq!(
            client.current_session(),
            session::DiagnosticSession::Extended
        );
    }

    #[tokio::test]
    async fn security_access_programming_crc() {
        let mock = MockTransport::new();
        // Seed response: 0x67 0x01 + 4-byte seed
        mock.push_ok(&[0x67, 0x01, 0x12, 0x34, 0x56, 0x78]);
        // Key accepted
        mock.push_ok(&[0x67, 0x02]);

        let client = UdsClient::new(mock.clone());
        let key_deriv = crate::keys::mg1_key_derivation();
        client
            .security_access(
                crate::security_access::SecurityLevel::Programming,
                &key_deriv,
            )
            .await
            .unwrap();

        let reqs = mock.requests();
        // First request: 0x27 0x01 (request seed)
        assert_eq!(reqs[0][0], 0x27);
        assert_eq!(reqs[0][1], 0x01);
        // Second request: 0x27 0x02 (send key)
        assert_eq!(reqs[1][0], 0x27);
        assert_eq!(reqs[1][1], 0x02);
    }

    #[tokio::test]
    async fn assume_unlocked_zero_seed_succeeds_and_sends_no_key() {
        let mock = MockTransport::new();
        // Supplier-level RequestSeed → all-zero 8-byte seed = already unlocked.
        mock.push_ok(&[0x67, 0x11, 0, 0, 0, 0, 0, 0, 0, 0]);

        let client = UdsClient::new(mock.clone());
        client
            .security_access_assume_unlocked(
                crate::security_access::SecurityLevel::Supplier,
                Some(&[0xFF, 0xFF, 0xFF, 0xFF]),
            )
            .await
            .unwrap();

        let reqs = mock.requests();
        // Exactly one request (RequestSeed); no key is ever sent.
        assert_eq!(reqs.len(), 1);
        assert_eq!(&reqs[0][..2], &[0x27, 0x11]);
        assert_eq!(&reqs[0][2..], &[0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[tokio::test]
    async fn request_security_seed_returns_raw_seed_only() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x67, 0x11, 0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33]);
        let client = UdsClient::new(mock.clone());
        let seed = client
            .request_security_seed(
                crate::security_access::SecurityLevel::Supplier,
                Some(&[0xFF, 0xFF, 0xFF, 0xFF]),
            )
            .await
            .unwrap();
        assert_eq!(&seed[..], &[0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33]);
        // Read-only: exactly one request, no key follows.
        assert_eq!(mock.request_count(), 1);
        assert_eq!(&mock.requests()[0][..2], &[0x27, 0x11]);
    }

    #[tokio::test]
    async fn assume_unlocked_absent_seed_succeeds() {
        let mock = MockTransport::new();
        // Minimal positive response with no seed bytes also means "open".
        mock.push_ok(&[0x67, 0x11]);
        let client = UdsClient::new(mock.clone());
        client
            .security_access_assume_unlocked(
                crate::security_access::SecurityLevel::Supplier,
                Some(&[0xFF, 0xFF, 0xFF, 0xFF]),
            )
            .await
            .unwrap();
        assert_eq!(client.transport.request_count(), 1);
    }

    #[tokio::test]
    async fn assume_unlocked_nonzero_seed_errors_as_locked() {
        let mock = MockTransport::new();
        // Non-zero seed = still locked.
        mock.push_ok(&[0x67, 0x11, 0xAA, 0xBB, 0xCC, 0xDD, 0x01, 0x02, 0x03, 0x04]);
        let client = UdsClient::new(mock.clone());
        let err = client
            .security_access_assume_unlocked(
                crate::security_access::SecurityLevel::Supplier,
                Some(&[0xFF, 0xFF, 0xFF, 0xFF]),
            )
            .await
            .unwrap_err();
        match err {
            CanaryError::Internal(m) => assert!(m.contains("locked"), "msg: {m}"),
            other => panic!("expected Internal(locked), got {other:?}"),
        }
        // No key was sent — only the RequestSeed.
        assert_eq!(client.transport.request_count(), 1);
    }

    #[tokio::test]
    async fn security_access_supplier_includes_tester_id_payload() {
        let mock = MockTransport::new();
        let seed = [0x01u8, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF];
        // Supplier seed response: 0x67 0x11 + 8-byte seed
        mock.push_ok(&[
            0x67, 0x11, seed[0], seed[1], seed[2], seed[3], seed[4], seed[5], seed[6], seed[7],
        ]);
        // Supplier key accepted
        mock.push_ok(&[0x67, 0x12]);

        let client = UdsClient::new(mock.clone());
        // Stub derivation: mirrors the MG1 supplier wire flow (4-byte tester-id
        // payload in RequestSeed, a key in reply) without depending on BMW's
        // secret L3 key table. This test asserts UDS framing, not the RSA math
        // (that is covered by `keys::tests::mg1_supplier_derivation_matches_test_vector`).
        struct StubSupplier;
        impl crate::security_access::KeyDerivation for StubSupplier {
            fn derive_key(&self, seed: &[u8]) -> Result<Vec<u8>, CanaryError> {
                Ok(seed.to_vec())
            }
            fn request_seed_payload(&self) -> Option<Vec<u8>> {
                Some(vec![0xFF, 0xFF, 0xFF, 0xFF])
            }
            fn algorithm(&self) -> crate::security_access::SecurityAlgorithm {
                crate::security_access::SecurityAlgorithm::Mg1SupplierRsa
            }
            fn engine_family(&self) -> apex_common::EngineFamily {
                apex_common::EngineFamily::B58
            }
        }

        client
            .security_access(crate::security_access::SecurityLevel::Supplier, &StubSupplier)
            .await
            .unwrap();

        let reqs = mock.requests();
        assert_eq!(reqs.len(), 2);

        // First request: 0x27 0x11 + tester ID payload (FF FF FF FF)
        assert_eq!(reqs[0].as_ref(), &[0x27, 0x11, 0xFF, 0xFF, 0xFF, 0xFF]);
        // Second request: 0x27 0x12 + computed key bytes
        assert_eq!(reqs[1][0], 0x27);
        assert_eq!(reqs[1][1], 0x12);
        assert!(reqs[1].len() > 2);
    }

    #[tokio::test]
    async fn read_data_by_identifier() {
        let mock = MockTransport::new();
        // Response: echo SID+DID + 2 bytes data
        mock.push_ok(&[0x62, 0xF1, 0x90, 0x41, 0x42, 0x43]);
        let client = UdsClient::new(mock);
        let data = client.read_data_by_identifier(0xF190).await.unwrap();
        // Should return data after the DID echo (bytes 3+)
        assert_eq!(data.as_ref(), &[0x41, 0x42, 0x43]);
    }

    #[tokio::test]
    async fn write_data_by_identifier() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x6E, 0xF1, 0x90]);
        let client = UdsClient::new(mock.clone());
        client
            .write_data_by_identifier(0xF190, &[0x41, 0x42])
            .await
            .unwrap();
        let reqs = mock.requests();
        assert_eq!(
            reqs[0].as_ref(),
            &[0x2E, 0xF1, 0x90, 0x41, 0x42] // SID, DID, payload
        );
    }

    #[tokio::test]
    async fn read_dtc_information() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x59, 0x02, 0xFF]);
        let client = UdsClient::new(mock);
        let resp = client
            .read_dtc_information(dtc::DtcReportType::ByStatusMask, 0xFF)
            .await
            .unwrap();
        assert_eq!(resp[0], 0x59);
    }

    #[tokio::test]
    async fn clear_dtc_information() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x54]);
        let client = UdsClient::new(mock.clone());
        client.clear_diagnostic_information(0xFFFFFF).await.unwrap();
        let reqs = mock.requests();
        assert_eq!(reqs[0][0], 0x14); // ClearDTC SID
    }

    #[tokio::test]
    async fn start_routine() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x71, 0x01, 0xFF, 0x00]);
        let client = UdsClient::new(mock.clone());
        let resp = client.start_routine(0xFF00, &[]).await.unwrap();
        assert_eq!(resp[0], 0x71);
        let reqs = mock.requests();
        assert_eq!(reqs[0][0], 0x31); // RoutineControl SID
    }

    #[tokio::test]
    async fn request_download_and_transfer() {
        let mock = MockTransport::new();
        // RequestDownload positive
        // 0x0402 maxNumberOfBlockLength => 0x0400 payload (SID+counter are 2 bytes).
        mock.push_ok(&[0x74, 0x20, 0x04, 0x02]);
        // TransferData positive
        mock.push_ok(&[0x76, 0x01]);
        // TransferExit positive
        mock.push_ok(&[0x77]);

        let client = UdsClient::new(mock.clone());
        let max_payload = client
            .request_download(0x810000, 0x30000, 0x00)
            .await
            .unwrap();
        assert_eq!(max_payload, 1024);
        client.transfer_data_write(1, &[0xAA; 1024]).await.unwrap();
        client.request_transfer_exit().await.unwrap();

        let reqs = mock.requests();
        assert_eq!(
            reqs[0].as_ref(),
            &[
                0x34, // RequestDownload
                0x00, // DataFormatIdentifier (no compression/encryption)
                0x44, // 4-byte address, 4-byte size
                0x00, 0x81, 0x00, 0x00, // address = 0x00810000
                0x00, 0x03, 0x00, 0x00, // size    = 0x00030000
            ]
        );
        assert_eq!(reqs[1][0], 0x36); // TransferData
        assert_eq!(reqs[2][0], 0x37); // TransferExit
    }

    #[tokio::test]
    async fn request_upload_and_read() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x75, 0x20, 0x04, 0x02]);
        // Transfer data read response: counter + data
        mock.push_ok(&[0x76, 0x01, 0xDE, 0xAD]);
        mock.push_ok(&[0x77]);

        let client = UdsClient::new(mock.clone());
        let max_payload = client.request_upload(0x810000, 0x30000).await.unwrap();
        assert_eq!(max_payload, 1024);
        let data = client.transfer_data_read(1).await.unwrap();
        assert_eq!(data[0], 0xDE);
        assert_eq!(data[1], 0xAD);
        client.request_transfer_exit().await.unwrap();

        let reqs = mock.requests();
        assert_eq!(
            reqs[0].as_ref(),
            &[
                0x35, // RequestUpload
                0x00, // DataFormatIdentifier (no compression/encryption)
                0x44, // 4-byte address, 4-byte size
                0x00, 0x81, 0x00, 0x00, // address = 0x00810000
                0x00, 0x03, 0x00, 0x00, // size    = 0x00030000
            ]
        );
    }

    #[tokio::test]
    async fn timeout_when_no_response() {
        let mock = MockTransport::new();
        // No responses pushed
        let client = UdsClient::new(mock);
        let err = client.send_request(&[0x10, 0x02]).await.unwrap_err();
        match err {
            CanaryError::Timeout { .. } => {}
            other => panic!("expected Timeout, got: {other}"),
        }
    }

    #[tokio::test]
    async fn tester_present_silent_uses_send_only() {
        let mock = MockTransport::new();
        let client = UdsClient::new(mock.clone());

        client.tester_present_silent().await.unwrap();

        let reqs = mock.requests();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].as_ref(), &[0x3E, 0x80]);
    }

    #[tokio::test]
    async fn send_request_handles_nrc_0x78_then_positive() {
        let mock = MockTransport::new();
        // First response is NRC 0x78 (ResponsePending)
        mock.push_nrc(0x10, 0x78);
        // Real positive response arrives via receive()
        mock.push_ok(&[0x50, 0x02]);

        let client = UdsClient::new(mock);
        let resp = client.send_request(&[0x10, 0x02]).await.unwrap();
        assert_eq!(resp[0], 0x50);
        assert_eq!(resp[1], 0x02);
    }

    #[tokio::test]
    async fn send_request_handles_multiple_nrc_0x78() {
        let mock = MockTransport::new();
        // Three consecutive NRC 0x78 before the real response
        mock.push_nrc(0x27, 0x78);
        mock.push_nrc(0x27, 0x78);
        mock.push_nrc(0x27, 0x78);
        // Real positive response
        mock.push_ok(&[0x67, 0x01, 0xAA, 0xBB, 0xCC, 0xDD]);

        let client = UdsClient::new(mock);
        let resp = client.send_request(&[0x27, 0x01]).await.unwrap();
        assert_eq!(resp[0], 0x67);
    }

    #[tokio::test]
    async fn send_request_handles_nrc_0x78_then_real_nrc() {
        let mock = MockTransport::new();
        // NRC 0x78 first, then a real error
        mock.push_nrc(0x34, 0x78);
        mock.push_nrc(0x34, 0x70); // Upload/download not accepted

        let client = UdsClient::new(mock);
        let err = client.send_request(&[0x34, 0x00]).await.unwrap_err();
        match err {
            CanaryError::UdsNegativeResponse { nrc, .. } => {
                assert_eq!(nrc, 0x70, "should get real NRC after 0x78, not 0x78 itself");
            }
            other => panic!("expected UdsNegativeResponse, got: {other}"),
        }
    }

    #[tokio::test]
    async fn ecu_reset_timeout_is_treated_as_success() {
        let mock = MockTransport::new();
        mock.push_error(CanaryError::Timeout { timeout_ms: 10 });
        let mut client = UdsClient::new(mock);
        client
            .ecu_reset(session::ResetType::HardReset)
            .await
            .expect("timeout should be treated as ok for ECU reset");
    }

    #[tokio::test]
    async fn read_coding_returns_not_present_on_out_of_range_nrc() {
        let mock = MockTransport::new();
        // Request out of range for coding DID.
        mock.push_nrc(data::READ_DATA_BY_ID, 0x31);
        let client = UdsClient::new(mock);
        let coding = client.read_coding().await.unwrap();
        assert!(!coding.present);
        assert!(coding.raw.is_empty());
    }

    #[tokio::test]
    async fn write_coding_no_data_does_not_send_request() {
        let mock = MockTransport::new();
        let client = UdsClient::new(mock.clone());
        let status = client.write_coding(&[]).await.unwrap();
        assert_eq!(status, coding::CodingStatus::NoData);
        assert_eq!(mock.request_count(), 0);
    }

    #[tokio::test]
    async fn read_battery_voltage_decodes_correctly() {
        let mock = MockTransport::new();
        // 0x62 0xDD 0x5C + 2-byte payload: 0x007C = 124 → 12.4 V
        mock.push_ok(&[0x62, 0xDD, 0x5C, 0x00, 0x7C]);
        let client = UdsClient::new(mock);
        let voltage = client.read_battery_voltage().await.unwrap();
        assert!((voltage - 12.4).abs() < 0.01);
    }

    #[tokio::test]
    async fn read_battery_voltage_high_value() {
        let mock = MockTransport::new();
        // 0x008D = 141 → 14.1 V (charging voltage)
        mock.push_ok(&[0x62, 0xDD, 0x5C, 0x00, 0x8D]);
        let client = UdsClient::new(mock);
        let voltage = client.read_battery_voltage().await.unwrap();
        assert!((voltage - 14.1).abs() < 0.01);
    }

    #[tokio::test]
    async fn read_battery_voltage_response_too_short() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x62, 0xDD, 0x5C, 0x00]); // only 1 data byte
        let client = UdsClient::new(mock);
        let err = client.read_battery_voltage().await.unwrap_err();
        assert!(matches!(err, CanaryError::Internal(_)));
    }

    #[tokio::test]
    async fn read_flash_counter_decodes_correctly() {
        let mock = MockTransport::new();
        // 0x62 0x25 0x04 + 2-byte payload: 0x000A = 10 flashes
        mock.push_ok(&[0x62, 0x25, 0x04, 0x00, 0x0A]);
        let client = UdsClient::new(mock);
        let count = client.read_flash_counter().await.unwrap();
        assert_eq!(count, 10);
    }

    #[tokio::test]
    async fn read_flash_counter_zero() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x62, 0x25, 0x04, 0x00, 0x00]);
        let client = UdsClient::new(mock);
        let count = client.read_flash_counter().await.unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn read_flash_counter_response_too_short() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x62, 0x25, 0x04, 0x01]); // only 1 data byte
        let client = UdsClient::new(mock);
        let err = client.read_flash_counter().await.unwrap_err();
        assert!(matches!(err, CanaryError::Internal(_)));
    }

    #[tokio::test]
    async fn read_obd_readiness_returns_raw_bytes() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x62, 0xF4, 0x0B, 0x41, 0x01, 0xFF, 0x00]);
        let client = UdsClient::new(mock);
        let data = client.read_obd_readiness().await.unwrap();
        assert_eq!(data.as_ref(), &[0x41, 0x01, 0xFF, 0x00]);
    }

    #[test]
    fn transport_access() {
        let mock = MockTransport::new();
        let mut client = UdsClient::new(mock);
        assert!(client.transport().is_connected());
        let _ = client.transport_mut();
    }
}
