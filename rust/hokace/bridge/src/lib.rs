//! Dart-facing `flutter_rust_bridge` v2 boundary for `hokace-core` (ADR-015).
//!
//! `crate::api` is the sole Dart-facing API; `hokace-core` stays free of FRB.

#[forbid(unsafe_code)]
pub mod api;
mod frb_generated;
