//! Android JNI wrapper for `hokace-adb` wireless debugging pairing.

use std::io;
use std::path::Path;

use hokace_adb::key::AdbKey;
use hokace_adb::pairing::{AdbPairingClient, PairingError};

fn map_pairing_error(error: &PairingError) -> String {
    match error {
        PairingError::WrongPairingCode => "wrong_code".to_owned(),
        PairingError::Io(err)
            if matches!(
                err.kind(),
                io::ErrorKind::ConnectionRefused
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::ConnectionAborted
                    | io::ErrorKind::NotConnected
                    | io::ErrorKind::HostUnreachable
                    | io::ErrorKind::NetworkUnreachable
                    | io::ErrorKind::TimedOut
            ) =>
        {
            "connect".to_owned()
        }
        other => format!("error: {other}"),
    }
}

/// Loads (or creates) `adbkey.pk8` in `key_dir` and runs wireless debugging pairing.
///
/// Returns `"ok"`, `"wrong_code"`, `"connect"`, or `"error: <message>"`.
pub fn pair_status(host: &str, port: &str, code: &str, key_dir: &str) -> String {
    let port: u16 = match port.trim().parse() {
        Ok(value) => value,
        Err(error) => return format!("error: invalid pairing port: {error}"),
    };
    let key = match AdbKey::load(Path::new(key_dir)) {
        Ok(value) => value,
        Err(error) => return format!("error: {error}"),
    };
    match AdbPairingClient::new(host, port, code, &key).pair() {
        Ok(()) => "ok".to_owned(),
        Err(ref error) => map_pairing_error(error),
    }
}

#[cfg(target_os = "android")]
mod android_jni {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::ptr::null_mut;

    use jni::JNIEnv;
    use jni::objects::{JClass, JString};
    use jni::sys::jstring;

    use crate::pair_status;

    fn read_string(
        env: &mut JNIEnv<'_>,
        value: &JString<'_>,
        label: &str,
    ) -> Result<String, String> {
        env.get_string(value)
            .map(String::from)
            .map_err(|error| format!("error: invalid {label}: {error}"))
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_halixm_hokacepatcher_AdbPairingRust_nativePair<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        host: JString<'local>,
        port: JString<'local>,
        code: JString<'local>,
        key_dir: JString<'local>,
    ) -> jstring {
        let status = (|| -> Result<String, String> {
            let host = read_string(&mut env, &host, "host")?;
            let port = read_string(&mut env, &port, "port")?;
            let code = read_string(&mut env, &code, "code")?;
            let key_dir = read_string(&mut env, &key_dir, "keyDir")?;
            catch_unwind(AssertUnwindSafe(|| {
                pair_status(&host, &port, &code, &key_dir)
            }))
            .map_err(|_| "error: pairing panicked".to_owned())
        })()
        .unwrap_or_else(|message| message);

        match env.new_string(status) {
            Ok(text) => text.into_raw(),
            Err(_) => null_mut(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_wrong_code_and_connection_errors() {
        assert_eq!(
            map_pairing_error(&PairingError::WrongPairingCode),
            "wrong_code"
        );
        for kind in [
            io::ErrorKind::ConnectionRefused,
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::NotConnected,
            io::ErrorKind::HostUnreachable,
            io::ErrorKind::NetworkUnreachable,
            io::ErrorKind::TimedOut,
        ] {
            let error = PairingError::Io(io::Error::new(kind, "boom"));
            assert_eq!(map_pairing_error(&error), "connect");
        }
        let other = PairingError::BadHeaderVersion(9);
        assert!(map_pairing_error(&other).starts_with("error: "));
    }

    #[test]
    fn rejects_invalid_port() {
        assert!(pair_status("127.0.0.1", "not-a-port", "123456", ".").starts_with("error: "));
    }
}
