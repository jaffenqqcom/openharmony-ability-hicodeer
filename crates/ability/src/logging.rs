//! The system log.
//!
//! A HAP's native module has no captured stderr: with no logger installed the
//! `log` records go nowhere and `hdc hilog` shows nothing, which leaves a host
//! with no way to read what its native code said. This installs the one the
//! system reads.

use std::ffi::CString;
use std::sync::Once;

/// libhilog_ndk.z.so, the native side of the system log.
#[link(name = "hilog_ndk.z")]
unsafe extern "C" {
    fn OH_LOG_Print(
        kind: i32,
        level: i32,
        domain: u32,
        tag: *const std::ffi::c_char,
        format: *const std::ffi::c_char,
        ...
    ) -> i32;
}

/// The app's log domain: 0x0000-0xFFFF are free for applications.
const DOMAIN: u32 = 0x0A17;
/// `LOG_APP`: the entry comes from the application, not the system.
const LOG_APP: i32 = 0;

// hilog levels: debug 3, info 4, warn 5, error 6.
const LEVEL_DEBUG: i32 = 3;
const LEVEL_INFO: i32 = 4;
const LEVEL_WARN: i32 = 5;
const LEVEL_ERROR: i32 = 6;

struct Hilog {
    max: log::Level,
}

impl log::Log for Hilog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.max
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let level = match record.level() {
            log::Level::Error => LEVEL_ERROR,
            log::Level::Warn => LEVEL_WARN,
            log::Level::Info => LEVEL_INFO,
            log::Level::Debug | log::Level::Trace => LEVEL_DEBUG,
        };
        // hilog takes the module name as the tag, which keeps the usual
        // "filter by program name" habit working.
        let tag = CString::new(record.target().rsplit("::").next().unwrap_or(record.target()))
            .unwrap_or_default();
        let message = CString::new(format!("{}", record.args())).unwrap_or_default();
        // SAFETY: both strings are NUL-terminated and outlive the call; the
        // format takes exactly one public string argument.
        unsafe {
            OH_LOG_Print(LOG_APP, level, DOMAIN, tag.as_ptr(), c"%{public}s".as_ptr(), message.as_ptr());
        }
    }

    fn flush(&self) {}
}

/// Routes `log` to the system log. Safe to call more than once: only the first
/// call installs the logger.
pub fn init_logging(max_level: log::Level) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let logger = Box::leak(Box::new(Hilog { max: max_level }));
        match log::set_logger(logger) {
            Ok(()) => log::set_max_level(max_level.to_level_filter()),
            // Nothing has a logger yet, so this one line goes to stderr, which a
            // host without hilog may still capture.
            Err(e) => eprintln!("logging::init_logging: a logger is already installed: {e}"),
        }
    });
}
