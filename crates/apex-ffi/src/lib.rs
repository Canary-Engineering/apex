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

use apex_common::{EcuId, EngineFamily};
use apex_transport::Transport;
use apex_xdf::XdfRom;

/// Opaque session handle holding connection state.
#[allow(dead_code)]
pub struct ApexSession {
    runtime: tokio::runtime::Runtime,
    xdf: Option<XdfRom>,
    ecu_id: Option<EcuId>,
    connected: bool,
    adapter_addr: Option<String>,
}

/// Progress callback function pointer type.
pub type ProgressCallback = extern "C" fn(phase: *const c_char, percent: f32, detail: *const c_char);

static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn set_error(msg: String) {
    *LAST_ERROR.lock().unwrap() = Some(msg);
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

    let mut adapter = apex_adapter::wifi::WifiAdapter::new_with(ip_addr).with_port(port);
    let result = session.runtime.block_on(async { adapter.connect().await });

    match result {
        Ok(_adapter) => { session.connected = true; 0 }
        Err(e) => { set_error(format!("Connection failed: {e}")); -1 }
    }
}

/// Disconnect from the OBD adapter.
///
/// # Safety
/// `session` must be valid.
#[no_mangle]
pub unsafe extern "C" fn apex_disconnect_adapter(session: *mut ApexSession) -> i32 {
    let session = &mut *session;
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
    match LAST_ERROR.lock().unwrap().take() {
        Some(msg) => to_cstring(&msg),
        None => std::ptr::null_mut(),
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

#[cfg(target_os = "android")]
mod jni_bridge;
