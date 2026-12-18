//! Public Dart-facing API modules for `hokace-bridge`.

pub mod android;
pub mod pc;
pub mod types;
pub mod windows_phone;

/// Initialize bridge utilities (backtrace and panic hook).
pub fn init_bridge() {
    flutter_rust_bridge::setup_default_user_utils();
}

/// Return the `hokace-core` crate version.
#[flutter_rust_bridge::frb(sync)]
pub fn core_version() -> String {
    hokace_core::VERSION.to_owned()
}
