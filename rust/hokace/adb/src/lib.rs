//! Pure-Rust ADB wireless debugging pairing and client protocol.
//!
//! # Example
//!
//! ```no_run
//! use hokace_adb::client::AdbClient;
//! use hokace_adb::key::AdbKey;
//! use hokace_adb::pairing::AdbPairingClient;
//! use std::path::Path;
//!
//! let key = AdbKey::load(Path::new("keys"))?;
//! AdbPairingClient::new("192.168.1.50", 37123, "482910", &key).pair()?;
//! let mut client = AdbClient::connect("192.168.1.50", 5555, &key)?;
//! let id_output = client.shell("id")?;
//! # let _ = id_output;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod cipher;
pub mod client;
mod der;
pub mod key;
pub mod pairing;
pub mod protocol;
pub mod spake2;
mod tls;
