//! Minimal CLI to pair with a real `adbd` wireless debugging endpoint on a physical phone.
//!
//! Usage: `cargo run -p hokace-adb --example adb_pair -- <host:port> <code> [key-dir]`

use hokace_adb::key::AdbKey;
use hokace_adb::pairing::AdbPairingClient;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 2 || args.len() > 3 {
        eprintln!("Usage: adb_pair <host:port> <code> [key-dir]");
        return ExitCode::from(2);
    }

    let Some((host, port_str)) = args[0].rsplit_once(':') else {
        eprintln!("Expected <host:port>, got: {}", args[0]);
        return ExitCode::from(2);
    };
    let Ok(port) = port_str.parse::<u16>() else {
        eprintln!("Invalid port: {port_str}");
        return ExitCode::from(2);
    };
    let code = &args[1];
    let key_dir = args
        .get(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("hokace-adb-example"));

    let key = match AdbKey::load(&key_dir) {
        Ok(key) => key,
        Err(err) => {
            eprintln!("Failed to load/create ADB key in {}: {err}", key_dir.display());
            return ExitCode::from(1);
        }
    };

    match AdbPairingClient::new(host, port, code, &key).pair() {
        Ok(()) => {
            println!("Paired with {host}:{port} using key in {}", key_dir.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Pairing failed: {err}");
            ExitCode::from(1)
        }
    }
}
