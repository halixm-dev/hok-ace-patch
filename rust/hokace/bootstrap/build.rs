//! Embed the verified Flutter Windows portable zip, Windows application icon, and repository version.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const APP_ICON_REL_PATH: &str = "../../../flutter/windows/runner/resources/app_icon.ico";
const IDI_APP_ICON: u16 = 101;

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

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_icon(&manifest_dir, &out_dir);
    }
}

fn embed_windows_icon(manifest_dir: &Path, out_dir: &Path) {
    let icon_src = manifest_dir.join(APP_ICON_REL_PATH);
    println!("cargo:rerun-if-changed={}", icon_src.display());
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");

    let icon_dst = out_dir.join("app_icon.ico");
    fs::copy(&icon_src, &icon_dst).unwrap_or_else(|error| {
        panic!("copy {} to {}: {error}", icon_src.display(), icon_dst.display())
    });

    let rc_path = out_dir.join("bootstrap.rc");
    let rc_source = format!(
        "// Icon with lowest ID value placed first to ensure application icon\n\
         // remains consistent on all systems.\n\
         #define IDI_APP_ICON {IDI_APP_ICON}\n\
         IDI_APP_ICON ICON \"app_icon.ico\"\n"
    );
    fs::write(&rc_path, rc_source)
        .unwrap_or_else(|error| panic!("write {}: {error}", rc_path.display()));

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    let linked_resource = if target_env == "msvc" {
        let rc_exe = find_msvc_rc(&target_arch).unwrap_or_else(|| {
            panic!(
                "could not locate Windows SDK rc.exe to embed {}; ensure Windows SDK is installed or set RC",
                icon_src.display()
            )
        });
        let res_path = out_dir.join("bootstrap.res");
        let output = Command::new(&rc_exe)
            .current_dir(out_dir)
            .args(["/nologo", "/fo", "bootstrap.res", "bootstrap.rc"])
            .output()
            .unwrap_or_else(|error| panic!("run {}: {error}", rc_exe.display()));
        if !output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            panic!(
                "{} failed ({}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
                rc_exe.display(),
                output.status
            );
        }
        res_path
    } else {
        let windres = find_windres(&target_arch).unwrap_or_else(|| {
            panic!(
                "could not locate windres to embed {}; install binutils/mingw windres or set RC",
                icon_src.display()
            )
        });
        let obj_path = out_dir.join("bootstrap.o");
        let output = Command::new(&windres)
            .current_dir(out_dir)
            .args(["-i", "bootstrap.rc", "-o", "bootstrap.o"])
            .output()
            .unwrap_or_else(|error| panic!("run {}: {error}", windres.display()));
        if !output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            panic!(
                "{} failed ({}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
                windres.display(),
                output.status
            );
        }
        obj_path
    };

    let meta = fs::metadata(&linked_resource)
        .unwrap_or_else(|error| panic!("stat {}: {error}", linked_resource.display()));
    assert!(
        meta.len() > 0,
        "compiled Windows icon resource {} is empty",
        linked_resource.display()
    );
    println!("cargo:rustc-link-arg={}", linked_resource.display());
}

fn find_msvc_rc(target_arch: &str) -> Option<PathBuf> {
    if let Some(explicit) = env::var_os("RC").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(explicit));
    }

    if let Some(found) = find_in_path("rc.exe") {
        return Some(found);
    }

    let arch_dirs: &[&str] = match target_arch {
        "aarch64" => &["arm64", "x64", "x86"],
        "x86" => &["x86", "x64"],
        _ => &["x64", "x86"],
    };

    let mut kit_bins = Vec::new();
    if let Some(sdk_dir) = env::var_os("WindowsSdkDir").filter(|value| !value.is_empty()) {
        kit_bins.push(PathBuf::from(sdk_dir).join("bin"));
    }
    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = env::var_os(env_key).filter(|value| !value.is_empty()) {
            let base = PathBuf::from(base);
            kit_bins.push(base.join("Windows Kits").join("10").join("bin"));
            kit_bins.push(base.join("Windows Kits").join("8.1").join("bin"));
        }
    }

    for bin_root in kit_bins {
        if !bin_root.is_dir() {
            continue;
        }
        let mut versioned: Vec<([u32; 4], PathBuf)> = fs::read_dir(&bin_root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_dir() {
                    return None;
                }
                let name = entry.file_name();
                let ver = parse_sdk_version(name.to_str()?)?;
                Some((ver, path))
            })
            .collect();
        versioned.sort_by(|a, b| b.0.cmp(&a.0));

        for (_, ver_dir) in versioned {
            for arch in arch_dirs {
                let candidate = ver_dir.join(arch).join("rc.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }

        for arch in arch_dirs {
            let candidate = bin_root.join(arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

fn find_windres(target_arch: &str) -> Option<PathBuf> {
    if let Some(explicit) = env::var_os("RC").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(explicit));
    }
    let candidates: &[&str] = match target_arch {
        "x86_64" => &["x86_64-w64-mingw32-windres", "windres", "windres.exe"],
        "x86" => &["i686-w64-mingw32-windres", "windres", "windres.exe"],
        _ => &["windres", "windres.exe"],
    };
    candidates.iter().find_map(|name| find_in_path(name))
}

fn find_in_path(executable: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(executable);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn parse_sdk_version(name: &str) -> Option<[u32; 4]> {
    let mut parts = [0u32; 4];
    let mut count = 0usize;
    for segment in name.split('.') {
        if count >= parts.len() {
            return None;
        }
        parts[count] = segment.parse().ok()?;
        count += 1;
    }
    (count >= 2).then_some(parts)
}
