//! Android JNI wrapper for `hokace-adb` wireless debugging pairing and shell connections.

use std::collections::HashMap;
use std::io;
use std::io::Read as _;
use std::net::SocketAddr;
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use hokace_adb::client::AdbClient;
use hokace_adb::client::AdbClientError;
use hokace_adb::client::OwnedShell;
use hokace_adb::client::ShellCloser;
use hokace_adb::key::AdbKey;
use hokace_adb::pairing::{AdbPairingClient, PairingError};
use hokace_adb::protocol::A_CNXN;
use hokace_adb::protocol::A_MAXDATA;
use hokace_adb::protocol::A_STLS;
use hokace_adb::protocol::A_VERSION;
use hokace_adb::protocol::AdbMessage;

const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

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

/// Returns whether `key_dir` already holds `adbkey.pk8`.
pub fn key_exists(key_dir: &str) -> bool {
    AdbKey::exists(Path::new(key_dir))
}

/// Sends an ADB `CNXN` greeting to `127.0.0.1:<port>` and reports whether `adbd` answers `STLS`.
pub fn answers_stls(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, PROBE_TIMEOUT) else {
        return false;
    };
    if stream.set_read_timeout(Some(PROBE_TIMEOUT)).is_err()
        || stream.set_write_timeout(Some(PROBE_TIMEOUT)).is_err()
    {
        return false;
    }
    let greeting = AdbMessage::new_with_cstring(A_CNXN, A_VERSION, A_MAXDATA, "host::");
    if greeting.write_to(&mut stream).is_err() {
        return false;
    }
    matches!(
        AdbMessage::read_from(&mut stream),
        Ok(message) if message.command == A_STLS
    )
}

struct ShellHandle {
    shell: Mutex<OwnedShell>,
    closer: ShellCloser,
}

impl ShellHandle {
    fn close(&self) {
        self.closer.close();
    }
}

static SHELLS: LazyLock<Mutex<HashMap<u64, Arc<ShellHandle>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT_SHELL_ID: AtomicU64 = AtomicU64::new(1);

fn shells() -> std::sync::MutexGuard<'static, HashMap<u64, Arc<ShellHandle>>> {
    SHELLS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Connects to `adbd`, opens `shell:<command>`, and returns `"ok:<handle>"`,
/// `"not_paired: <message>"`, or `"error: <message>"`.
pub fn open_shell_status(host: &str, port: u16, key_dir: &str, command: &str) -> String {
    if port == 0 {
        return "error: invalid shell port".to_owned();
    }
    let key = match AdbKey::load(Path::new(key_dir)) {
        Ok(key) => key,
        Err(error) => return format!("error: {error}"),
    };
    let client = match AdbClient::connect(host, port, &key) {
        Ok(client) => client,
        Err(error @ AdbClientError::NotPaired(_)) => return format!("not_paired: {error}"),
        Err(error) => return format!("error: {error}"),
    };
    let shell = match client.open_shell_owned(command) {
        Ok(shell) => shell,
        Err(error) => return format!("error: {error}"),
    };
    let closer = match shell.closer() {
        Ok(closer) => closer,
        Err(error) => return format!("error: {error}"),
    };
    let id = NEXT_SHELL_ID.fetch_add(1, Ordering::Relaxed);
    let handle = Arc::new(ShellHandle {
        shell: Mutex::new(shell),
        closer,
    });
    shells().insert(id, handle);
    format!("ok:{id}")
}

/// Reads one chunk from a shell handle. Returns `None` for an unknown handle, `Ok(empty)` at
/// stream end, `Ok(bytes)` when data arrived, or `Err` when the connection failed.
pub fn read_shell(id: u64) -> Option<io::Result<Vec<u8>>> {
    let handle = shells().get(&id).cloned()?;
    let mut shell = handle
        .shell
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut buffer = vec![0u8; 64 * 1024];
    match shell.read(&mut buffer) {
        Ok(0) => Some(Ok(Vec::new())),
        Ok(count) => {
            buffer.truncate(count);
            Some(Ok(buffer))
        }
        Err(error) => Some(Err(error)),
    }
}

/// Shuts a shell handle's socket down and forgets it. A blocked [`read_shell`] wakes and returns.
pub fn close_shell(id: u64) {
    let handle = shells().remove(&id);
    if let Some(handle) = handle {
        handle.close();
    }
}

#[cfg(target_os = "android")]
mod android_jni {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::ptr::null_mut;

    use jni::JNIEnv;
    use jni::objects::{JClass, JString};
    use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jbyteArray, jint, jlong, jstring};

    use crate::{
        answers_stls, close_shell, key_exists, open_shell_status, pair_status, read_shell,
    };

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

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_halixm_hokacepatcher_AdbPairingRust_nativeKeyExists<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        key_dir: JString<'local>,
    ) -> jboolean {
        let Ok(key_dir) = read_string(&mut env, &key_dir, "keyDir") else {
            return JNI_FALSE;
        };
        match catch_unwind(AssertUnwindSafe(|| key_exists(&key_dir))) {
            Ok(true) => JNI_TRUE,
            _ => JNI_FALSE,
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_halixm_hokacepatcher_AdbPairingRust_nativeAnswersStls<
        'local,
    >(
        _env: JNIEnv<'local>,
        _class: JClass<'local>,
        port: jint,
    ) -> jboolean {
        let Ok(port) = u16::try_from(port) else {
            return JNI_FALSE;
        };
        match catch_unwind(AssertUnwindSafe(|| answers_stls(port))) {
            Ok(true) => JNI_TRUE,
            _ => JNI_FALSE,
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_halixm_hokacepatcher_AdbPairingRust_nativeOpenShell<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        host: JString<'local>,
        port: jint,
        key_dir: JString<'local>,
        command: JString<'local>,
    ) -> jstring {
        let status = (|| -> Result<String, String> {
            let host = read_string(&mut env, &host, "host")?;
            let key_dir = read_string(&mut env, &key_dir, "keyDir")?;
            let command = read_string(&mut env, &command, "command")?;
            let port = u16::try_from(port).map_err(|_| "error: invalid shell port".to_owned())?;
            catch_unwind(AssertUnwindSafe(|| {
                open_shell_status(&host, port, &key_dir, &command)
            }))
            .map_err(|_| "error: shell connection panicked".to_owned())
        })()
        .unwrap_or_else(|message| message);

        match env.new_string(status) {
            Ok(text) => text.into_raw(),
            Err(_) => null_mut(),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_halixm_hokacepatcher_AdbPairingRust_nativeReadShell<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        handle: jlong,
    ) -> jbyteArray {
        if handle <= 0 {
            return null_mut();
        }
        let outcome = catch_unwind(AssertUnwindSafe(|| match read_shell(handle as u64) {
            None => Ok(None),
            Some(Ok(bytes)) if bytes.is_empty() => Ok(None),
            Some(Ok(bytes)) => Ok(Some(bytes)),
            Some(Err(error)) => Err(error.to_string()),
        }));
        match outcome {
            Ok(Ok(Some(bytes))) => match env.byte_array_from_slice(&bytes) {
                Ok(array) => array.into_raw(),
                Err(_) => {
                    let _ = env.throw_new("java/io/IOException", "cannot allocate shell buffer");
                    null_mut()
                }
            },
            Ok(Ok(None)) => null_mut(),
            Ok(Err(message)) => {
                let _ = env.throw_new("java/io/IOException", message);
                null_mut()
            }
            Err(_) => {
                let _ = env.throw_new("java/io/IOException", "shell read panicked");
                null_mut()
            }
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_halixm_hokacepatcher_AdbPairingRust_nativeCloseShell<'local>(
        _env: JNIEnv<'local>,
        _class: JClass<'local>,
        handle: jlong,
    ) {
        if handle > 0 {
            let _ = catch_unwind(AssertUnwindSafe(|| close_shell(handle as u64)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    use hokace_adb::protocol::A_CLSE;
    use hokace_adb::protocol::A_OKAY;
    use hokace_adb::protocol::A_OPEN;
    use hokace_adb::protocol::A_WRTE;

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

    fn temp_key_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hokace-adb-jni-{label}-{}-{}",
            std::process::id(),
            NEXT_SHELL_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("create temp key dir");
        dir
    }

    #[test]
    fn key_exists_checks_the_key_file() {
        let dir = temp_key_dir("key");
        let path = dir.to_string_lossy().into_owned();
        assert!(!key_exists(&path));
        std::fs::write(dir.join("adbkey.pk8"), b"key").expect("write key");
        assert!(key_exists(&path));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn answers_stls_probes_a_cnxn_greeting() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local_addr").port();
        let server = thread::spawn(move || {
            let (mut tcp, _) = listener.accept().expect("accept");
            let cnxn = AdbMessage::read_from(&mut tcp).expect("read CNXN");
            assert_eq!(cnxn.command, A_CNXN);
            AdbMessage::new(A_STLS, A_VERSION, 0, [])
                .write_to(&mut tcp)
                .expect("write STLS");
        });
        assert!(answers_stls(port));
        server.join().expect("server thread");

        let dead = TcpListener::bind("127.0.0.1:0").expect("bind dead");
        let dead_port = dead.local_addr().expect("local_addr").port();
        drop(dead);
        assert!(!answers_stls(dead_port));
    }

    #[test]
    fn shell_handle_streams_and_closes() {
        let key_dir = temp_key_dir("shell");
        let key_path = key_dir.to_string_lossy().into_owned();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local_addr").port();
        let server = thread::spawn(move || {
            let (mut tcp, _) = listener.accept().expect("accept");
            let cnxn = AdbMessage::read_from(&mut tcp).expect("read CNXN");
            assert_eq!(cnxn.command, A_CNXN);
            AdbMessage::new_with_cstring(A_CNXN, A_VERSION, A_MAXDATA, "device::")
                .write_to(&mut tcp)
                .expect("write CNXN");
            let open = AdbMessage::read_from(&mut tcp).expect("read OPEN");
            assert_eq!(open.command, A_OPEN);
            AdbMessage::new(A_OKAY, 99, open.arg0, [])
                .write_to(&mut tcp)
                .expect("write OKAY");
            AdbMessage::new(A_WRTE, 99, open.arg0, b"uid=2000(shell)\n".to_vec())
                .write_to(&mut tcp)
                .expect("write WRTE");
            let ack = AdbMessage::read_from(&mut tcp).expect("read WRTE ack");
            assert_eq!(ack.command, A_OKAY);
            AdbMessage::new(A_CLSE, 99, open.arg0, [])
                .write_to(&mut tcp)
                .expect("write CLSE");
            let clse_ack = AdbMessage::read_from(&mut tcp).expect("read CLSE ack");
            assert_eq!(clse_ack.command, A_CLSE);
        });

        let status = open_shell_status("127.0.0.1", port, &key_path, "id");
        let id: u64 = status
            .strip_prefix("ok:")
            .expect("shell should open")
            .parse()
            .expect("numeric shell handle");
        let first = read_shell(id).expect("known handle").expect("first read");
        assert_eq!(first, b"uid=2000(shell)\n");
        let next = read_shell(id).expect("known handle").expect("second read");
        assert!(next.is_empty());
        close_shell(id);
        assert!(read_shell(id).is_none());
        server.join().expect("server thread");
        let _ = std::fs::remove_dir_all(&key_dir);
    }
}
