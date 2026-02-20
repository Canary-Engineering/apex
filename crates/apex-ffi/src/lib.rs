#![deny(unsafe_op_in_unsafe_fn)]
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
//! All functions are safe to call from any thread. Session state is
//! protected by an internal `Mutex` and the tokio runtime handles async
//! operations.
//!
//! # Panic Safety
//!
//! Every `extern "C"` entry point is wrapped in [`std::panic::catch_unwind`]
//! via the [`ffi_catch!`] macro. This prevents panics from unwinding across
//! the C ABI boundary (which is undefined behaviour).

use std::ffi::{CStr, CString};
use std::net::IpAddr;
use std::os::raw::c_char;
use std::panic::AssertUnwindSafe;
use std::sync::Mutex;
use std::time::Duration;

use apex_common::{CanaryError, EcuId, EngineFamily};
use apex_transport::{AdapterInfo, Transport};
use apex_xdf::XdfRom;
use bytes::Bytes;

/// Catches panics inside FFI entry points so they never unwind across the
/// C ABI boundary. On panic the error is recorded via [`set_error`] and
/// `$default` is returned.
macro_rules! ffi_catch {
    ($default:expr, $body:expr) => {
        match std::panic::catch_unwind(AssertUnwindSafe(|| $body)) {
            Ok(v) => v,
            Err(e) => {
                let msg = if let Some(s) = e.downcast_ref::<&str>() {
                    format!("internal panic: {s}")
                } else if let Some(s) = e.downcast_ref::<String>() {
                    format!("internal panic: {s}")
                } else {
                    "internal panic in FFI function".to_string()
                };
                set_error(msg);
                $default
            }
        }
    };
}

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
///
/// The `runtime` lives outside the [`Mutex`] because it is never mutated
/// after creation and is inherently `Send + Sync`. All other mutable state
/// is protected by [`SessionInner`].
pub struct ApexSession {
    runtime: tokio::runtime::Runtime,
    inner: std::sync::Mutex<SessionInner>,
}

/// Mutable session state protected by a [`Mutex`].
struct SessionInner {
    xdf: Option<XdfRom>,
    ecu_id: Option<EcuId>,
    connected: bool,
    adapter_addr: Option<String>,
    adapter: Option<AdapterKind>,
}

impl SessionInner {
    /// Take the stored adapter and wrap it in a [`UdsClient`](apex_uds::UdsClient).
    ///
    /// Returns `None` if no adapter is connected. The adapter is moved out
    /// of the session; call [`restore_adapter`](Self::restore_adapter) to
    /// put it back after use.
    fn take_uds_client(&mut self) -> Option<apex_uds::UdsClient<AdapterKind>> {
        self.adapter.take().map(apex_uds::UdsClient::new)
    }

    /// Return a [`UdsClient`](apex_uds::UdsClient)'s transport back into the session.
    fn restore_adapter(&mut self, uds: apex_uds::UdsClient<AdapterKind>) {
        self.adapter = Some(uds.into_transport());
    }
}

// Per-thread error storage for the FFI boundary.
//
// Thread-safety note: all FFI entry points use `runtime.block_on(...)` which
// executes the future on the *calling* thread. Errors are returned via `Result`
// and converted to strings by `ffi_catch!` / `jni_catch!` on the same thread.
// This means `set_error` and `apex_get_last_error` always operate on the same
// thread's TLS. If a future internally uses `tokio::spawn` to offload work,
// errors from spawned tasks must be propagated back via the `Result` — calling
// `set_error` from a spawned task would store the error in the wrong thread.
thread_local! {
    static LAST_ERROR: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn set_error(msg: String) {
    LAST_ERROR.with(|e| { *e.borrow_mut() = Some(msg); });
}

fn to_cstring(s: &str) -> *mut c_char {
    match CString::new(s) {
        Ok(cs) => cs.into_raw(),
        Err(e) => {
            set_error(format!("string contains interior NUL at byte {}", e.nul_position()));
            std::ptr::null_mut()
        }
    }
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

struct AdapterGuard<'a> {
    inner: &'a std::sync::Mutex<SessionInner>,
    uds: Option<apex_uds::UdsClient<AdapterKind>>,
}

impl<'a> AdapterGuard<'a> {
    fn new(inner: &'a std::sync::Mutex<SessionInner>, uds: apex_uds::UdsClient<AdapterKind>) -> Self {
        Self { inner, uds: Some(uds) }
    }
    fn client(&self) -> Result<&apex_uds::UdsClient<AdapterKind>, CanaryError> {
        self.uds.as_ref().ok_or_else(|| {
            CanaryError::Internal("adapter guard: adapter already consumed".into())
        })
    }
}

impl Drop for AdapterGuard<'_> {
    fn drop(&mut self) {
        if let Some(uds) = self.uds.take() {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.restore_adapter(uds);
        }
    }
}

// ---------------------------------------------------------------------------
// Session lifecycle
// ---------------------------------------------------------------------------

/// Create a new apex session with an async runtime.
#[no_mangle]
pub extern "C" fn apex_create_session() -> *mut ApexSession {
    ffi_catch!(std::ptr::null_mut(), {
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
            inner: Mutex::new(SessionInner {
                xdf: None,
                ecu_id: None,
                connected: false,
                adapter_addr: None,
                adapter: None,
            }),
        }))
    })
}

/// Free a session and its resources.
///
/// # Safety
///
/// - `session` must be a valid pointer from `apex_create_session`, or null.
/// - The caller **must** ensure no other thread is concurrently calling any
///   `apex_*` function with this session handle. Freeing a session while
///   another thread holds its internal lock is undefined behaviour.
#[no_mangle]
pub unsafe extern "C" fn apex_free_session(session: *mut ApexSession) {
    ffi_catch!((), {
        if !session.is_null() {
            unsafe { drop(Box::from_raw(session)) };
        }
    })
}

/// Free a string returned by any `apex_*` function.
///
/// # Safety
/// `ptr` must be a valid pointer from a `apex_*` function or null.
#[no_mangle]
pub unsafe extern "C" fn apex_free_string(ptr: *mut c_char) {
    ffi_catch!((), {
        if !ptr.is_null() {
            unsafe { drop(CString::from_raw(ptr)) };
        }
    })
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
    ffi_catch!(-1, {
        if session.is_null() {
            set_error("null session".into());
            return -1;
        }
        let session = unsafe { &*session };
        let mut inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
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
                inner.xdf = Some(xdf);
                0
            }
            Err(e) => {
                set_error(format!("Failed to load XDF: {e}"));
                -1
            }
        }
    })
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
    ffi_catch!(std::ptr::null_mut(), {
        if session.is_null() {
            set_error("null session".into());
            return std::ptr::null_mut();
        }
        let session = unsafe { &*session };
        let inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
        match &inner.ecu_id {
            Some(ecu_id) => to_json_cstring(ecu_id),
            None => to_cstring("null"),
        }
    })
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
    ffi_catch!(-1, {
        if session.is_null() {
            set_error("null session".into());
            return -1;
        }
        let session = unsafe { &*session };
        let mut inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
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

        inner.ecu_id = Some(EcuId {
            engine_family,
            platform: apex_common::Platform::FSeries,
            hw_part_number: String::new(),
            sw_version: String::new(),
            raw_ident: Vec::new(),
        });
        0
    })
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
    ffi_catch!(std::ptr::null_mut(), {
        if session.is_null() {
            set_error("null session".into());
            return std::ptr::null_mut();
        }
        let session = unsafe { &*session };
        let inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
        match &inner.xdf {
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
    })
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
    ffi_catch!(-1, {
        if session.is_null() {
            set_error("null session".into());
            return -1;
        }
        if cal_data.is_null() {
            set_error("null calibration data pointer".into());
            return -1;
        }
        let session = unsafe { &*session };
        let inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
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

        let cal = unsafe { std::slice::from_raw_parts_mut(cal_data, cal_len) };

        let ecu_id = match &inner.ecu_id {
            Some(id) => id,
            None => {
                set_error("No ECU ID set".into());
                return -1;
            }
        };

        match &inner.xdf {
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
    })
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
    ffi_catch!(std::ptr::null_mut(), {
        if data.is_null() || out_len.is_null() {
            set_error("null data or out_len pointer".into());
            return std::ptr::null_mut();
        }
        let input = unsafe { std::slice::from_raw_parts(data, data_len) };
        match apex_compress::compress(input) {
            Ok(compressed) => {
                unsafe { *out_len = compressed.len() };
                let mut boxed = compressed.into_boxed_slice();
                let ptr = boxed.as_mut_ptr();
                std::mem::forget(boxed);
                ptr
            }
            Err(e) => {
                set_error(format!("Compression failed: {e}"));
                unsafe { *out_len = 0 };
                std::ptr::null_mut()
            }
        }
    })
}

/// Free compressed data returned by `apex_compress_nrv2b`.
///
/// # Safety
///
/// - `ptr` must have been returned by `apex_compress_nrv2b`, or be null.
/// - `len` must be the exact value written to `out_len` by `apex_compress_nrv2b`.
/// - The `capacity == len` invariant is guaranteed because `apex_compress_nrv2b`
///   converts to `Box<[u8]>` (which shrinks capacity to length) before leaking.
///   Passing an incorrect `len` is undefined behavior.
/// - Must not be called more than once for the same `ptr`.
#[no_mangle]
pub unsafe extern "C" fn apex_free_compressed(ptr: *mut u8, len: usize) {
    ffi_catch!((), {
        if !ptr.is_null() {
            unsafe { drop(Vec::from_raw_parts(ptr, len, len)) };
        }
    })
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
    ffi_catch!(-1, {
        if session.is_null() {
            set_error("null session".into());
            return -1;
        }
        let session = unsafe { &*session };
        let addr_str = match from_cstr(addr) {
            Some(a) => a,
            None => { set_error("null adapter address".into()); return -1; }
        };

        let ip_addr = match addr_str.parse::<IpAddr>() {
            Ok(a) => a,
            Err(_) => {
                set_error(format!("Invalid adapter address: {addr_str}"));
                return -1;
            }
        };

        // Store the address under a short-lived lock.
        {
            let mut inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.adapter_addr = Some(format!("{addr_str}:{port}"));
        }

        // Perform async connect without holding the session lock.
        let mut adapter = AdapterKind::Wifi(
            apex_adapter::wifi::WifiAdapter::new_with(ip_addr).with_port(port),
        );
        let result = session.runtime.block_on(async { adapter.connect().await });

        match result {
            Ok(()) => {
                let mut inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.adapter = Some(adapter);
                inner.connected = true;
                0
            }
            Err(e) => { set_error(format!("Connection failed: {e}")); -1 }
        }
    })
}

/// Disconnect from the OBD adapter and release its resources.
///
/// # Safety
/// `session` must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_disconnect_adapter(session: *mut ApexSession) -> i32 {
    ffi_catch!(-1, {
        if session.is_null() {
            set_error("null session".into());
            return -1;
        }
        let session = unsafe { &*session };

        // Take the adapter out under a short-lived lock.
        let adapter = {
            let mut inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.connected = false;
            inner.adapter_addr = None;
            inner.adapter.take()
        };

        // Disconnect without holding the session lock.
        if let Some(mut adapter) = adapter {
            if let Err(e) = session.runtime.block_on(async { adapter.disconnect().await }) {
                tracing::warn!("adapter disconnect failed: {e}");
            }
        }
        0
    })
}

/// Check if the adapter is connected. Returns 1 if connected, 0 otherwise.
///
/// # Safety
/// `session` must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_is_connected(session: *mut ApexSession) -> i32 {
    ffi_catch!(-1, {
        if session.is_null() {
            set_error("null session".into());
            return -1;
        }
        let session = unsafe { &*session };
        let inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.connected { 1 } else { 0 }
    })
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
    ffi_catch!(std::ptr::null_mut(), {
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
    })
}

/// Get the total number of ROM definitions in the database.
#[no_mangle]
pub extern "C" fn apex_rom_count() -> i32 {
    ffi_catch!(-1, {
        apex_common::rom_db::rom_count() as i32
    })
}

// ---------------------------------------------------------------------------
// Error reporting
// ---------------------------------------------------------------------------

/// Get the last error message, or null if no error.
///
/// The caller must free the returned string with `apex_free_string`.
#[no_mangle]
pub extern "C" fn apex_get_last_error() -> *mut c_char {
    ffi_catch!(std::ptr::null_mut(), {
        LAST_ERROR.with(|e| {
            match e.borrow_mut().take() {
                Some(msg) => to_cstring(&msg),
                None => std::ptr::null_mut(),
            }
        })
    })
}

// ---------------------------------------------------------------------------
// Version info
// ---------------------------------------------------------------------------

/// Get the apex library version string.
#[no_mangle]
pub extern "C" fn apex_version() -> *mut c_char {
    ffi_catch!(std::ptr::null_mut(), {
        to_cstring(env!("CARGO_PKG_VERSION"))
    })
}

/// Check if the library is operational (smoke test).
#[no_mangle]
pub extern "C" fn apex_health_check() -> i32 {
    ffi_catch!(-1, {
        1 // healthy
    })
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
    ffi_catch!(std::ptr::null_mut(), {
        if session.is_null() {
            set_error("null session".into());
            return std::ptr::null_mut();
        }
        let session = unsafe { &*session };
        let inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
        let slot_count = inner
            .ecu_id
            .as_ref()
            .map(|id| apex_common::multimap_capability(id.engine_family).map_slot_count)
            .unwrap_or(4);
        let state = apex_common::MenuState::idle(slot_count);
        let state = apex_common::menu_transition(&state, apex_common::MenuEvent::Enter);
        to_json_cstring(&state)
    })
}

/// Advance the menu to the next page. Returns updated state as JSON.
///
/// # Safety
///
/// `state_json` must be a valid C string of the current menu state JSON.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_next_page(state_json: *const c_char) -> *mut c_char {
    ffi_catch!(std::ptr::null_mut(), {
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
    })
}

/// Move selection up within the current page. Returns updated state as JSON.
///
/// # Safety
///
/// `state_json` must be a valid C string of the current menu state JSON.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_select_up(state_json: *const c_char) -> *mut c_char {
    ffi_catch!(std::ptr::null_mut(), {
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
    })
}

/// Move selection down within the current page. Returns updated state as JSON.
///
/// # Safety
///
/// `state_json` must be a valid C string of the current menu state JSON.
#[no_mangle]
pub unsafe extern "C" fn apex_menu_select_down(state_json: *const c_char) -> *mut c_char {
    ffi_catch!(std::ptr::null_mut(), {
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
    })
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
    ffi_catch!(std::ptr::null_mut(), {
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
    })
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
    ffi_catch!(std::ptr::null_mut(), {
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
    })
}

/// Get the RPM needle value for a given page and selection.
///
/// Returns the RPM as a u16 value (e.g. 1000 = Map 1, 2000 = Map 2).
#[no_mangle]
pub extern "C" fn apex_menu_rpm_for_selection(page: u8, selection: u8) -> u16 {
    ffi_catch!(0, {
        let menu_page = match page {
            0 => apex_common::MenuPage::MapSwitch,
            1 => apex_common::MenuPage::ExhaustFlap,
            2 => apex_common::MenuPage::EthanolView,
            _ => return 0,
        };
        apex_common::rpm_for_selection(menu_page, selection)
    })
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
    ffi_catch!(std::ptr::null_mut(), {
        if session.is_null() {
            set_error("null session".into());
            return std::ptr::null_mut();
        }
        if tune_data.is_null() {
            set_error("null tune data pointer".into());
            return std::ptr::null_mut();
        }
        let session = unsafe { &*session };
        let inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());

        let ecu_id = match &inner.ecu_id {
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
    })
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
    ffi_catch!(-1, {
        if session.is_null() {
            set_error("null session".into());
            return -1;
        }
        let session = unsafe { &*session };

        let (engine_family, guard) = {
            let mut inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
            let engine_family = match inner.ecu_id.as_ref() {
                Some(id) => id.engine_family,
                None => {
                    set_error("no ECU ID set".into());
                    return -1;
                }
            };
            let uds = match inner.take_uds_client() {
                Some(c) => c,
                None => {
                    set_error("no adapter connected".into());
                    return -1;
                }
            };
            (engine_family, AdapterGuard::new(&session.inner, uds))
        };

        let client = match guard.client() {
            Ok(c) => c,
            Err(e) => { set_error(format!("{e}")); return -1; }
        };
        let result = session
            .runtime
            .block_on(apex_uds::live_adjust::app_switch_map(client, slot, engine_family));

        match result {
            Ok(()) => 0,
            Err(e) => {
                set_error(format!("map switch failed: {e}"));
                -1
            }
        }
    })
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
    ffi_catch!(std::ptr::null_mut(), {
        if session.is_null() {
            set_error("null session".into());
            return std::ptr::null_mut();
        }
        let session = unsafe { &*session };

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

        let (engine_family, guard) = {
            let mut inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
            let engine_family = match inner.ecu_id.as_ref() {
                Some(id) => id.engine_family,
                None => {
                    set_error("no ECU ID set".into());
                    return std::ptr::null_mut();
                }
            };
            let uds = match inner.take_uds_client() {
                Some(c) => c,
                None => {
                    set_error("no adapter connected".into());
                    return std::ptr::null_mut();
                }
            };
            (engine_family, AdapterGuard::new(&session.inner, uds))
        };

        let addresses = apex_uds::live_adjust::LiveAdjustAddressMap::default();
        let result = session.runtime.block_on(
            apex_uds::live_adjust::execute_menu_transition(
                match guard.client() {
                    Ok(c) => c,
                    Err(e) => { set_error(format!("{e}")); return std::ptr::null_mut(); }
                },
                &old_state,
                &new_state,
                &addresses,
                engine_family,
            ),
        );

        match result {
            Ok(r) => to_json_cstring(&r),
            Err(e) => {
                set_error(format!("menu action failed: {e}"));
                std::ptr::null_mut()
            }
        }
    })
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
    ffi_catch!(std::ptr::null_mut(), {
        if session.is_null() {
            set_error("null session".into());
            return std::ptr::null_mut();
        }
        let session = unsafe { &*session };

        let guard = {
            let mut inner = session.inner.lock().unwrap_or_else(|e| e.into_inner());
            match inner.take_uds_client() {
                Some(c) => AdapterGuard::new(&session.inner, c),
                None => {
                    set_error("no adapter connected".into());
                    return std::ptr::null_mut();
                }
            }
        };

        let addresses = apex_uds::live_adjust::LiveAdjustAddressMap::default();
        let result = session
            .runtime
            .block_on(apex_uds::live_adjust::read_live_state(
                match guard.client() {
                    Ok(c) => c,
                    Err(e) => { set_error(format!("{e}")); return std::ptr::null_mut(); }
                },
                &addresses,
            ));

        match result {
            Ok(state) => to_json_cstring(&state),
            Err(e) => {
                set_error(format!("read live state failed: {e}"));
                std::ptr::null_mut()
            }
        }
    })
}

/// Identify bootloader version and security classification from a
/// DID 0xF180 response string.
///
/// Returns a JSON-encoded [`BootloaderInfo`](apex_common::BootloaderInfo)
/// with version, generation, security level, and known-BTLD status.
///
/// # Safety
///
/// `boot_sw_id` must be a valid null-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn apex_identify_bootloader(
    boot_sw_id: *const c_char,
) -> *mut c_char {
    ffi_catch!(std::ptr::null_mut(), {
        if boot_sw_id.is_null() {
            set_error("null boot_sw_id".into());
            return std::ptr::null_mut();
        }
        let id_str = match unsafe { CStr::from_ptr(boot_sw_id) }.to_str() {
            Ok(s) => s,
            Err(_) => {
                set_error("invalid UTF-8 in boot_sw_id".into());
                return std::ptr::null_mut();
            }
        };
        let info = apex_common::identify_bootloader(id_str);
        to_json_cstring(&info)
    })
}

/// Detect the unlock status and tool from bootloader sector data.
///
/// `data` and `len` describe the raw bootloader bytes read from the ECU.
/// Returns a JSON-encoded [`UnlockDetection`](apex_flash::bootloader::UnlockDetection).
///
/// # Safety
///
/// `data` must point to `len` valid bytes.
#[no_mangle]
pub unsafe extern "C" fn apex_detect_unlock(
    data: *const u8,
    len: usize,
) -> *mut c_char {
    ffi_catch!(std::ptr::null_mut(), {
        if data.is_null() || len == 0 {
            set_error("null or empty bootloader data".into());
            return std::ptr::null_mut();
        }
        let slice = unsafe { std::slice::from_raw_parts(data, len) };
        let detection = apex_flash::bootloader::detect_unlock(slice);
        to_json_cstring(&detection)
    })
}

/// Perform a comprehensive unlock assessment combining BTLD version
/// classification with bootloader binary scan.
///
/// - `boot_sw_id`: DID 0xF180 response (null-terminated C string).
/// - `bootloader_data`: Optional bootloader sector bytes (null if not available).
/// - `bootloader_len`: Length of bootloader data (0 if null).
/// - `boot_ctrl_ver`: Optional boot control version string (null if not available).
///
/// Returns a JSON-encoded [`FullUnlockAssessment`].
///
/// # Safety
///
/// All non-null pointers must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_full_unlock_assessment(
    boot_sw_id: *const c_char,
    bootloader_data: *const u8,
    bootloader_len: usize,
    boot_ctrl_ver: *const c_char,
) -> *mut c_char {
    ffi_catch!(std::ptr::null_mut(), {
        if boot_sw_id.is_null() {
            set_error("null boot_sw_id".into());
            return std::ptr::null_mut();
        }
        let id_str = match unsafe { CStr::from_ptr(boot_sw_id) }.to_str() {
            Ok(s) => s,
            Err(_) => {
                set_error("invalid UTF-8 in boot_sw_id".into());
                return std::ptr::null_mut();
            }
        };

        let bl_data = if !bootloader_data.is_null() && bootloader_len > 0 {
            Some(unsafe { std::slice::from_raw_parts(bootloader_data, bootloader_len) })
        } else {
            None
        };

        let bcv_str = from_cstr(boot_ctrl_ver);

        let assessment = apex_flash::bootloader::full_unlock_assessment(
            id_str,
            bl_data,
            bcv_str.as_deref(),
        );
        to_json_cstring(&assessment)
    })
}

#[cfg(target_os = "android")]
mod jni_bridge;
