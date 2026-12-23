//! Offline run ownership and APK recovery probes. No real ADB process is started.

#[path = "check_windows_recovery/apks.rs"]
mod apks;
#[path = "check_windows_recovery/runs.rs"]
mod runs;
#[path = "windows_test_support/mod.rs"]
mod windows_test_support;

use std::{env, fs, path::Path, sync::Arc};

use hokace_core::{
    patch_session::{PACKAGE, RunStore, SystemEnv, claim, session_key},
    scan::{PyError, PyErrorDetail},
};
use serde_json::{Value, json};

const SERIAL: &str = "fixture-phone";

fn store(state: &Path) -> Arc<RunStore> {
    Arc::new(RunStore::new(state, Arc::new(SystemEnv)).unwrap())
}

fn target(serial: &str) -> Value {
    json!({"serial": serial, "android_user": 0, "package": PACKAGE})
}

fn patch_key(error: PyError, expected: &str) {
    match error.detail.as_deref() {
        Some(PyErrorDetail::PatchKey { key, .. }) => assert_eq!(key, expected),
        _ => panic!("expected {expected}, got {error:?}"),
    }
}

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [mode, state, work] if mode == "--lock-probe" => {
            match claim(
                &store(Path::new(state)),
                Path::new(work),
                &target(SERIAL),
                None,
            ) {
                Err(error) if session_key(&error) == Some("error_run_busy") => {}
                Err(error) => panic!("unexpected child lock error: {error:?}"),
                Ok(_) => panic!("child acquired a held lock"),
            }
        }
        [mode] if mode == "--self-check" => {
            let temp = windows_test_support::resolved_temp_dir("windows-recovery-self-check");
            let inputs = temp.path().join("fixtures");
            let root = temp.path().join("native");
            let bundle = Path::new("resources");
            windows_test_support::build_recovery_fixtures(&inputs, bundle)
                .expect("build synthetic recovery APK fixtures");
            fs::create_dir(&root).expect("fresh Rust fixture root");
            runs::check(&root);
            apks::check(&root, &inputs, bundle);
            println!("PASS check_windows_recovery --self-check");
        }
        [root, inputs, bundle] => {
            let root = Path::new(root);
            // The harness gives each run fresh paths. Refuse to reuse an existing root.
            fs::create_dir(root).expect("fresh Rust fixture root");
            runs::check(root);
            apks::check(root, Path::new(inputs), Path::new(bundle));
        }
        _ => panic!(
            "usage: check_windows_recovery --self-check | <new-root> <fixture-apks> <bundle>"
        ),
    }
}
