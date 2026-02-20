//! C ABI exports for the apex ECU core library.
//!
//! This crate provides `extern "C"` functions callable from JNI (Android)
//! or any C-compatible FFI. Complex types cross the boundary as JSON strings.
//!
//! # Memory Management
//!
//! - Strings returned by `apex_*` functions are heap-allocated C strings.
//!   The caller MUST free them with `apex_free_string`.
//! - `ApexSession` objects are heap-allocated. The caller MUST free them
//!   with `apex_free_session`.
//! - Progress callbacks receive a C function pointer that is called from
//!   the Rust async runtime.
//!
//! # Thread Safety
//!
//! All functions are safe to call from any thread. The internal tokio
//! runtime handles async operations.

use std::ffi::{CStr, CString};
use std::net::IpAddr;
use std::os::raw::c_char;
use std::sync::Mutex;
use std::time::Duration;

use apex_common::{CanaryError, EcuId, EngineFamily};
use apex_transport::{AdapterInfo, Transport};
use apex_xdf::XdfRom;
use bytes::Bytes;

/// Runtime-selected adapter for FFI use.
///
/// Since [`Transport`] uses `async fn` (not dyn-compatible), we use an enum
/// with static dispatch instead of `Box<dyn Transport>`.
pub enum AdapterKind {
    /// WiFi / HSFZ adapter (e.g. 192.168.4.1).
    Wifi(apex_adapter::wifi::WifiAdapter),
    /// ENET (Ethernet-to-OBD) cable.
    Enet(apex_adapter::enet::EnetAdapter),
    /// FTDI / K+DCAN USB cable.
    Ftdi(apex_adapter::ftdi::FtdiAdapter),
}

macro_rules! delegate_transport {
    ($self:expr, $method:ident $(, $arg:expr)*) => {
        match $self {
            AdapterKind::Wifi(a) => a.$method($($arg),*).await,
            AdapterKind::Enet(a) => a.$method($($arg),*).await,
            AdapterKind::Ftdi(a) => a.$method($($arg),*).await,
        }
    };
}

impl Transport for AdapterKind {
    async fn discover(&self) -> Result<Vec<AdapterInfo>, CanaryError> {
        delegate_transport!(self, discover)
    }

    async fn connect(&mut self) -> Result<(), CanaryError> {
        delegate_transport!(self, connect)
    }

    async fn disconnect(&mut self) -> Result<(), CanaryError> {
        delegate_transport!(self, disconnect)
    }

    fn is_connected(&self) -> bool {
        match self {
            AdapterKind::Wifi(a) => a.is_connected(),
            AdapterKind::Enet(a) => a.is_connected(),
            AdapterKind::Ftdi(a) => a.is_connected(),
        }
    }

    async fn send_receive(&self, request: &Bytes, timeout: Duration) -> Result<Bytes, CanaryError> {
        delegate_transport!(self, send_receive, request, timeout)
    }

    async fn send(&self, request: &Bytes) -> Result<(), CanaryError> {
        delegate_transport!(self, send, request)
    }

    async fn receive(&self, timeout: Duration) -> Result<Bytes, CanaryError> {
        delegate_transport!(self, receive, timeout)
    }

    fn adapter_info(&self) -> Option<&AdapterInfo> {
        match self {
            AdapterKind::Wifi(a) => a.adapter_info(),
            AdapterKind::Enet(a) => a.adapter_info(),
            AdapterKind::Ftdi(a) => a.adapter_info(),
        }
    }
}

/// Opaque session handle holding connection state and the active adapter.
pub struct ApexSession {
    runtime: tokio::runtime::Runtime,
    xdf: Option<XdfRom>,
    ecu_id: Option<EcuId>,
    connected: bool,
    adapter_addr: Option<String>,
    adapter: Option<AdapterKind>,
}

impl ApexSession {
    /// Take the stored adapter and wrap it in a [`UdsClient`](apex_uds::UdsClient).
    ///
    /// Returns `None` if no adapter is connected. The adapter is moved out
    /// of the session; call [`restore_adapter`](Self::restore_adapter) to
    /// put it back after use.
    #[allow(dead_code)]
    fn take_uds_client(&mut self) -> Option<apex_uds::UdsClient<AdapterKind>> {
        self.adapter.take().map(apex_uds::UdsClient::new)
    }

    /// Return a [`UdsClient`](apex_uds::UdsClient)'s transport back into the session.
    #[allow(dead_code)]
    fn restore_adapter(&mut self, uds: apex_uds::UdsClient<AdapterKind>) {
        self.adapter = Some(uds.into_transport());
    }
}

/// Progress callback function pointer type.
pub type ProgressCallback = extern "C" fn(phase: *const c_char, percent: f32, detail: *const c_char);

static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn set_error(msg: String) {
    if let Ok(mut guard) = LAST_ERROR.lock() {
        *guard = Some(msg);
    }
}

fn to_cstring(s: &str) -> *mut c_char {
    CString::new(s).unwrap_or_default().into_raw()
}

fn to_json_cstring<T: serde::Serialize>(val: &T) -> *mut c_char {
    match serde_json::to_string(val) {
        Ok(json) => to_cstring(&json),
        Err(e) => {
            set_error(format!("JSON serialization failed: {e}"));
            std::ptr::null_mut()
        }
    }
}

fn from_cstr(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().ok().map(|s| s.to_string())
}

fn parse_engine_family(s: &str) -> Option<EngineFamily> {
    match s {
        "B58" | "b58" => Some(EngineFamily::B58),
        "N54" | "n54" => Some(EngineFamily::N54),
        "N55" | "n55" => Some(EngineFamily::N55),
        "S55" | "s55" => Some(EngineFamily::S55),
        "S58" | "s58" => Some(EngineFamily::S58),
        "S63" | "s63" => Some(EngineFamily::S63),
        "N13" | "n13" => Some(EngineFamily::N13),
        "B48Gen2" | "b48gen2" => Some(EngineFamily::B48Gen2),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Session lifecycle
// ---------------------------------------------------------------------------

/// Create a new apex session with an async runtime.
#[no_mangle]
pub extern "C" fn apex_create_session() -> *mut ApexSession {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            set_error(format!("Failed to create runtime: {e}"));
            return std::ptr::null_mut();
        }
    };

    Box::into_raw(Box::new(ApexSession {
        runtime,
        xdf: None,
        ecu_id: None,
        connected: false,
        adapter_addr: None,
        adapter: None,
    }))
}

/// Free a session and its resources.
///
/// # Safety
/// `session` must be a valid pointer from `apex_create_session`.
#[no_mangle]
pub unsafe extern "C" fn apex_free_session(session: *mut ApexSession) {
    if !session.is_null() {
        drop(Box::from_raw(session));
    }
}

/// Free a string returned by any `apex_*` function.
///
/// # Safety
/// `ptr` must be a valid pointer from a `apex_*` function or null.
#[no_mangle]
pub unsafe extern "C" fn apex_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}

// ---------------------------------------------------------------------------
// XDF loading
// ---------------------------------------------------------------------------

/// Load an XDF file for the given ROM.
///
/// Returns 0 on success, -1 on error.
///
/// # Safety
/// `session` and `path` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn apex_load_xdf(
    session: *mut ApexSession,
    path: *const c_char,
) -> i32 {
    if session.is_null() {
        set_error("null session".into());
        return -1;
    }
    let session = &mut *session;
    let path = match from_cstr(path) {
        Some(p) => p,
        None => {
            set_error("null XDF path".into());
            return -1;
        }
    };

    match apex_xdf::parse_xdf_file(&path) {
        Ok(xdf) => {
            tracing::info!("Loaded XDF: {} tables from {}", xdf.table_count(), path);
            session.xdf = Some(xdf);
            0
        }
        Err(e) => {
            set_error(format!("Failed to load XDF: {e}"));
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// ECU identification
// ---------------------------------------------------------------------------

/// Get detected ECU info as JSON string.
///
/// # Safety
/// `session` must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_get_ecu_info(session: *mut ApexSession) -> *mut c_char {
    if session.is_null() {
        set_error("null session".into());
        return std::ptr::null_mut();
    }
    let session = &*session;
    match &session.ecu_id {
        Some(ecu_id) => to_json_cstring(ecu_id),
        None => to_cstring("null"),
    }
}

/// Set the engine family for this session (used before hardware connection).
///
/// # Safety
/// `session` and `family` must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_set_engine_family(
    session: *mut ApexSession,
    family: *const c_char,
) -> i32 {
    if session.is_null() {
        set_error("null session".into());
        return -1;
    }
    let session = &mut *session;
    let family_str = match from_cstr(family) {
        Some(f) => f,
        None => {
            set_error("null engine family".into());
            return -1;
        }
    };

    let engine_family = match parse_engine_family(&family_str) {
        Some(f) => f,
        None => {
            set_error(format!("Unknown engine family: {family_str}"));
            return -1;
        }
    };

    session.ecu_id = Some(EcuId {
        engine_family,
        platform: apex_common::Platform::FSeries,
        hw_part_number: String::new(),
        sw_version: String::new(),
        raw_ident: Vec::new(),
    });
    0
}

// ---------------------------------------------------------------------------
// Flash options
// ---------------------------------------------------------------------------

/// Get available flash options for the loaded XDF as JSON.
///
/// Returns a JSON array of table names grouped by category.
///
/// # Safety
/// `session` must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_get_flash_options(session: *mut ApexSession) -> *mut c_char {
    if session.is_null() {
        set_error("null session".into());
        return std::ptr::null_mut();
    }
    let session = &*session;
    match &session.xdf {
        Some(xdf) => {
            let categories: Vec<_> = xdf
                .header
                .categories
                .iter()
                .map(|c| {
                    serde_json::json!({
                        "index": c.index,
                        "name": c.name,
                    })
                })
                .collect();
            to_json_cstring(&categories)
        }
        None => {
            set_error("No XDF loaded".into());
            std::ptr::null_mut()
        }
    }
}

/// Apply flash options to calibration data.
///
/// `cal_data` is a pointer to the calibration buffer.
/// `cal_len` is its length.
/// `options_json` is a JSON array of FlashOption objects.
///
/// Returns 0 on success, -1 on error.
///
/// # Safety
/// All pointers must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_apply_flash_options(
    session: *mut ApexSession,
    cal_data: *mut u8,
    cal_len: usize,
    options_json: *const c_char,
) -> i32 {
    if session.is_null() {
        set_error("null session".into());
        return -1;
    }
    if cal_data.is_null() {
        set_error("null calibration data pointer".into());
        return -1;
    }
    let session = &*session;
    let json_str = match from_cstr(options_json) {
        Some(s) => s,
        None => {
            set_error("null options JSON".into());
            return -1;
        }
    };

    let options: Vec<apex_flash::options::FlashOption> = match serde_json::from_str(&json_str) {
        Ok(o) => o,
        Err(e) => {
            set_error(format!("Failed to parse options JSON: {e}"));
            return -1;
        }
    };

    let cal = std::slice::from_raw_parts_mut(cal_data, cal_len);

    let ecu_id = match &session.ecu_id {
        Some(id) => id,
        None => {
            set_error("No ECU ID set".into());
            return -1;
        }
    };

    match &session.xdf {
        Some(xdf) => {
            match apex_flash::patch::apply_options_with_xdf(cal, &options, ecu_id, xdf, 0) {
                Ok(_patches) => 0,
                Err(e) => {
                    set_error(format!("Patch failed: {e}"));
                    -1
                }
            }
        }
        None => {
            set_error("No XDF loaded; cannot apply options".into());
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Compression
// ---------------------------------------------------------------------------

/// Compress data with NRV2B at level 5.
///
/// Returns a pointer to compressed data. The caller receives ownership
/// and must free it with `apex_free_compressed`.
/// `out_len` is set to the compressed length.
///
/// # Safety
/// All pointers must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_compress_nrv2b(
    data: *const u8,
    data_len: usize,
    out_len: *mut usize,
) -> *mut u8 {
    if data.is_null() || out_len.is_null() {
        set_error("null data or out_len pointer".into());
        return std::ptr::null_mut();
    }
    let input = std::slice::from_raw_parts(data, data_len);
    match apex_compress::compress(input) {
        Ok(compressed) => {
            *out_len = compressed.len();
            let mut boxed = compressed.into_boxed_slice();
            let ptr = boxed.as_mut_ptr();
            std::mem::forget(boxed);
            ptr
        }
        Err(e) => {
            set_error(format!("Compression failed: {e}"));
            *out_len = 0;
            std::ptr::null_mut()
        }
    }
}

/// Free compressed data returned by `apex_compress_nrv2b`.
///
/// # Safety
/// `ptr` must be from `apex_compress_nrv2b` or null.
#[no_mangle]
pub unsafe extern "C" fn apex_free_compressed(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(Vec::from_raw_parts(ptr, len, len));
    }
}

// ---------------------------------------------------------------------------
// Adapter connection
// ---------------------------------------------------------------------------

/// Connect to an OBD adapter (WiFi) by IP address and port.
///
/// The connected adapter is stored in the session for subsequent UDS
/// operations (flash, backup, metrics, etc.).
///
/// Returns 0 on success, -1 on error.
///
/// # Safety
/// `session` and `addr` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn apex_connect_adapter(
    session: *mut ApexSession,
    addr: *const c_char,
    port: u16,
) -> i32 {
    if session.is_null() {
        set_error("null session".into());
        return -1;
    }
    let session = &mut *session;
    let addr_str = match from_cstr(addr) {
        Some(a) => a,
        None => { set_error("null adapter address".into()); return -1; }
    };
    session.adapter_addr = Some(format!("{addr_str}:{port}"));

    let ip_addr = match addr_str.parse::<IpAddr>() {
        Ok(a) => a,
        Err(_) => {
            set_error(format!("Invalid adapter address: {addr_str}"));
            return -1;
        }
    };

    let mut adapter = AdapterKind::Wifi(
        apex_adapter::wifi::WifiAdapter::new_with(ip_addr).with_port(port),
    );
    let result = session.runtime.block_on(async { adapter.connect().await });

    match result {
        Ok(()) => {
            session.adapter = Some(adapter);
            session.connected = true;
            0
        }
        Err(e) => { set_error(format!("Connection failed: {e}")); -1 }
    }
}

/// Disconnect from the OBD adapter and release its resources.
///
/// # Safety
/// `session` must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_disconnect_adapter(session: *mut ApexSession) -> i32 {
    if session.is_null() {
        set_error("null session".into());
        return -1;
    }
    let session = &mut *session;
    if let Some(mut adapter) = session.adapter.take() {
        let _ = session.runtime.block_on(async { adapter.disconnect().await });
    }
    session.connected = false;
    session.adapter_addr = None;
    0
}

/// Check if the adapter is connected. Returns 1 if connected, 0 otherwise.
///
/// # Safety
/// `session` must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_is_connected(session: *mut ApexSession) -> i32 {
    if session.is_null() {
        set_error("null session".into());
        return -1;
    }
    if (*session).connected { 1 } else { 0 }
}

// ---------------------------------------------------------------------------
// ROM database
// ---------------------------------------------------------------------------

/// Lookup a ROM definition by engine family and SW version.
/// Returns JSON string with ROM info, or null if not found.
///
/// # Safety
/// All pointers must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_lookup_rom(
    engine_family: *const c_char,
    sw_version: *const c_char,
) -> *mut c_char {
    let family_str = match from_cstr(engine_family) {
        Some(f) => f,
        None => { set_error("null engine family".into()); return std::ptr::null_mut(); }
    };
    let sw = match from_cstr(sw_version) {
        Some(s) => s,
        None => { set_error("null sw version".into()); return std::ptr::null_mut(); }
    };

    let family = match parse_engine_family(&family_str) {
        Some(f) => f,
        None => { set_error(format!("Unknown engine family: {family_str}")); return std::ptr::null_mut(); }
    };

    match apex_common::rom_db::lookup_by_strings(family, "MATCH_ANY", &sw) {
        Some(rom) => {
            let info = serde_json::json!({
                "ecu_type": format!("{}", rom.ecu_type),
                "flash_size": rom.memory_map.flash_size,
                "block_size": rom.memory_map.block_size,
                "transfer_size": rom.memory_map.transfer_size,
                "notes": rom.notes,
            });
            to_json_cstring(&info)
        }
        None => { set_error(format!("ROM not found: {family_str}/{sw}")); std::ptr::null_mut() }
    }
}

/// Get the total number of ROM definitions in the database.
#[no_mangle]
pub extern "C" fn apex_rom_count() -> i32 {
    apex_common::rom_db::rom_count() as i32
}

// ---------------------------------------------------------------------------
// Error reporting
// ---------------------------------------------------------------------------

/// Get the last error message, or null if no error.
///
/// The caller must free the returned string with `apex_free_string`.
#[no_mangle]
pub extern "C" fn apex_get_last_error() -> *mut c_char {
    match LAST_ERROR.lock() {
        Ok(mut guard) => match guard.take() {
            Some(msg) => to_cstring(&msg),
            None => std::ptr::null_mut(),
        },
        Err(_) => to_cstring("error state corrupted (mutex poisoned)"),
    }
}

// ---------------------------------------------------------------------------
// Version info
// ---------------------------------------------------------------------------

/// Get the apex library version string.
#[no_mangle]
pub extern "C" fn apex_version() -> *mut c_char {
    to_cstring(env!("CARGO_PKG_VERSION"))
}

/// Check if the library is operational (smoke test).
#[no_mangle]
pub extern "C" fn apex_health_check() -> i32 {
    1 // healthy
}

// ── MHD+ Menu System ──────────────────────────────────────────────────────

/// Enter the MHD+ menu system. Returns the initial menu state as JSON.
///
/// The caller is responsible for sending UDS commands (CEL blink, tach override)
/// based on the returned state.
///
/// # Safety
///
/// `session` must be a valid pointer returned by `apex_create_session`.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_enter(session: *mut ApexSession) -> *mut c_char {
    if session.is_null() {
        set_error("null session".into());
        return std::ptr::null_mut();
    }
    let session = &*session;
    let slot_count = session
        .ecu_id
        .as_ref()
        .map(|id| apex_common::multimap_capability(id.engine_family).map_slot_count)
        .unwrap_or(4);
    let state = apex_common::MenuState::idle(slot_count);
    let state = apex_common::menu_transition(&state, apex_common::MenuEvent::Enter);
    to_json_cstring(&state)
}

/// Advance the menu to the next page. Returns updated state as JSON.
///
/// # Safety
///
/// `state_json` must be a valid C string of the current menu state JSON.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_next_page(state_json: *const c_char) -> *mut c_char {
    let Some(json) = from_cstr(state_json) else {
        set_error("null state".into());
        return std::ptr::null_mut();
    };
    let Ok(state) = serde_json::from_str::<apex_common::MenuState>(&json) else {
        set_error("invalid menu state JSON".into());
        return std::ptr::null_mut();
    };
    let next = apex_common::menu_transition(&state, apex_common::MenuEvent::NextPage);
    to_json_cstring(&next)
}

/// Move selection up within the current page. Returns updated state as JSON.
///
/// # Safety
///
/// `state_json` must be a valid C string of the current menu state JSON.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_select_up(state_json: *const c_char) -> *mut c_char {
    let Some(json) = from_cstr(state_json) else {
        set_error("null state".into());
        return std::ptr::null_mut();
    };
    let Ok(state) = serde_json::from_str::<apex_common::MenuState>(&json) else {
        set_error("invalid menu state JSON".into());
        return std::ptr::null_mut();
    };
    let next = apex_common::menu_transition(&state, apex_common::MenuEvent::SelectUp);
    to_json_cstring(&next)
}

/// Move selection down within the current page. Returns updated state as JSON.
///
/// # Safety
///
/// `state_json` must be a valid C string of the current menu state JSON.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_select_down(state_json: *const c_char) -> *mut c_char {
    let Some(json) = from_cstr(state_json) else {
        set_error("null state".into());
        return std::ptr::null_mut();
    };
    let Ok(state) = serde_json::from_str::<apex_common::MenuState>(&json) else {
        set_error("invalid menu state JSON".into());
        return std::ptr::null_mut();
    };
    let next = apex_common::menu_transition(&state, apex_common::MenuEvent::SelectDown);
    to_json_cstring(&next)
}

/// Confirm current selection and exit the menu. Returns final state as JSON.
///
/// The caller should apply the selection (switch map, set flap mode, etc.)
/// and clear CEL/tach overrides based on the confirmed state.
///
/// # Safety
///
/// `state_json` must be a valid C string of the current menu state JSON.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_confirm(state_json: *const c_char) -> *mut c_char {
    let Some(json) = from_cstr(state_json) else {
        set_error("null state".into());
        return std::ptr::null_mut();
    };
    let Ok(state) = serde_json::from_str::<apex_common::MenuState>(&json) else {
        set_error("invalid menu state JSON".into());
        return std::ptr::null_mut();
    };
    let next = apex_common::menu_transition(&state, apex_common::MenuEvent::Confirm);
    to_json_cstring(&next)
}

/// Get the CEL blink pattern for the current menu page as JSON.
///
/// Returns a JSON object with `blink_count`, `blink_interval_ms`, `cycle_pause_ms`.
///
/// # Safety
///
/// `page_json` must be a valid C string containing a MenuPage JSON value.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_cel_pattern(page_json: *const c_char) -> *mut c_char {
    let Some(json) = from_cstr(page_json) else {
        set_error("null page".into());
        return std::ptr::null_mut();
    };
    let Ok(page) = serde_json::from_str::<apex_common::MenuPage>(&json) else {
        set_error("invalid menu page JSON".into());
        return std::ptr::null_mut();
    };
    let pattern = apex_common::cel_pattern_for_page(page);
    to_json_cstring(&pattern)
}

/// Get the RPM needle value for a given page and selection.
///
/// Returns the RPM as a u16 value (e.g. 1000 = Map 1, 2000 = Map 2).
#[no_mangle]
pub extern "C" fn apex_menu_rpm_for_selection(page: u8, selection: u8) -> u16 {
    let menu_page = match page {
        0 => apex_common::MenuPage::MapSwitch,
        1 => apex_common::MenuPage::ExhaustFlap,
        2 => apex_common::MenuPage::EthanolView,
        _ => return 0,
    };
    apex_common::rpm_for_selection(menu_page, selection)
}

// ---------------------------------------------------------------------------
// Write type detection
// ---------------------------------------------------------------------------

/// Detect the write type for tune data and return pre-flash warnings as JSON.
///
/// Uses the session's engine family to resolve the ECU memory map, then
/// detects whether the tune data is a Map, Long, or Full write based on size.
/// Returns a JSON string with `write_type`, `charger_recommended`,
/// `estimated_duration`, and `user_instructions`.
///
/// Returns null on error (check `apex_get_last_error`).
///
/// # Safety
///
/// - `session` must be a valid pointer from `apex_create_session` with
///   an engine family set via `apex_set_engine_family`.
/// - `tune_data` must point to `tune_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn apex_detect_write_type(
    session: *mut ApexSession,
    tune_data: *const u8,
    tune_len: usize,
) -> *mut c_char {
    if session.is_null() {
        set_error("null session".into());
        return std::ptr::null_mut();
    }
    if tune_data.is_null() {
        set_error("null tune data pointer".into());
        return std::ptr::null_mut();
    }
    let session = &*session;

    let ecu_id = match &session.ecu_id {
        Some(id) => id,
        None => {
            set_error("No ECU ID set; call apex_set_engine_family first".into());
            return std::ptr::null_mut();
        }
    };

    let ecu_type = apex_common::EcuType::from_engine_family(ecu_id.engine_family);
    let memory_map = ecu_type.memory_map();

    let write_type = match apex_flash::detect_write_type(tune_len, &memory_map) {
        Some(wt) => wt,
        None => {
            set_error(format!(
                "Tune data size {} does not match any known write type for {}",
                tune_len, ecu_id.engine_family
            ));
            return std::ptr::null_mut();
        }
    };

    let warnings = apex_flash::pre_flash_warnings(write_type);

    let result = serde_json::json!({
        "write_type": write_type,
        "charger_recommended": warnings.charger_recommended,
        "estimated_duration": warnings.estimated_duration,
        "user_instructions": warnings.user_instructions,
    });

    to_json_cstring(&result)
}

// ── Live Adjustments ──────────────────────────────────────────────────────

/// Switch map slot from the app (phone-triggered, no menu involved).
///
/// Returns 0 on success, -1 on error.
///
/// # Safety
///
/// `session` must be a valid pointer returned by `apex_create_session`.
#[no_mangle]
pub unsafe extern "C" fn apex_switch_map(session: *mut ApexSession, slot: u8) -> i32 {
    if session.is_null() {
        set_error("null session".into());
        return -1;
    }
    let session = &mut *session;
    let engine_family = match session.ecu_id.as_ref() {
        Some(id) => id.engine_family,
        None => {
            set_error("no ECU ID set".into());
            return -1;
        }
    };
    let uds = match session.take_uds_client() {
        Some(c) => c,
        None => {
            set_error("no adapter connected".into());
            return -1;
        }
    };
    let result = session
        .runtime
        .block_on(apex_uds::live_adjust::app_switch_map(&uds, slot, engine_family));
    session.restore_adapter(uds);
    match result {
        Ok(()) => 0,
        Err(e) => {
            set_error(format!("map switch failed: {e}"));
            -1
        }
    }
}

/// Execute the UDS commands implied by a menu state transition.
///
/// Takes the old and new menu state as JSON strings, compares them, and
/// sends the appropriate UDS commands. Returns a JSON string describing
/// the actions taken and any warnings. The caller must free the returned
/// string with `apex_free_string`.
///
/// # Safety
///
/// `session`, `old_state_json`, and `new_state_json` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn apex_execute_menu_action(
    session: *mut ApexSession,
    old_state_json: *const c_char,
    new_state_json: *const c_char,
) -> *mut c_char {
    if session.is_null() {
        set_error("null session".into());
        return std::ptr::null_mut();
    }
    let session = &mut *session;

    let old_json = match from_cstr(old_state_json) {
        Some(s) => s,
        None => {
            set_error("null old_state_json".into());
            return std::ptr::null_mut();
        }
    };
    let new_json = match from_cstr(new_state_json) {
        Some(s) => s,
        None => {
            set_error("null new_state_json".into());
            return std::ptr::null_mut();
        }
    };

    let old_state: apex_common::MenuState = match serde_json::from_str(&old_json) {
        Ok(s) => s,
        Err(e) => {
            set_error(format!("invalid old_state JSON: {e}"));
            return std::ptr::null_mut();
        }
    };
    let new_state: apex_common::MenuState = match serde_json::from_str(&new_json) {
        Ok(s) => s,
        Err(e) => {
            set_error(format!("invalid new_state JSON: {e}"));
            return std::ptr::null_mut();
        }
    };

    let engine_family = match session.ecu_id.as_ref() {
        Some(id) => id.engine_family,
        None => {
            set_error("no ECU ID set".into());
            return std::ptr::null_mut();
        }
    };

    let uds = match session.take_uds_client() {
        Some(c) => c,
        None => {
            set_error("no adapter connected".into());
            return std::ptr::null_mut();
        }
    };

    let addresses = apex_uds::live_adjust::LiveAdjustAddressMap::default();
    let result = session.runtime.block_on(
        apex_uds::live_adjust::execute_menu_transition(
            &uds,
            &old_state,
            &new_state,
            &addresses,
            engine_family,
        ),
    );
    session.restore_adapter(uds);

    match result {
        Ok(r) => to_json_cstring(&r),
        Err(e) => {
            set_error(format!("menu action failed: {e}"));
            std::ptr::null_mut()
        }
    }
}

/// Read current live adjustment state from the ECU.
///
/// Returns a JSON string with `current_map_slot`, `exhaust_flap_mode`,
/// and `ethanol_content_percent`. The caller must free the returned string
/// with `apex_free_string`.
///
/// # Safety
///
/// `session` must be a valid pointer returned by `apex_create_session`.
#[no_mangle]
pub unsafe extern "C" fn apex_read_live_state(session: *mut ApexSession) -> *mut c_char {
    if session.is_null() {
        set_error("null session".into());
        return std::ptr::null_mut();
    }
    let session = &mut *session;

    let uds = match session.take_uds_client() {
        Some(c) => c,
        None => {
            set_error("no adapter connected".into());
            return std::ptr::null_mut();
        }
    };

    let addresses = apex_uds::live_adjust::LiveAdjustAddressMap::default();
    let result = session
        .runtime
        .block_on(apex_uds::live_adjust::read_live_state(&uds, &addresses));
    session.restore_adapter(uds);

    match result {
        Ok(state) => to_json_cstring(&state),
        Err(e) => {
            set_error(format!("read live state failed: {e}"));
            std::ptr::null_mut()
        }
    }
}

#[cfg(target_os = "android")]
mod jni_bridge;
