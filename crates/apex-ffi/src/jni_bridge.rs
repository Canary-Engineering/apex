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
    apex_apply_flash_options, apex_compress_nrv2b, apex_connect_adapter, apex_create_session,
    apex_detect_unlock, apex_detect_write_type, apex_disconnect_adapter,
    apex_execute_menu_action, apex_free_compressed, apex_free_session, apex_free_string,
    apex_full_unlock_assessment, apex_get_ecu_info, apex_get_flash_options,
    apex_get_last_error, apex_health_check, apex_identify_bootloader, apex_is_connected,
    apex_load_xdf, apex_lookup_rom, apex_menu_cel_pattern, apex_menu_confirm,
    apex_menu_enter, apex_menu_next_page, apex_menu_rpm_for_selection,
    apex_menu_select_down, apex_menu_select_up, apex_read_live_state, apex_rom_count,
    apex_set_engine_family, apex_switch_map, apex_version, ApexSession,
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
        let c_path = std::ffi::CString::new(path_str).unwrap_or_default();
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
        let c_family = std::ffi::CString::new(family_str).unwrap_or_default();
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
        let c_addr = std::ffi::CString::new(addr_str).unwrap_or_default();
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
