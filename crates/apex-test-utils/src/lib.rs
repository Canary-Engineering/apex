//! # apex-test-utils
//!
//! Shared test utilities for the Canary Apex workspace.
//!
//! Provides [`MockTransport`] — a configurable fake transport that records
//! requests and plays back scripted responses, enabling unit and integration
//! tests of UDS, flash, backup, and metrics code without real hardware.
//!
//! Also provides test fixture helpers for constructing common test data
//! (calibration buffers, ECU IDs, tune files, etc.).

use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;

use apex_common::{
    CanaryError, EcuId, EcuType, EngineFamily, Platform, ProgressCallback, ProgressEvent,
};
use apex_transport::{AdapterInfo, ConnectionType, Transport};
use apex_tune_format::WriteType;

// ---------------------------------------------------------------------------
// MockTransport
// ---------------------------------------------------------------------------

/// A scripted mock transport for testing UDS/flash/backup/metrics logic.
///
/// # Usage
///
/// ```rust,ignore
/// let mut mock = MockTransport::new();
/// // Script a positive response to DiagnosticSessionControl
/// mock.push_response(Ok(Bytes::from_static(&[0x50, 0x02])));
/// // Script a positive response to SecurityAccess RequestSeed
/// mock.push_response(Ok(Bytes::from_static(&[0x67, 0x01, 0x12, 0x34, 0x56, 0x78])));
/// // Script a positive response to SecurityAccess SendKey
/// mock.push_response(Ok(Bytes::from_static(&[0x67, 0x02])));
/// ```
///
/// Responses are consumed FIFO. If no responses remain when a request is made,
/// the mock returns a timeout error.
///
/// All requests are recorded and can be inspected via [`MockTransport::requests`].
#[derive(Debug, Clone)]
pub struct MockTransport {
    inner: Arc<Mutex<MockState>>,
}

#[derive(Debug)]
struct MockState {
    connected: bool,
    responses: Vec<Result<Bytes, CanaryError>>,
    requests: Vec<Bytes>,
    adapter_info: AdapterInfo,
}

impl MockTransport {
    /// Create a new mock transport with no scripted responses.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MockState {
                connected: true,
                responses: Vec::new(),
                requests: Vec::new(),
                adapter_info: AdapterInfo {
                    name: "Mock Adapter".into(),
                    connection_type: ConnectionType::Wifi {
                        address: "192.168.4.1".parse::<IpAddr>().unwrap(),
                        port: 6801,
                    },
                    firmware_version: Some("1.0.0-test".into()),
                    identifier: Some("MOCK-001".into()),
                },
            })),
        }
    }

    /// Push a scripted response (consumed FIFO on next `send_receive`).
    pub fn push_response(&self, response: Result<Bytes, CanaryError>) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).responses.push(response);
    }

    /// Push a positive UDS response from raw bytes.
    pub fn push_ok(&self, data: &[u8]) {
        self.push_response(Ok(Bytes::copy_from_slice(data)));
    }

    /// Push a UDS negative response (0x7F service NRC).
    pub fn push_nrc(&self, service: u8, nrc: u8) {
        self.push_response(Ok(Bytes::from(vec![0x7F, service, nrc])));
    }

    /// Push an adapter-level error.
    pub fn push_error(&self, err: CanaryError) {
        self.push_response(Err(err));
    }

    /// Push `n` identical positive responses.
    pub fn push_ok_n(&self, data: &[u8], n: usize) {
        for _ in 0..n {
            self.push_ok(data);
        }
    }

    /// Get a clone of all recorded requests.
    pub fn requests(&self) -> Vec<Bytes> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).requests.clone()
    }

    /// Get the number of recorded requests.
    pub fn request_count(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).requests.len()
    }

    /// Get the number of remaining scripted responses.
    pub fn remaining_responses(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).responses.len()
    }

    /// Force the mock into connected or disconnected state.
    pub fn set_connected(&self, connected: bool) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).connected = connected;
    }
}

impl Default for MockTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for MockTransport {
    async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError> {
        let state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Ok(vec![state.adapter_info.clone()])
    }

    async fn connect(&mut self) -> Result<(), CanaryError> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).connected = true;
        Ok(())
    }

    async fn disconnect(&mut self) -> Result<(), CanaryError> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).connected = false;
        Ok(())
    }

    fn is_connected(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).connected
    }

    async fn send_receive(
        &self,
        request: &Bytes,
        _timeout: Duration,
    ) -> Result<Bytes, CanaryError> {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        state.requests.push(request.clone());
        if state.responses.is_empty() {
            return Err(CanaryError::Timeout { timeout_ms: 5000 });
        }
        state.responses.remove(0)
    }

    async fn send(&self, request: &Bytes) -> Result<(), CanaryError> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).requests.push(request.clone());
        Ok(())
    }

    async fn receive(&self, _timeout: Duration) -> Result<Bytes, CanaryError> {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if state.responses.is_empty() {
            return Err(CanaryError::Timeout { timeout_ms: 5000 });
        }
        state.responses.remove(0)
    }

    fn adapter_info(&self) -> Option<&AdapterInfo> {
        // Cannot return a reference to data behind a Mutex; return None.
        // Use discover() or requests() for inspection.
        None
    }
}

// ---------------------------------------------------------------------------
// Test fixtures
// ---------------------------------------------------------------------------

/// Build a test [`EcuId`] for the given engine family.
pub fn test_ecu_id(engine_family: EngineFamily) -> EcuId {
    EcuId {
        engine_family,
        platform: Platform::GSeries,
        hw_part_number: "8631711".into(),
        sw_version: "1.0.0-test".into(),
        raw_ident: vec![0x01, 0x02, 0x03, 0x04],
    }
}

/// Build a calibration buffer filled with `fill_byte`, sized for the given engine family.
pub fn test_calibration_data(engine_family: EngineFamily, fill_byte: u8) -> Vec<u8> {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let cal = map.calibration_sector().expect("no calibration sector");
    vec![fill_byte; cal.size as usize]
}

/// Compute the expected tune data size for a given write type and engine family.
///
/// Mirrors the logic in `write_plan_for` so test helpers stay consistent.
pub fn expected_write_size(engine_family: EngineFamily, write_type: WriteType) -> usize {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let cal = map.calibration_sector().expect("no calibration sector");
    match write_type {
        WriteType::Map | WriteType::StockMap | WriteType::StockEraseUnlock | WriteType::StockKeepUnlock => {
            cal.size as usize
        }
        WriteType::Full | WriteType::Long => {
            if let Some(program) = map.program_sector() {
                (cal.size + program.size) as usize
            } else {
                (map.flash_start + map.flash_size - cal.start) as usize
            }
        }
    }
}

/// Build a calibration buffer for the given engine family with a valid VIN at `vin_offset`.
pub fn test_calibration_with_vin(
    engine_family: EngineFamily,
    vin: &str,
    vin_offset: usize,
) -> Vec<u8> {
    let mut data = test_calibration_data(engine_family, 0x00);
    if vin_offset + vin.len() <= data.len() {
        data[vin_offset..vin_offset + vin.len()].copy_from_slice(vin.as_bytes());
    }
    data
}

/// Script the mock transport for a successful flash sequence (B58 MG1).
///
/// Scripts: enter_session ok, security_access (seed + key) ok,
/// request_download ok, N transfer_data blocks ok, transfer_exit ok.
pub fn script_successful_flash(mock: &MockTransport, engine_family: EngineFamily) {
    script_successful_flash_for_write(mock, engine_family, WriteType::Map);
}

/// Script the SecurityAccess (0x27) exchange for a flash, matching how
/// `flash_ecu` routes it. MG1/MD1 use supplier-level (0x11/0x12) and the
/// already-unlocked path (RequestSeed only, zero seed, no key sent); other
/// families use programming-level (0x01/0x02) seed+key.
fn script_security_access(mock: &MockTransport, ecu_type: EcuType) {
    if matches!(ecu_type, EcuType::Mg1 | EcuType::Md1) {
        // Supplier-level RequestSeed → all-zero seed = already unlocked.
        mock.push_ok(&[0x67, 0x11, 0, 0, 0, 0, 0, 0, 0, 0]);
    } else {
        // Programming-level RequestSeed (seed) + SendKey (accepted).
        mock.push_ok(&[0x67, 0x01, 0x12, 0x34, 0x56, 0x78]);
        mock.push_ok(&[0x67, 0x02]);
    }
}

/// Script the mock transport for a successful flash sequence for the requested write type.
pub fn script_successful_flash_for_write(
    mock: &MockTransport,
    engine_family: EngineFamily,
    write_type: WriteType,
) {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let size = expected_write_size(engine_family, write_type);
    let transfer_size = map.transfer_size as usize;

    // MG1/MD1 ECUs compress data before transfer — compute actual transfer size
    let actual_transfer_size = if ecu_type.supports_compressed_transfer() {
        let dummy_data = vec![0u8; size];
        apex_compress::compress(&dummy_data)
            .map(|c| c.len())
            .unwrap_or(size)
    } else {
        size
    };
    let total_blocks = actual_transfer_size.div_ceil(transfer_size);

    // Pre-flash coding read (NRC 0x31 = request out of range, no coding data)
    mock.push_nrc(0x22, 0x31);
    // DiagnosticSessionControl positive response (0x50 + sub)
    mock.push_ok(&[0x50, 0x02]);
    // SecurityAccess (0x27), routed by ECU type.
    script_security_access(mock, ecu_type);
    // Erase memory routine response (RoutineControl positive)
    mock.push_ok(&[0x71, 0x01, 0xFF, 0x00]);
    // RequestDownload positive response (0x74 + length format)
    let max_block_len = transfer_size + 2; // SID + block counter
    mock.push_ok(&[0x74, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
    // TransferData blocks — echo the correct incrementing block counter per ISO 14229
    for i in 0..total_blocks {
        let block_counter = ((i + 1) % 256) as u8;
        mock.push_ok(&[0x76, block_counter]);
    }
    // RequestTransferExit
    mock.push_ok(&[0x77]);
    // Post-flash: enter default session
    mock.push_ok(&[0x50, 0x01]);
    // Post-flash: clear DTCs
    mock.push_ok(&[0x54]);
}

/// Script the mock transport for a successful **resumed** flash (erase skipped).
///
/// Use this when testing flash resume after an interrupted write. The mock is
/// scripted without the erase routine response: session, security, download,
/// transfer blocks, and transfer exit only.
pub fn script_successful_flash_resume(mock: &MockTransport, engine_family: EngineFamily) {
    script_successful_flash_resume_for_write(mock, engine_family, WriteType::Map);
}

/// Script the mock for a resumed flash with a specific write type (erase skipped).
pub fn script_successful_flash_resume_for_write(
    mock: &MockTransport,
    engine_family: EngineFamily,
    write_type: WriteType,
) {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let size = expected_write_size(engine_family, write_type);
    let transfer_size = map.transfer_size as usize;

    let actual_transfer_size = if ecu_type.supports_compressed_transfer() {
        let dummy_data = vec![0u8; size];
        apex_compress::compress(&dummy_data)
            .map(|c| c.len())
            .unwrap_or(size)
    } else {
        size
    };
    let total_blocks = actual_transfer_size.div_ceil(transfer_size);

    // Pre-flash coding read (NRC 0x31 = request out of range, no coding data)
    mock.push_nrc(0x22, 0x31);
    // DiagnosticSessionControl positive response
    mock.push_ok(&[0x50, 0x02]);
    // SecurityAccess (0x27), routed by ECU type.
    script_security_access(mock, ecu_type);
    // NO erase routine response — erase is skipped on resume
    // RequestDownload positive response
    let max_block_len = transfer_size + 2;
    mock.push_ok(&[0x74, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
    // TransferData blocks — echo correct incrementing block counter
    for i in 0..total_blocks {
        let block_counter = ((i + 1) % 256) as u8;
        mock.push_ok(&[0x76, block_counter]);
    }
    // RequestTransferExit
    mock.push_ok(&[0x77]);
    // Post-flash: enter default session
    mock.push_ok(&[0x50, 0x01]);
    // Post-flash: clear DTCs
    mock.push_ok(&[0x54]);
}

/// Convert recorded UDS requests into normalized step strings.
pub fn uds_trace_steps(requests: &[Bytes]) -> Vec<String> {
    requests
        .iter()
        .map(|req| {
            if req.is_empty() {
                return "EMPTY".to_string();
            }
            match req[0] {
                0x10 => format!("10:{:02X}", req.get(1).copied().unwrap_or(0x00)),
                0x27 => format!("27:{:02X}", req.get(1).copied().unwrap_or(0x00)),
                0x31 => {
                    let sub = req.get(1).copied().unwrap_or(0x00);
                    let rid_hi = req.get(2).copied().unwrap_or(0x00);
                    let rid_lo = req.get(3).copied().unwrap_or(0x00);
                    format!("31:{sub:02X}:{rid_hi:02X}{rid_lo:02X}")
                }
                0x34 => {
                    // RequestDownload (ISO 14229-1): 0x34 DFI ALFI [addr...] [len...]
                    // We normalize to "34:<addr>:<size>".
                    if req.len() >= 11 && req.get(2).copied().unwrap_or(0x00) == 0x44 {
                        let addr = u32::from_be_bytes([req[3], req[4], req[5], req[6]]);
                        let size = u32::from_be_bytes([req[7], req[8], req[9], req[10]]);
                        format!("34:{addr:08X}:{size:08X}")
                    } else if req.len() >= 10 && req.get(1).copied().unwrap_or(0x00) == 0x44 {
                        // Historical/buggy format without DFI: 0x34 ALFI [addr...] [len...]
                        let addr = u32::from_be_bytes([req[2], req[3], req[4], req[5]]);
                        let size = u32::from_be_bytes([req[6], req[7], req[8], req[9]]);
                        format!("34:{addr:08X}:{size:08X}")
                    } else {
                        "34:SHORT".into()
                    }
                }
                0x36 => "36".into(),
                0x37 => "37".into(),
                0x11 => format!("11:{:02X}", req.get(1).copied().unwrap_or(0x00)),
                sid => format!("{sid:02X}"),
            }
        })
        .collect()
}

/// Build the expected normalized UDS sequence for a flash flow.
pub fn expected_flash_trace(
    engine_family: EngineFamily,
    write_type: WriteType,
    reset_after_flash: bool,
) -> Vec<String> {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let cal = map.calibration_sector().expect("no calibration sector");
    let uncompressed_size = expected_write_size(engine_family, write_type);
    let uds_addr = cal.uds_address();

    let download_size = if ecu_type.supports_compressed_transfer() {
        let dummy_data = vec![0u8; uncompressed_size];
        apex_compress::compress(&dummy_data)
            .map(|c| c.len() as u32)
            .unwrap_or(uncompressed_size as u32)
    } else {
        uncompressed_size as u32
    };
    let total_blocks = (download_size as usize).div_ceil(map.transfer_size as usize);

    // MG1/MD1 use supplier-level (0x11) RequestSeed via the already-unlocked
    // path (no key sent); other families do programming-level (0x01/0x02).
    let security_steps: Vec<String> = if matches!(ecu_type, EcuType::Mg1 | EcuType::Md1) {
        vec!["27:11".to_string()]
    } else {
        vec!["27:01".to_string(), "27:02".to_string()]
    };

    let mut steps = vec!["22".to_string(), "10:02".to_string()];
    steps.extend(security_steps);
    steps.extend([
        format!(
            "31:01:{:02X}{:02X}",
            (apex_common::ecu_type::routines::ERASE_MEMORY >> 8) as u8,
            apex_common::ecu_type::routines::ERASE_MEMORY as u8
        ),
        format!("34:{uds_addr:08X}:{download_size:08X}"),
    ]);
    for _ in 0..total_blocks {
        steps.push("36".to_string());
    }
    steps.push("37".to_string());
    // Post-flash sequence
    steps.push("10:01".to_string()); // enter default session
    steps.push("14".to_string()); // clear DTCs
    if reset_after_flash {
        steps.push("11:01".to_string());
    }
    steps
}

/// Script the mock transport for a successful backup sequence.
pub fn script_successful_backup(mock: &MockTransport, engine_family: EngineFamily) {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let cal = map.calibration_sector().expect("no calibration sector");
    let transfer_size = map.transfer_size as usize;
    let total_blocks = (cal.size as usize).div_ceil(transfer_size);

    // RequestUpload positive response
    let max_block_len = transfer_size + 2; // SID + block counter
    mock.push_ok(&[0x75, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
    // TransferData blocks (read) — each returns correct block counter + data
    for i in 0..total_blocks {
        let block_counter = ((i + 1) % 256) as u8;
        let mut resp = vec![0x76, block_counter];
        resp.extend(vec![0xAB; transfer_size]);
        mock.push_response(Ok(Bytes::from(resp)));
    }
    // RequestTransferExit
    mock.push_ok(&[0x77]);
}

/// Script a successful **full-flash** upload (RequestUpload + N TransferData +
/// RequestTransferExit) covering the entire flash extent for the given family.
pub fn script_successful_full_backup(mock: &MockTransport, engine_family: EngineFamily) {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let transfer_size = map.transfer_size as usize;
    let total_blocks = (map.flash_size as usize).div_ceil(transfer_size);

    // RequestUpload positive response
    let max_block_len = transfer_size + 2; // SID + block counter
    mock.push_ok(&[0x75, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
    // TransferData blocks (read) — each returns correct block counter + data
    for i in 0..total_blocks {
        let block_counter = ((i + 1) % 256) as u8;
        let mut resp = vec![0x76, block_counter];
        resp.extend(vec![0xAB; transfer_size]);
        mock.push_response(Ok(Bytes::from(resp)));
    }
    // RequestTransferExit
    mock.push_ok(&[0x77]);
}

// ---------------------------------------------------------------------------
// TestProgressCallback
// ---------------------------------------------------------------------------

/// A simple progress callback that collects all events for test assertions.
pub struct TestProgressCallback {
    events: Arc<Mutex<Vec<ProgressEvent>>>,
}

impl TestProgressCallback {
    /// Create a new test progress callback.
    pub fn new() -> Self {
        Self {
            events: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Get a clone of all recorded progress events.
    pub fn events(&self) -> Vec<ProgressEvent> {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Get the number of recorded events.
    pub fn event_count(&self) -> usize {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

impl Default for TestProgressCallback {
    fn default() -> Self {
        Self::new()
    }
}

impl ProgressCallback for TestProgressCallback {
    fn on_progress(&self, event: ProgressEvent) {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).push(event);
    }
}
