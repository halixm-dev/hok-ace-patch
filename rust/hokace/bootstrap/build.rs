//! Embed the verified Flutter Windows portable zip and the repository version.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let version_file = manifest_dir.join("../../../VERSION");
    println!("cargo:rerun-if-changed={}", version_file.display());
    let version = fs::read_to_string(&version_file)
        .expect("read repository VERSION")
        .trim()
        .to_owned();
    println!("cargo:rustc-env=HOKACE_BUNDLE_VERSION={version}");

    println!("cargo:rerun-if-env-changed=HOKACE_BUNDLE_ZIP");
    let bundle_path = out_dir.join("bundle.zip");
    match env::var_os("HOKACE_BUNDLE_ZIP") {
        Some(path) => {
            let path = PathBuf::from(path);
            println!("cargo:rerun-if-changed={}", path.display());
            fs::copy(&path, &bundle_path).unwrap_or_else(|error| {
                panic!("copy {} to {}: {error}", path.display(), bundle_path.display())
            });
        }
        None => fs::write(&bundle_path, []).expect("write empty placeholder bundle"),
    }
}
