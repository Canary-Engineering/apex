//! KWP2000 protocol support for N54 (MSD80/MSD81) ECUs.
//!
//! N54 ECUs use KWP2000-on-CAN (ISO 14230) rather than UDS (ISO 14229).
//! The wire format is similar but session management, security access,
//! and transfer services use different service IDs and sub-functions.
//!
//! # Status
//!
//! This module provides type definitions, protocol constants, and a
//! [`Kwp2000Client`] that mirrors the [`UdsClient`](crate::UdsClient) API
//! over the shared [`Transport`] abstraction. The protocol logic is
//! implemented and unit-tested against a mock transport; end-to-end
//! behavior is unverified on hardware (no N54 bench available). See
//! ROADMAP.md.
//!
//! ## KWP2000 vs UDS wire differences handled here
//!
//! - `StartDiagnosticSession` uses high-byte sub-functions (0x81+), not
//!   the UDS 0x01+ numbering.
//! - `TransferData` (0x36) carries a 1-byte block sequence counter that
//!   the client tracks and increments per block, wrapping 0xFF -> 0x00.
//! - Negative responses still use the 0x7F envelope and the positive
//!   response SID is still `request_sid + 0x40`, so NRC handling and
//!   0x78 ResponsePending polling match UDS.

use std::time::Duration;

use apex_common::CanaryError;
use apex_transport::Transport;
use bytes::Bytes;

use crate::security_access::{KeyDerivation, SecurityLevel};

/// Default KWP2000 response timeout.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// Negative-response envelope service ID (shared with UDS).
const NRC_SERVICE_ID: u8 = 0x7F;

/// Maximum NRC 0x78 (ResponsePending) polls before giving up.
const MAX_RESPONSE_PENDING_LOOPS: u32 = 100;

/// P2* extended timeout used when polling after NRC 0x78.
const P2_STAR_TIMEOUT: Duration = Duration::from_secs(5);

/// Positive-response offset added to a request SID (ISO 14230, as UDS).
const POSITIVE_RESPONSE_OFFSET: u8 = 0x40;

/// KWP2000 service IDs (ISO 14230).
pub mod services {
    /// Start a diagnostic session (0x10).
    pub const START_DIAGNOSTIC_SESSION: u8 = 0x10;
    /// Reset the ECU (0x11).
    pub const ECU_RESET: u8 = 0x11;
    /// Security access seed/key exchange (0x27).
    pub const SECURITY_ACCESS: u8 = 0x27;
    /// Request download (write to ECU flash) (0x34).
    pub const REQUEST_DOWNLOAD: u8 = 0x34;
    /// Transfer a data block (0x36).
    pub const TRANSFER_DATA: u8 = 0x36;
    /// Signal end of transfer (0x37).
    pub const REQUEST_TRANSFER_EXIT: u8 = 0x37;
    /// Read data by local identifier (0x21).
    pub const READ_DATA_BY_LOCAL_ID: u8 = 0x21;
    /// Read data by common identifier (0x22).
    pub const READ_DATA_BY_COMMON_ID: u8 = 0x22;
    /// Write data by local identifier (0x3B).
    pub const WRITE_DATA_BY_LOCAL_ID: u8 = 0x3B;
    /// Tester present keepalive (0x3E).
    pub const TESTER_PRESENT: u8 = 0x3E;
    /// Clear stored DTCs (0x14).
    pub const CLEAR_DTC: u8 = 0x14;
    /// Read DTC information (0x18).
    pub const READ_DTC: u8 = 0x18;
    /// Read ECU identification block (0x1A).
    pub const READ_ECU_IDENTIFICATION: u8 = 0x1A;
    /// Read memory by address (0x23).
    pub const READ_MEMORY_BY_ADDRESS: u8 = 0x23;
    /// Write memory by address (0x3D).
    pub const WRITE_MEMORY_BY_ADDRESS: u8 = 0x3D;
    /// Start a routine by local ID (0x31).
    pub const START_ROUTINE_BY_LOCAL_ID: u8 = 0x31;
    /// Stop a routine by local ID (0x32).
    pub const STOP_ROUTINE_BY_LOCAL_ID: u8 = 0x32;
    /// Request results of a previously started routine (0x33).
    pub const REQUEST_ROUTINE_RESULTS: u8 = 0x33;
}

/// KWP2000 diagnostic session types for MSD80/MSD81.
///
/// Unlike UDS where session sub-functions start at 0x01, KWP2000
/// diagnostic sessions use high-byte sub-functions (0x81+).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kwp2000Session {
    /// Standard diagnostic session (0x81).
    Standard,
    /// Flash programming session (0x85).
    Programming,
    /// Extended session for data reading (0x89).
    Extended,
    /// Development session — bench use only (0x86).
    Development,
}

impl Kwp2000Session {
    /// Return the KWP2000 sub-function byte for `StartDiagnosticSession`.
    pub fn sub_function(&self) -> u8 {
        match self {
            Self::Standard => 0x81,
            Self::Programming => 0x85,
            Self::Extended => 0x89,
            Self::Development => 0x86,
        }
    }
}

impl std::fmt::Display for Kwp2000Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Standard => write!(f, "Standard (0x81)"),
            Self::Programming => write!(f, "Programming (0x85)"),
            Self::Extended => write!(f, "Extended (0x89)"),
            Self::Development => write!(f, "Development (0x86)"),
        }
    }
}

/// KWP2000 negative response codes (ISO 14230).
///
/// Many codes overlap with UDS NRCs but the numbering diverges for
/// protocol-specific conditions.
pub mod nrc {
    /// General reject — ECU refuses without further detail.
    pub const GENERAL_REJECT: u8 = 0x10;
    /// Requested service is not implemented on this ECU.
    pub const SERVICE_NOT_SUPPORTED: u8 = 0x11;
    /// Requested sub-function is not implemented.
    pub const SUB_FUNCTION_NOT_SUPPORTED: u8 = 0x12;
    /// ECU is busy; tester should retry after a short delay.
    pub const BUSY_REPEAT_REQUEST: u8 = 0x21;
    /// Preconditions for the service are not met.
    pub const CONDITIONS_NOT_CORRECT: u8 = 0x22;
    /// Parameter value is outside the ECU's accepted range.
    pub const REQUEST_OUT_OF_RANGE: u8 = 0x31;
    /// Security access has not been granted for this service.
    pub const SECURITY_ACCESS_DENIED: u8 = 0x33;
    /// Key sent for security access does not match expected value.
    pub const INVALID_KEY: u8 = 0x35;
    /// Too many failed security access attempts — ECU is locked.
    pub const EXCEEDED_ATTEMPTS: u8 = 0x36;
    /// ECU accepted the request but needs more processing time.
    pub const RESPONSE_PENDING: u8 = 0x78;
    /// Upload/download request was rejected by the bootloader.
    pub const UPLOAD_DOWNLOAD_NOT_ACCEPTED: u8 = 0x70;
}

/// MSD80/MSD81 specific constants.
///
/// These addresses and parameters are specific to the Bosch MSD80 and
/// MSD81 DMEs used in N54 (and some N52/N53) applications.
pub mod msd80 {
    /// Flash memory base address for MSD80/MSD81.
    pub const FLASH_BASE: u32 = 0x0000_0000;
    /// Calibration sector start address.
    pub const CAL_START: u32 = 0x0007_0000;
    /// Calibration sector size (typical).
    pub const CAL_SIZE: u32 = 0x0010_0000;
    /// Default security access level for MSD80/MSD81 programming.
    pub const SECURITY_LEVEL: u8 = 0x01;
}

/// A KWP2000 client bound to a [`Transport`] implementation.
///
/// Mirrors [`UdsClient`](crate::UdsClient) but speaks ISO 14230 service
/// IDs and session management. The transport abstraction is shared; only
/// the protocol bytes differ.
pub struct Kwp2000Client<T: Transport> {
    transport: T,
    /// Current diagnostic session, or `None` before any session is started
    /// (the ECU powers up in its default session).
    current_session: Option<Kwp2000Session>,
    /// Running TransferData block sequence counter (KWP2000 0x36).
    block_counter: u8,
    /// Default request timeout.
    timeout: Duration,
}

impl<T: Transport> Kwp2000Client<T> {
    /// Create a new KWP2000 client wrapping the given transport.
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            current_session: None,
            block_counter: 0,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// Set the default request timeout.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// Current request timeout.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Current diagnostic session, or `None` if none has been started.
    pub fn current_session(&self) -> Option<Kwp2000Session> {
        self.current_session
    }

    /// Send a raw KWP2000 request and return the positive response.
    ///
    /// Handles the shared 0x7F negative-response envelope and transparently
    /// polls through NRC 0x78 (ResponsePending) and retries NRC 0x21
    /// (BusyRepeatRequest), exactly as the UDS client does.
    pub async fn send_request(&self, request: &[u8]) -> Result<Bytes, CanaryError> {
        let request_bytes = Bytes::copy_from_slice(request);
        let mut response = self
            .transport
            .send_receive(&request_bytes, self.timeout)
            .await?;

        if is_nrc(&response, nrc::RESPONSE_PENDING) {
            return self.poll_pending_response(response[1]).await;
        }

        if is_nrc(&response, nrc::BUSY_REPEAT_REQUEST) {
            for _ in 0..3 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                response = self
                    .transport
                    .send_receive(&request_bytes, self.timeout)
                    .await?;
                if !is_nrc(&response, nrc::BUSY_REPEAT_REQUEST) {
                    break;
                }
            }
            if is_nrc(&response, nrc::RESPONSE_PENDING) {
                return self.poll_pending_response(response[1]).await;
            }
        }

        if response.len() >= 3 && response[0] == NRC_SERVICE_ID {
            return Err(CanaryError::UdsNegativeResponse {
                service: response[1],
                nrc: response[2],
                description: describe_nrc(response[2]),
            });
        }

        Ok(response)
    }

    /// Poll the transport for the real response after NRC 0x78.
    async fn poll_pending_response(&self, service: u8) -> Result<Bytes, CanaryError> {
        for _ in 0..MAX_RESPONSE_PENDING_LOOPS {
            match self.transport.receive(P2_STAR_TIMEOUT).await {
                Ok(resp) => {
                    if is_nrc(&resp, nrc::RESPONSE_PENDING) {
                        continue;
                    }
                    if resp.len() >= 3 && resp[0] == NRC_SERVICE_ID {
                        return Err(CanaryError::UdsNegativeResponse {
                            service: resp[1],
                            nrc: resp[2],
                            description: describe_nrc(resp[2]),
                        });
                    }
                    return Ok(resp);
                }
                Err(CanaryError::Internal(_)) => {
                    // transport.receive() unsupported — adapter should have
                    // consumed 0x78 itself. Surface it so the caller knows.
                    return Err(CanaryError::UdsNegativeResponse {
                        service,
                        nrc: nrc::RESPONSE_PENDING,
                        description: describe_nrc(nrc::RESPONSE_PENDING),
                    });
                }
                Err(e) => return Err(e),
            }
        }
        Err(CanaryError::Timeout {
            timeout_ms: MAX_RESPONSE_PENDING_LOOPS as u64 * P2_STAR_TIMEOUT.as_millis() as u64,
        })
    }

    /// Verify a response opens with the expected positive-response SID.
    fn expect_sid(resp: &Bytes, request_sid: u8) -> Result<(), CanaryError> {
        let want = request_sid + POSITIVE_RESPONSE_OFFSET;
        if resp.is_empty() || resp[0] != want {
            return Err(CanaryError::Internal(format!(
                "unexpected KWP2000 response SID: expected 0x{:02X}, got {:02X?}",
                want,
                resp.first()
            )));
        }
        Ok(())
    }

    /// Start a diagnostic session (0x10).
    pub async fn start_diagnostic_session(
        &mut self,
        session: Kwp2000Session,
    ) -> Result<(), CanaryError> {
        let sub = session.sub_function();
        let resp = self
            .send_request(&[services::START_DIAGNOSTIC_SESSION, sub])
            .await?;
        Self::expect_sid(&resp, services::START_DIAGNOSTIC_SESSION)?;
        if resp.len() >= 2 && resp[1] != sub {
            return Err(CanaryError::Internal(format!(
                "StartDiagnosticSession echo mismatch: expected 0x{:02X}, got 0x{:02X}",
                sub, resp[1]
            )));
        }
        self.current_session = Some(session);
        Ok(())
    }

    /// Reset the ECU (0x11). `reset_sub` is the mode byte (e.g. 0x01 power-on).
    ///
    /// Treats a timeout as success, since a resetting ECU often drops the
    /// bus before replying.
    pub async fn ecu_reset(&mut self, reset_sub: u8) -> Result<(), CanaryError> {
        match self.send_request(&[services::ECU_RESET, reset_sub]).await {
            Ok(_) => {
                self.current_session = None;
                self.block_counter = 0;
                Ok(())
            }
            Err(CanaryError::Timeout { .. }) => {
                self.current_session = None;
                self.block_counter = 0;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Send TesterPresent (0x3E) keepalive and wait for the response.
    pub async fn tester_present(&self) -> Result<(), CanaryError> {
        // Sub-function 0x01 = response required (KWP2000 convention).
        let resp = self.send_request(&[services::TESTER_PRESENT, 0x01]).await?;
        Self::expect_sid(&resp, services::TESTER_PRESENT)
    }

    /// Send TesterPresent (0x3E) without expecting a response (sub 0x02).
    pub async fn tester_present_silent(&self) -> Result<(), CanaryError> {
        let req = Bytes::copy_from_slice(&[services::TESTER_PRESENT, 0x02]);
        self.transport.send(&req).await
    }

    /// Perform SecurityAccess (0x27) using the given key derivation.
    ///
    /// Reuses the shared [`KeyDerivation`]/[`SecurityLevel`] types; the
    /// seed-request sub-function is odd and the key sub-function is the next
    /// even value, identical to UDS.
    pub async fn security_access(
        &self,
        level: SecurityLevel,
        key_derivation: &dyn KeyDerivation,
    ) -> Result<(), CanaryError> {
        let seed_sub = level.request_seed_sub();
        let key_sub = level.send_key_sub();

        let mut req = vec![services::SECURITY_ACCESS, seed_sub];
        if let Some(payload) = key_derivation.request_seed_payload() {
            req.extend(payload);
        }
        let resp = self.send_request(&req).await?;
        Self::expect_sid(&resp, services::SECURITY_ACCESS)?;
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
            tracing::info!("KWP2000 security access: ECU returned zero seed (already unlocked)");
            return Ok(());
        }

        let key = key_derivation.derive_key(seed)?;
        let mut req_key = vec![services::SECURITY_ACCESS, key_sub];
        req_key.extend(&key);
        let key_resp = self.send_request(&req_key).await?;
        Self::expect_sid(&key_resp, services::SECURITY_ACCESS)?;
        if key_resp.len() >= 2 && key_resp[1] != key_sub {
            return Err(CanaryError::Internal(format!(
                "SecurityAccess key sub-function mismatch: expected 0x{:02X}, got 0x{:02X}",
                key_sub, key_resp[1]
            )));
        }
        Ok(())
    }

    /// Read the ECU identification block (0x1A) for the given record local ID.
    pub async fn read_ecu_identification(&self, record: u8) -> Result<Bytes, CanaryError> {
        let resp = self
            .send_request(&[services::READ_ECU_IDENTIFICATION, record])
            .await?;
        Self::expect_sid(&resp, services::READ_ECU_IDENTIFICATION)?;
        // Response: 0x5A <record> <data...>
        Ok(resp.slice(2.min(resp.len())..))
    }

    /// Read data by local identifier (0x21).
    pub async fn read_data_by_local_id(&self, local_id: u8) -> Result<Bytes, CanaryError> {
        let resp = self
            .send_request(&[services::READ_DATA_BY_LOCAL_ID, local_id])
            .await?;
        Self::expect_sid(&resp, services::READ_DATA_BY_LOCAL_ID)?;
        Ok(resp.slice(2.min(resp.len())..))
    }

    /// Read memory by address (0x23).
    ///
    /// KWP2000 encodes a 3-byte address and 1-byte length, matching the
    /// MSD80/MSD81 24-bit address space.
    pub async fn read_memory_by_address(
        &self,
        address: u32,
        size: u8,
    ) -> Result<Bytes, CanaryError> {
        if address > 0x00FF_FFFF {
            return Err(CanaryError::Internal(format!(
                "KWP2000 ReadMemoryByAddress address 0x{address:06X} exceeds 24-bit range"
            )));
        }
        let req = [
            services::READ_MEMORY_BY_ADDRESS,
            (address >> 16) as u8,
            (address >> 8) as u8,
            address as u8,
            size,
        ];
        let resp = self.send_request(&req).await?;
        Self::expect_sid(&resp, services::READ_MEMORY_BY_ADDRESS)?;
        Ok(resp.slice(1..))
    }

    /// RequestDownload (0x34): prepare the ECU to receive `size` bytes at
    /// `address`. `data_format` is the compression/encryption identifier
    /// (0x00 = uncompressed, unencrypted).
    pub async fn request_download(
        &mut self,
        address: u32,
        size: u32,
        data_format: u8,
    ) -> Result<(), CanaryError> {
        if address > 0x00FF_FFFF {
            return Err(CanaryError::Internal(format!(
                "KWP2000 RequestDownload address 0x{address:06X} exceeds 24-bit range"
            )));
        }
        if size > 0x00FF_FFFF {
            return Err(CanaryError::Internal(format!(
                "KWP2000 RequestDownload size 0x{size:06X} exceeds 24-bit range"
            )));
        }
        // 0x34 <addr[2..0]> <dfi> <uncompressedSize[2..0]>
        let req = [
            services::REQUEST_DOWNLOAD,
            (address >> 16) as u8,
            (address >> 8) as u8,
            address as u8,
            data_format,
            (size >> 16) as u8,
            (size >> 8) as u8,
            size as u8,
        ];
        let resp = self.send_request(&req).await?;
        Self::expect_sid(&resp, services::REQUEST_DOWNLOAD)?;
        self.block_counter = 0;
        Ok(())
    }

    /// Transfer one data block (0x36).
    ///
    /// Prepends the running block sequence counter, sends the block, verifies
    /// the echoed counter, then advances the counter (wrapping 0xFF -> 0x00).
    pub async fn transfer_data(&mut self, data: &[u8]) -> Result<(), CanaryError> {
        let counter = self.block_counter;
        let mut req = Vec::with_capacity(2 + data.len());
        req.push(services::TRANSFER_DATA);
        req.push(counter);
        req.extend_from_slice(data);

        let resp = self.send_request(&req).await?;
        Self::expect_sid(&resp, services::TRANSFER_DATA)?;
        if resp.len() >= 2 && resp[1] != counter {
            return Err(CanaryError::Internal(format!(
                "TransferData block counter mismatch: expected 0x{:02X}, got 0x{:02X}",
                counter, resp[1]
            )));
        }
        self.block_counter = counter.wrapping_add(1);
        Ok(())
    }

    /// RequestTransferExit (0x37): signal the end of a download.
    pub async fn request_transfer_exit(&mut self) -> Result<(), CanaryError> {
        let resp = self.send_request(&[services::REQUEST_TRANSFER_EXIT]).await?;
        Self::expect_sid(&resp, services::REQUEST_TRANSFER_EXIT)?;
        self.block_counter = 0;
        Ok(())
    }

    /// StartRoutineByLocalIdentifier (0x31) with optional parameters.
    pub async fn start_routine(
        &self,
        routine_id: u8,
        params: &[u8],
    ) -> Result<Bytes, CanaryError> {
        let mut req = Vec::with_capacity(2 + params.len());
        req.push(services::START_ROUTINE_BY_LOCAL_ID);
        req.push(routine_id);
        req.extend_from_slice(params);
        let resp = self.send_request(&req).await?;
        Self::expect_sid(&resp, services::START_ROUTINE_BY_LOCAL_ID)?;
        Ok(resp.slice(2.min(resp.len())..))
    }

    /// Clear stored DTCs (0x14) for the given group (0xFF00 = all groups).
    pub async fn clear_dtc(&self, group: u16) -> Result<(), CanaryError> {
        let req = [services::CLEAR_DTC, (group >> 8) as u8, group as u8];
        let resp = self.send_request(&req).await?;
        Self::expect_sid(&resp, services::CLEAR_DTC)
    }
}

/// Return `true` if `resp` is a negative response carrying NRC `code`.
fn is_nrc(resp: &Bytes, code: u8) -> bool {
    resp.len() >= 3 && resp[0] == NRC_SERVICE_ID && resp[2] == code
}

/// Human-readable description of a KWP2000 negative response code.
fn describe_nrc(code: u8) -> String {
    let text = match code {
        nrc::GENERAL_REJECT => "general reject",
        nrc::SERVICE_NOT_SUPPORTED => "service not supported",
        nrc::SUB_FUNCTION_NOT_SUPPORTED => "sub-function not supported",
        nrc::BUSY_REPEAT_REQUEST => "busy, repeat request",
        nrc::CONDITIONS_NOT_CORRECT => "conditions not correct",
        nrc::REQUEST_OUT_OF_RANGE => "request out of range",
        nrc::SECURITY_ACCESS_DENIED => "security access denied",
        nrc::INVALID_KEY => "invalid key",
        nrc::EXCEEDED_ATTEMPTS => "exceeded number of attempts",
        nrc::RESPONSE_PENDING => "response pending",
        nrc::UPLOAD_DOWNLOAD_NOT_ACCEPTED => "upload/download not accepted",
        _ => "unknown negative response code",
    };
    format!("{text} (0x{code:02X})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security_access::{SecurityAlgorithm, SecurityLevel};
    use apex_test_utils::MockTransport;

    /// Minimal key derivation for tests: key = seed with each byte XOR 0xFF.
    struct XorKey;
    impl KeyDerivation for XorKey {
        fn derive_key(&self, seed: &[u8]) -> Result<Vec<u8>, CanaryError> {
            Ok(seed.iter().map(|b| b ^ 0xFF).collect())
        }
        fn algorithm(&self) -> SecurityAlgorithm {
            SecurityAlgorithm::Xor
        }
        fn engine_family(&self) -> apex_common::EngineFamily {
            apex_common::EngineFamily::N54
        }
    }

    #[test]
    fn session_sub_functions() {
        assert_eq!(Kwp2000Session::Standard.sub_function(), 0x81);
        assert_eq!(Kwp2000Session::Programming.sub_function(), 0x85);
        assert_eq!(Kwp2000Session::Extended.sub_function(), 0x89);
        assert_eq!(Kwp2000Session::Development.sub_function(), 0x86);
    }

    #[test]
    fn session_display() {
        assert_eq!(format!("{}", Kwp2000Session::Standard), "Standard (0x81)");
        assert_eq!(
            format!("{}", Kwp2000Session::Programming),
            "Programming (0x85)"
        );
    }

    #[test]
    fn session_equality() {
        assert_eq!(Kwp2000Session::Standard, Kwp2000Session::Standard);
        assert_ne!(Kwp2000Session::Standard, Kwp2000Session::Programming);
    }

    #[test]
    fn service_ids_differ_from_uds_where_expected() {
        // KWP2000 uses 0x21 for ReadDataByLocalIdentifier;
        // UDS uses 0x22 for ReadDataByIdentifier. Verify the KWP2000
        // local-ID variant is correctly defined.
        assert_eq!(services::READ_DATA_BY_LOCAL_ID, 0x21);
        assert_eq!(services::READ_DATA_BY_COMMON_ID, 0x22);
    }

    #[test]
    fn nrc_response_pending_matches_uds() {
        assert_eq!(nrc::RESPONSE_PENDING, 0x78);
    }

    #[test]
    fn msd80_cal_region_is_sane() {
        assert!(msd80::CAL_START < msd80::CAL_START + msd80::CAL_SIZE);
        assert!(msd80::CAL_SIZE > 0);
    }

    #[test]
    fn kwp2000_client_can_be_constructed() {
        let client = Kwp2000Client::new(MockTransport::new());
        assert_eq!(client.current_session(), None);
    }

    #[tokio::test]
    async fn start_session_tracks_current_and_echoes_sub() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x50, 0x85]); // positive resp to 0x10 0x85
        let mut client = Kwp2000Client::new(mock);
        client
            .start_diagnostic_session(Kwp2000Session::Programming)
            .await
            .unwrap();
        assert_eq!(client.current_session(), Some(Kwp2000Session::Programming));
    }

    #[tokio::test]
    async fn start_session_rejects_sub_function_mismatch() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x50, 0x81]); // echoes Standard, not Programming
        let mut client = Kwp2000Client::new(mock);
        let err = client
            .start_diagnostic_session(Kwp2000Session::Programming)
            .await
            .unwrap_err();
        assert!(matches!(err, CanaryError::Internal(_)));
        assert_eq!(client.current_session(), None);
    }

    #[tokio::test]
    async fn negative_response_surfaces_nrc() {
        let mock = MockTransport::new();
        mock.push_nrc(services::START_DIAGNOSTIC_SESSION, nrc::CONDITIONS_NOT_CORRECT);
        let mut client = Kwp2000Client::new(mock);
        let err = client
            .start_diagnostic_session(Kwp2000Session::Standard)
            .await
            .unwrap_err();
        match err {
            CanaryError::UdsNegativeResponse { service, nrc, .. } => {
                assert_eq!(service, services::START_DIAGNOSTIC_SESSION);
                assert_eq!(nrc, nrc::CONDITIONS_NOT_CORRECT);
            }
            other => panic!("expected negative response, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn security_access_sends_derived_key() {
        let mock = MockTransport::new();
        // Seed response: 0x67 0x01 <2-byte seed>
        mock.push_ok(&[0x67, 0x01, 0xAA, 0x55]);
        // Key accepted: 0x67 0x02
        mock.push_ok(&[0x67, 0x02]);
        let client = Kwp2000Client::new(mock);
        client
            .security_access(SecurityLevel::Programming, &XorKey)
            .await
            .unwrap();
        // Second request must be the key (seed XOR 0xFF): 0x55 0xAA.
        let reqs = client.transport.requests();
        assert_eq!(&reqs[1][..], &[0x27, 0x02, 0x55, 0xAA]);
    }

    #[tokio::test]
    async fn security_access_zero_seed_is_already_unlocked() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x67, 0x01, 0x00, 0x00]);
        let client = Kwp2000Client::new(mock);
        client
            .security_access(SecurityLevel::Programming, &XorKey)
            .await
            .unwrap();
        // Only the seed request was sent; no key follows a zero seed.
        assert_eq!(client.transport.request_count(), 1);
    }

    #[tokio::test]
    async fn transfer_data_increments_block_counter() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x74]); // RequestDownload accepted
        mock.push_ok(&[0x76, 0x00]); // block 0
        mock.push_ok(&[0x76, 0x01]); // block 1
        mock.push_ok(&[0x77]); // transfer exit
        let mut client = Kwp2000Client::new(mock);
        client.request_download(0x070000, 0x20, 0x00).await.unwrap();
        client.transfer_data(&[0xDE, 0xAD]).await.unwrap();
        client.transfer_data(&[0xBE, 0xEF]).await.unwrap();
        client.request_transfer_exit().await.unwrap();

        let reqs = client.transport.requests();
        // Block requests carry the running counter at index 1.
        assert_eq!(reqs[1][1], 0x00);
        assert_eq!(reqs[2][1], 0x01);
    }

    #[tokio::test]
    async fn transfer_data_rejects_counter_mismatch() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x74]);
        mock.push_ok(&[0x76, 0x07]); // echoes wrong counter (expected 0x00)
        let mut client = Kwp2000Client::new(mock);
        client.request_download(0x070000, 0x02, 0x00).await.unwrap();
        let err = client.transfer_data(&[0x01]).await.unwrap_err();
        assert!(matches!(err, CanaryError::Internal(_)));
    }

    #[tokio::test]
    async fn read_memory_rejects_address_over_24_bits() {
        let client = Kwp2000Client::new(MockTransport::new());
        let err = client
            .read_memory_by_address(0x0100_0000, 4)
            .await
            .unwrap_err();
        assert!(matches!(err, CanaryError::Internal(_)));
    }

    #[tokio::test]
    async fn read_memory_encodes_24_bit_address() {
        let mock = MockTransport::new();
        mock.push_ok(&[0x63, 0x11, 0x22, 0x33, 0x44]); // 0x23+0x40=0x63
        let client = Kwp2000Client::new(mock);
        let data = client.read_memory_by_address(0x0ABCDE, 4).await.unwrap();
        let req = &client.transport.requests()[0];
        assert_eq!(&req[..], &[0x23, 0x0A, 0xBC, 0xDE, 0x04]);
        assert_eq!(&data[..], &[0x11, 0x22, 0x33, 0x44]);
    }

    #[tokio::test]
    async fn ecu_reset_treats_timeout_as_success() {
        let mock = MockTransport::new();
        mock.push_error(CanaryError::Timeout { timeout_ms: 500 });
        let mut client = Kwp2000Client::new(mock);
        client.ecu_reset(0x01).await.unwrap();
        assert_eq!(client.current_session(), None);
    }
}
