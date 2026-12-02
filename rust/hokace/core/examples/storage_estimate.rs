//! Print the Rust storage estimate for the Python parity harness.

use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [packages, catalog, apk, manifest, scratch] = paths.as_slice() else {
        return Err("Expected packages, catalog, APK, manifest and scratch paths".into());
    };
    let inputs: serde_json::Value = serde_json::from_slice(&fs::read(manifest)?)?;
    let result = match hokace_core::build_storage::estimate(
        packages,
        catalog,
        apk,
        &inputs["manifest"],
        Some(scratch),
        &inputs["pristine_copy_bytes"],
    ) {
        Ok(estimate) => serde_json::json!({"ok": estimate}),
        Err(error) => serde_json::json!({"error": format!("{}: {}", error.class, error.message)}),
    };
    println!("{result}");
    Ok(())
}
