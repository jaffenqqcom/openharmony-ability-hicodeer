//! Secure Shield mode query.
//!
//! HarmonyOS ships `libdevice_security_mode.z.so` so applications can adapt to
//! the system-level Secure Shield mode, which additionally forbids anonymous
//! executable memory. The library is not part of the public SDK — it
//! has no header and no import library in the native toolchain — so it is
//! resolved at runtime and the symbol is only called when it actually exists.
//!
//! The mode cannot change while the process lives: entering or leaving Secure
//! Shield mode restarts the application, so the answer is cached once.
//!
//! Reference: `device_security_mode.h`, `HMS_DSM_GetDeviceSecurityMode`,
//! `SystemCapability.Security.SafetyDetect`, since 5.0.1(13).

use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::LazyLock;

/// Libraries to try, in order. The NDK path is first because that is where the
/// library lives on current system images and the loader search path does not
/// include it (verified on a HarmonyOS 7 tablet). The plain name is the last
/// fallback for images whose loader already covers the library directory.
const LIBRARY_CANDIDATES: &[&str] = &[
    "/system/lib64/ndk/libdevice_security_mode.z.so",
    "/system/lib64/platformsdk/libdevice_security_mode.z.so",
    "/system/lib64/libdevice_security_mode.z.so",
    "libdevice_security_mode.z.so",
];

/// Exported C symbol that returns the current [`DeviceSecurityMode`] value.
const QUERY_SYMBOL: &[u8] = b"HMS_DSM_GetDeviceSecurityMode\0";

/// `DSM_SECURE_SHIELD_MODE` from `device_security_mode.h`. The value is a bit
/// mask; `DSM_NORMAL_MODE` is zero.
const SECURE_SHIELD_MODE_MASK: c_int = 1;

/// `RTLD_NOW` from the platform loader. musl defines it as 2 and the value is
/// part of the stable ABI.
const RTLD_NOW_FLAG: c_int = 2;

extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

type QueryDeviceSecurityMode = unsafe extern "C" fn() -> c_int;

/// Returns `true` when the device currently runs in Secure Shield mode.
///
/// A missing library or symbol means the API predates this system image, which
/// is reported as normal mode so callers keep the regular behavior.
pub fn is_secure_shield_mode_on() -> bool {
    static SHIELD_MODE: LazyLock<bool> = LazyLock::new(query_secure_shield_mode);
    *SHIELD_MODE
}

fn query_secure_shield_mode() -> bool {
    let Some(query) = load_query_function() else {
        return false;
    };

    // SAFETY: the symbol was resolved from the system library that documents
    // this exact signature, and it takes no arguments.
    let mode = unsafe { query() };
    let shield_mode_on = mode & SECURE_SHIELD_MODE_MASK != 0;
    log::info!("device security mode: raw={mode}, secure_shield_mode={shield_mode_on}");
    shield_mode_on
}

fn load_query_function() -> Option<QueryDeviceSecurityMode> {
    for candidate in LIBRARY_CANDIDATES {
        let Ok(library_name) = CString::new(*candidate) else {
            continue;
        };
        // SAFETY: `library_name` is a NUL-terminated path.
        let handle = unsafe { dlopen(library_name.as_ptr(), RTLD_NOW_FLAG) };
        if handle.is_null() {
            continue;
        }

        // SAFETY: `QUERY_SYMBOL` is NUL-terminated and `handle` is a live one.
        let symbol = unsafe { dlsym(handle, QUERY_SYMBOL.as_ptr().cast()) };
        if symbol.is_null() {
            log::warn!("device security mode: {candidate} does not export the query symbol");
            // SAFETY: this handle was just opened and is not used afterwards.
            unsafe { dlclose(handle) };
            continue;
        }

        // SAFETY: the loader guarantees the symbol address is the documented
        // function; its ABI is `c_int(void)`.
        let query = unsafe { std::mem::transmute::<*mut c_void, QueryDeviceSecurityMode>(symbol) };
        log::info!("device security mode: query symbol loaded from {candidate}");
        return Some(query);
    }

    // Keep this at debug: images older than 5.0.1(13) simply do not ship the
    // library, which is expected rather than an error.
    log::debug!("device security mode: library unavailable, assuming normal mode");
    None
}
