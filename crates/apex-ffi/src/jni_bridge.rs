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
    apex_compress_nrv2b, apex_connect_adapter, apex_create_session, apex_disconnect_adapter,
    apex_free_compressed, apex_free_session, apex_free_string, apex_get_ecu_info,
    apex_get_flash_options, apex_get_last_error, apex_health_check, apex_is_connected,
    apex_load_xdf, apex_lookup_rom, apex_rom_count, apex_set_engine_family, apex_version,
    ApexSession,
};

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
    apex_create_session() as jlong
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeFreeSession(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) {
    apex_free_session(session as *mut ApexSession);
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeLoadXdf(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    path: JString,
) -> jint {
    let path_str: String = env
        .get_string(&path)
        .map(|s| s.into())
        .unwrap_or_default();
    let c_path = std::ffi::CString::new(path_str).unwrap_or_default();
    apex_load_xdf(session as *mut ApexSession, c_path.as_ptr()) as jint
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeSetEngineFamily(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    family: JString,
) -> jint {
    let family_str: String = env
        .get_string(&family)
        .map(|s| s.into())
        .unwrap_or_default();
    let c_family = std::ffi::CString::new(family_str).unwrap_or_default();
    apex_set_engine_family(session as *mut ApexSession, c_family.as_ptr()) as jint
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetEcuInfo(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    let ptr = apex_get_ecu_info(session as *mut ApexSession);
    ptr_to_jstring(&mut env, ptr)
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetFlashOptions(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jstring {
    let ptr = apex_get_flash_options(session as *mut ApexSession);
    ptr_to_jstring(&mut env, ptr)
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeCompressNrv2b(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
) -> jbyteArray {
    let input = env.convert_byte_array(&data).unwrap_or_default();
    let mut out_len: usize = 0;
    let compressed = apex_compress_nrv2b(input.as_ptr(), input.len(), &mut out_len);
    if compressed.is_null() {
        return std::ptr::null_mut();
    }
    let slice = std::slice::from_raw_parts(compressed, out_len);
    let result = env
        .byte_array_from_slice(slice)
        .unwrap_or_else(|_| JByteArray::default());
    apex_free_compressed(compressed, out_len);
    result.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeHealthCheck(
    _env: JNIEnv,
    _class: JClass,
) -> jint {
    apex_health_check() as jint
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeVersion(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let ptr = apex_version();
    ptr_to_jstring(&mut env, ptr)
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeGetLastError(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let ptr = apex_get_last_error();
    ptr_to_jstring(&mut env, ptr)
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeConnectAdapter(
    mut env: JNIEnv,
    _class: JClass,
    session: jlong,
    addr: JString,
    port: jint,
) -> jint {
    let addr_str: String = env.get_string(&addr).map(|s| s.into()).unwrap_or_default();
    let c_addr = std::ffi::CString::new(addr_str).unwrap_or_default();
    apex_connect_adapter(session as *mut ApexSession, c_addr.as_ptr(), port as u16) as jint
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeDisconnectAdapter(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jint {
    apex_disconnect_adapter(session as *mut ApexSession) as jint
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeIsConnected(
    _env: JNIEnv,
    _class: JClass,
    session: jlong,
) -> jint {
    apex_is_connected(session as *mut ApexSession) as jint
}

#[no_mangle]
pub unsafe extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeLookupRom(
    mut env: JNIEnv,
    _class: JClass,
    engine_family: JString,
    sw_version: JString,
) -> jstring {
    let family_str: String = env.get_string(&engine_family).map(|s| s.into()).unwrap_or_default();
    let sw_str: String = env.get_string(&sw_version).map(|s| s.into()).unwrap_or_default();
    let c_family = std::ffi::CString::new(family_str).unwrap_or_default();
    let c_sw = std::ffi::CString::new(sw_str).unwrap_or_default();
    let ptr = apex_lookup_rom(c_family.as_ptr(), c_sw.as_ptr());
    ptr_to_jstring(&mut env, ptr)
}

#[no_mangle]
pub extern "system" fn Java_expo_modules_apexcore_ApexCoreBridge_nativeRomCount(
    _env: JNIEnv,
    _class: JClass,
) -> jint {
    apex_rom_count() as jint
}
