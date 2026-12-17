//! Dart-facing `flutter_rust_bridge` v2 boundary for `hokace-core` (ADR-015).
//!
//! `crate::api` is the sole Dart-facing API; `hokace-core` stays free of FRB.

#[cfg(target_os = "android")]
pub mod android_jni;

#[cfg(target_os = "android")]
#[forbid(unsafe_code)]
pub mod android_flow;

#[cfg(target_os = "android")]
#[forbid(unsafe_code)]
pub mod android_worker;

#[forbid(unsafe_code)]
pub mod api;
mod frb_generated;
