//! JNI entry points for Android.
//!
//! Each function name follows the JNI naming convention:
//! `Java_<package>_<class>_<method>` with underscores escaped.
//!
//! The Kotlin `ApexCoreBridge` class declares matching `external` methods.
//! JNI maps them here at runtime via `System.loadLibrary("apex_ffi")`.

#![cfg(target_os = "android")]

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jbyteArray, jint, jlong, jstring};
use jni::JNIEnv;

use crate::{
    apex_apply_flash_options, apex_check_pre_flash_conditions, apex_clear_dtcs,
    apex_compress_nrv2b, apex_connect_adapter, apex_create_backup, apex_create_session,
    apex_detect_unlock, apex_detect_write_type, apex_detect_write_type_by_size,
    apex_disconnect_adapter,
    apex_execute_menu_action, apex_export_log, apex_flash_to_stock, apex_free_compressed,
    apex_free_session, apex_free_string, apex_full_unlock_assessment,
    apex_get_available_channels, apex_get_ecu_info, apex_get_flash_options,
    apex_get_last_error, apex_get_option_descriptors, apex_get_options_by_category,
    apex_get_pre_flash_warnings, apex_get_supported_vehicles, apex_health_check,
    apex_identify_bootloader, apex_is_connected, apex_load_xdf, apex_lookup_rom,
    apex_menu_cel_pattern, apex_menu_confirm, apex_menu_enter, apex_menu_next_page,
    apex_menu_rpm_for_selection, apex_menu_select_down, apex_menu_select_up,
    apex_read_dme_info, apex_read_dtcs, apex_read_live_state, apex_reset_adaptation,
    apex_reset_all_adaptations, apex_rom_count, apex_set_engine_family, apex_start_flash,
    apex_start_logging, apex_stop_logging, apex_switch_map, apex_validate_flash_options,
    apex_version, ApexSession,
};

macro_rules! jni_catch {
    ($default:expr, $body:expr) => {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| $body)) {
            Ok(v) => v,
            Err(e) => {
                let msg = if let Some(s) = e.downcast_ref::<&str>() {
                    format!("JNI panic: {s}")
                } else if let Some(s) = e.downcast_ref::<String>() {
                    format!("JNI panic: {s}")
                } else {
                    "JNI panic in native method".to_string()
                };
                crate::set_error(msg);
                $default
            }
        }
    };
}

fn ptr_to_jstring(env: &mut JNIEnv, ptr: *mut std::os::raw::c_char) -> jstring {
    if ptr.is_null() {
        return std::ptr::null_mut();
    }
    let cstr = unsafe { std::ffi::CStr::from_ptr(ptr) };
    let jstr = env
        .new_string(cstr.to_str().unwrap_or(""))
        .unwrap_or_else(|_| JString::default());
    unsafe { apex_free_string(ptr) };
    jstr.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeCreateSession(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    jni_catch!(0, {
        apex_create_session() as jlong
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeFreeSession(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) {
    jni_catch!((), {
        unsafe { apex_free_session(session as *mut ApexSession) };
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeLoadXdf(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    path: JString,
) -> jint {
    jni_catch!(-1, {
        let path_str: String = env
            .get_string(&path)
            .map(|s| s.into())
            .unwrap_or_default();
        if path_str.is_empty() {
            crate::set_error("null or empty path argument".into());
            return -1;
        }
        let c_path = match std::ffi::CString::new(path_str) {
            Ok(c) => c,
            Err(e) => {
                crate::set_error(format!(
                    "path contains interior NUL at byte {}",
                    e.nul_position()
                ));
                return -1;
            }
        };
        unsafe { apex_load_xdf(session as *mut ApexSession, c_path.as_ptr()) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeSetEngineFamily(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    family: JString,
) -> jint {
    jni_catch!(-1, {
        let family_str: String = env
            .get_string(&family)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_family = match std::ffi::CString::new(family_str) {
            Ok(c) => c,
            Err(e) => {
                crate::set_error(format!(
                    "engine family contains interior NUL at byte {}",
                    e.nul_position()
                ));
                return -1;
            }
        };
        unsafe { apex_set_engine_family(session as *mut ApexSession, c_family.as_ptr()) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetEcuInfo(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_get_ecu_info(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetFlashOptions(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_get_flash_options(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeCompressNrv2b(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
) -> jbyteArray {
    jni_catch!(std::ptr::null_mut(), {
        let input = env.convert_byte_array(&data).unwrap_or_default();
        let mut out_len: usize = 0;
        let compressed =
            unsafe { apex_compress_nrv2b(input.as_ptr(), input.len(), &mut out_len) };
        if compressed.is_null() {
            return std::ptr::null_mut();
        }
        let slice = unsafe { std::slice::from_raw_parts(compressed, out_len) };
        let result = env
            .byte_array_from_slice(slice)
            .unwrap_or_else(|_| JByteArray::default());
        unsafe { apex_free_compressed(compressed, out_len) };
        result.into_raw()
    })
}

#[no_mangle]
pub extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeHealthCheck(
    _env: JNIEnv,
    _class: JClass,
) -> jint {
    jni_catch!(0, {
        apex_health_check() as jint
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeVersion(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = apex_version();
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetLastError(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = apex_get_last_error();
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeConnectAdapter(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    addr: JString,
    port: jint,
) -> jint {
    jni_catch!(-1, {
        let addr_str: String = env.get_string(&addr).map(|s| s.into()).unwrap_or_default();
        let c_addr = match std::ffi::CString::new(addr_str) {
            Ok(c) => c,
            Err(e) => {
                crate::set_error(format!(
                    "adapter address contains interior NUL at byte {}",
                    e.nul_position()
                ));
                return -1;
            }
        };
        unsafe {
            apex_connect_adapter(session as *mut ApexSession, c_addr.as_ptr(), port as u16)
                as jint
        }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeDisconnectAdapter(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jint {
    jni_catch!(-1, {
        unsafe { apex_disconnect_adapter(session as *mut ApexSession) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeIsConnected(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jint {
    jni_catch!(0, {
        unsafe { apex_is_connected(session as *mut ApexSession) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeLookupRom(
    mut env: JNIEnv,
    _class: JClass,
    engine_family: JString,
    sw_version: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let family_str: String = env
            .get_string(&engine_family)
            .map(|s| s.into())
            .unwrap_or_default();
        let sw_str: String = env
            .get_string(&sw_version)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_family = std::ffi::CString::new(family_str).unwrap_or_default();
        let c_sw = std::ffi::CString::new(sw_str).unwrap_or_default();
        let ptr = unsafe { apex_lookup_rom(c_family.as_ptr(), c_sw.as_ptr()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeRomCount(
    _env: JNIEnv,
    _class: JClass,
) -> jint {
    jni_catch!(0, {
        apex_rom_count() as jint
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeSwitchMap(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
    slot: jint,
) -> jint {
    jni_catch!(-1, {
        unsafe { apex_switch_map(session as *mut ApexSession, slot as u8) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeDetectWriteType(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    tune_data: JByteArray,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let input = env.convert_byte_array(&tune_data).unwrap_or_default();
        let ptr = unsafe {
            apex_detect_write_type(session as *mut ApexSession, input.as_ptr(), input.len())
        };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeDetectWriteTypeBySize(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    tune_size: jint,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe {
            apex_detect_write_type_by_size(session as *mut ApexSession, tune_size as usize)
        };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeReadLiveState(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_read_live_state(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeExecuteMenuAction(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    old_state: JString,
    new_state: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let old_str: String = env
            .get_string(&old_state)
            .map(|s| s.into())
            .unwrap_or_default();
        let new_str: String = env
            .get_string(&new_state)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_old = std::ffi::CString::new(old_str).unwrap_or_default();
        let c_new = std::ffi::CString::new(new_str).unwrap_or_default();
        let ptr = unsafe {
            apex_execute_menu_action(
                session as *mut ApexSession,
                c_old.as_ptr(),
                c_new.as_ptr(),
            )
        };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeApplyFlashOptions(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    cal_data: JByteArray,
    options_json: JString,
) -> jint {
    jni_catch!(-1, {
        let mut cal = env.convert_byte_array(&cal_data).unwrap_or_default();
        let opts_str: String = env
            .get_string(&options_json)
            .map(|s| s.into())
            .unwrap_or_default();
        if opts_str.is_empty() {
            crate::set_error("null or empty options JSON argument".into());
            return -1;
        }
        let c_opts = std::ffi::CString::new(opts_str).unwrap_or_default();
        let result = unsafe {
            apex_apply_flash_options(
                session as *mut ApexSession,
                cal.as_mut_ptr(),
                cal.len(),
                c_opts.as_ptr(),
            )
        };
        if result == 0 {
            let signed: &[i8] = unsafe { &*(cal.as_slice() as *const [u8] as *const [i8]) };
            if env.set_byte_array_region(&cal_data, 0, signed).is_err() {
                crate::set_error(
                    "failed to write modified calibration back to JNI array".into(),
                );
                return -1;
            }
        }
        result as jint
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeMenuEnter(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_menu_enter(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeMenuNextPage(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let state_str: String = env
            .get_string(&state_json)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_state = std::ffi::CString::new(state_str).unwrap_or_default();
        let ptr = unsafe { apex_menu_next_page(c_state.as_ptr()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeMenuSelectUp(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let state_str: String = env
            .get_string(&state_json)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_state = std::ffi::CString::new(state_str).unwrap_or_default();
        let ptr = unsafe { apex_menu_select_up(c_state.as_ptr()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeMenuSelectDown(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let state_str: String = env
            .get_string(&state_json)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_state = std::ffi::CString::new(state_str).unwrap_or_default();
        let ptr = unsafe { apex_menu_select_down(c_state.as_ptr()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeMenuConfirm(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let state_str: String = env
            .get_string(&state_json)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_state = std::ffi::CString::new(state_str).unwrap_or_default();
        let ptr = unsafe { apex_menu_confirm(c_state.as_ptr()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeMenuCelPattern(
    mut env: JNIEnv,
    _class: JClass,
    page_json: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let page_str: String = env
            .get_string(&page_json)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_page = std::ffi::CString::new(page_str).unwrap_or_default();
        let ptr = unsafe { apex_menu_cel_pattern(c_page.as_ptr()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeMenuRpmForSelection(
    _env: JNIEnv,
    _class: JClass,
    page: jint,
    selection: jint,
) -> jint {
    jni_catch!(0, {
        apex_menu_rpm_for_selection(page as u8, selection as u8) as jint
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeIdentifyBootloader(
    mut env: JNIEnv,
    _class: JClass,
    boot_sw_id: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let id_str: String = env
            .get_string(&boot_sw_id)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_id = std::ffi::CString::new(id_str).unwrap_or_default();
        let ptr = unsafe { apex_identify_bootloader(c_id.as_ptr()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeDetectUnlock(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let input = env.convert_byte_array(&data).unwrap_or_default();
        let ptr = unsafe { apex_detect_unlock(input.as_ptr(), input.len()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeFullUnlockAssessment(
    mut env: JNIEnv,
    _class: JClass,
    boot_sw_id: JString,
    bootloader_data: JByteArray,
    boot_ctrl_ver: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let id_str: String = env
            .get_string(&boot_sw_id)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_id = std::ffi::CString::new(id_str).unwrap_or_default();

        let bl_data = env
            .convert_byte_array(&bootloader_data)
            .unwrap_or_default();
        let (bl_ptr, bl_len) = if bl_data.is_empty() {
            (std::ptr::null(), 0usize)
        } else {
            (bl_data.as_ptr(), bl_data.len())
        };

        let bcv_str: String = env
            .get_string(&boot_ctrl_ver)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_bcv = if bcv_str.is_empty() {
            None
        } else {
            Some(std::ffi::CString::new(bcv_str).unwrap_or_default())
        };
        let bcv_ptr = c_bcv
            .as_ref()
            .map_or(std::ptr::null(), |s| s.as_ptr());

        let ptr =
            unsafe { apex_full_unlock_assessment(c_id.as_ptr(), bl_ptr, bl_len, bcv_ptr) };
        ptr_to_jstring(&mut env, ptr)
    })
}

// ---------------------------------------------------------------------------
// DME info and DTC
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeReadDmeInfo(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_read_dme_info(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeReadDtcs(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_read_dtcs(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeClearDtcs(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jint {
    jni_catch!(-1, {
        unsafe { apex_clear_dtcs(session as *mut ApexSession) as jint }
    })
}

// ---------------------------------------------------------------------------
// Adaptation reset
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeResetAdaptation(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    adaptation_type: JString,
) -> jint {
    jni_catch!(-1, {
        let type_str: String = env
            .get_string(&adaptation_type)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_type = std::ffi::CString::new(type_str).unwrap_or_default();
        unsafe { apex_reset_adaptation(session as *mut ApexSession, c_type.as_ptr()) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeResetAllAdaptations(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jint {
    jni_catch!(-1, {
        unsafe { apex_reset_all_adaptations(session as *mut ApexSession) as jint }
    })
}

// ---------------------------------------------------------------------------
// Backup and flash
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeCreateBackup(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    output_path: JString,
) -> jint {
    jni_catch!(-1, {
        let path_str: String = env
            .get_string(&output_path)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_path = std::ffi::CString::new(path_str).unwrap_or_default();
        unsafe { apex_create_backup(session as *mut ApexSession, c_path.as_ptr()) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeFlashToStock(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jint {
    jni_catch!(-1, {
        unsafe { apex_flash_to_stock(session as *mut ApexSession) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeStartFlash(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    tune_path: JString,
    write_type: JString,
    options_json: JString,
) -> jint {
    jni_catch!(-1, {
        let tune_str: String = env.get_string(&tune_path).map(|s| s.into()).unwrap_or_default();
        let wt_str: String = env.get_string(&write_type).map(|s| s.into()).unwrap_or_default();
        let opts_str: String = env.get_string(&options_json).map(|s| s.into()).unwrap_or_default();
        let c_tune = std::ffi::CString::new(tune_str).unwrap_or_default();
        let c_wt = std::ffi::CString::new(wt_str).unwrap_or_default();
        let c_opts = std::ffi::CString::new(opts_str).unwrap_or_default();
        unsafe {
            apex_start_flash(
                session as *mut ApexSession,
                c_tune.as_ptr(),
                c_wt.as_ptr(),
                c_opts.as_ptr(),
            ) as jint
        }
    })
}

// ---------------------------------------------------------------------------
// Option descriptors and validation
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetOptionDescriptors(
    mut env: JNIEnv,
    _class: JClass,
    engine_family: JString,
    is_manual: JString,
    is_multimap: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let family_str: String = env
            .get_string(&engine_family)
            .map(|s| s.into())
            .unwrap_or_default();
        let manual_str: String = env
            .get_string(&is_manual)
            .map(|s| s.into())
            .unwrap_or_default();
        let mm_str: String = env
            .get_string(&is_multimap)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_family = std::ffi::CString::new(family_str).unwrap_or_default();
        let c_manual = std::ffi::CString::new(manual_str).unwrap_or_default();
        let c_mm = std::ffi::CString::new(mm_str).unwrap_or_default();
        let ptr = unsafe {
            apex_get_option_descriptors(c_family.as_ptr(), c_manual.as_ptr(), c_mm.as_ptr())
        };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetOptionsByCategory(
    mut env: JNIEnv,
    _class: JClass,
    engine_family: JString,
    is_manual: JString,
    is_multimap: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let family_str: String = env
            .get_string(&engine_family)
            .map(|s| s.into())
            .unwrap_or_default();
        let manual_str: String = env
            .get_string(&is_manual)
            .map(|s| s.into())
            .unwrap_or_default();
        let mm_str: String = env
            .get_string(&is_multimap)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_family = std::ffi::CString::new(family_str).unwrap_or_default();
        let c_manual = std::ffi::CString::new(manual_str).unwrap_or_default();
        let c_mm = std::ffi::CString::new(mm_str).unwrap_or_default();
        let ptr = unsafe {
            apex_get_options_by_category(c_family.as_ptr(), c_manual.as_ptr(), c_mm.as_ptr())
        };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeValidateFlashOptions(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    options_json: JString,
    context_json: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let opts_str: String = env
            .get_string(&options_json)
            .map(|s| s.into())
            .unwrap_or_default();
        let ctx_str: String = env
            .get_string(&context_json)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_opts = std::ffi::CString::new(opts_str).unwrap_or_default();
        let c_ctx = std::ffi::CString::new(ctx_str).unwrap_or_default();
        let ptr = unsafe {
            apex_validate_flash_options(
                session as *mut ApexSession,
                c_opts.as_ptr(),
                c_ctx.as_ptr(),
            )
        };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeCheckPreFlashConditions(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_check_pre_flash_conditions(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetPreFlashWarnings(
    mut env: JNIEnv,
    _class: JClass,
    write_type: JString,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let wt_str: String = env
            .get_string(&write_type)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_wt = std::ffi::CString::new(wt_str).unwrap_or_default();
        let ptr = unsafe { apex_get_pre_flash_warnings(c_wt.as_ptr()) };
        ptr_to_jstring(&mut env, ptr)
    })
}

// ---------------------------------------------------------------------------
// Supported vehicles
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetSupportedVehicles(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = apex_get_supported_vehicles();
        ptr_to_jstring(&mut env, ptr)
    })
}

// ---------------------------------------------------------------------------
// Logging
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetAvailableChannels(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_get_available_channels(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeStartLogging(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    channel_ids_json: JString,
) -> jint {
    jni_catch!(-1, {
        let ids_str: String = env
            .get_string(&channel_ids_json)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_ids = std::ffi::CString::new(ids_str).unwrap_or_default();
        unsafe { apex_start_logging(session as *mut ApexSession, c_ids.as_ptr()) as jint }
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeStopLogging(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    jni_catch!(std::ptr::null_mut(), {
        let ptr = unsafe { apex_stop_logging(session as *mut ApexSession) };
        ptr_to_jstring(&mut env, ptr)
    })
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeExportLog(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    log_id: JString,
    format: JString,
    output_path: JString,
) -> jint {
    jni_catch!(-1, {
        let log_str: String = env.get_string(&log_id).map(|s| s.into()).unwrap_or_default();
        let fmt_str: String = env.get_string(&format).map(|s| s.into()).unwrap_or_default();
        let path_str: String = env
            .get_string(&output_path)
            .map(|s| s.into())
            .unwrap_or_default();
        let c_log = std::ffi::CString::new(log_str).unwrap_or_default();
        let c_fmt = std::ffi::CString::new(fmt_str).unwrap_or_default();
        let c_path = std::ffi::CString::new(path_str).unwrap_or_default();
        unsafe {
            apex_export_log(
                session as *mut ApexSession,
                c_log.as_ptr(),
                c_fmt.as_ptr(),
                c_path.as_ptr(),
            ) as jint
        }
    })
}
