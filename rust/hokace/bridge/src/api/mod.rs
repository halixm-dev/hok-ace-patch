//! Public Dart-facing API modules for `hokace-bridge`.

pub mod android;
pub mod pc;
pub mod types;
pub mod windows_phone;

const LOG_LEVEL: log::LevelFilter = log::LevelFilter::Warn;

/// Initialize bridge utilities (backtrace and panic hook).
pub fn init_bridge() {
    // The default logs at Trace, where the `jni` crate writes several lines for every call. Android keeps only
    // so many lines, so on a phone that crowded the useful ones out of the log a player sends.
    flutter_rust_bridge::setup_log_to_console(LOG_LEVEL);
    log::set_max_level(LOG_LEVEL);
    flutter_rust_bridge::setup_backtrace();
}

/// Return the `hokace-core` crate version.
#[flutter_rust_bridge::frb(sync)]
pub fn core_version() -> String {
    hokace_core::VERSION.to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_app_log_leaves_out_the_trace_of_every_jni_call() {
        log::set_max_level(log::LevelFilter::Trace);
        super::init_bridge();
        assert_eq!(log::max_level(), log::LevelFilter::Warn);
    }
}
