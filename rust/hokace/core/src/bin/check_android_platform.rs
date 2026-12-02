//! Check the development APKs, native loading and codec probes without accessing the game.

#[path = "check_android_native/inventory.rs"]
mod inventory;

use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

use hokace_core::{
    adb_device::ProcessRunner,
    pyos::{self, Layout},
};
use regex::Regex;
use serde_json::{Map, Value, json};

const APP: &str = "dev.halixm.hokacepatcher";
const TEST_APP: &str = "dev.halixm.hokacepatcher.test";
const PROPERTIES: &[&str] = &[
    "ro.product.manufacturer",
    "ro.product.model",
    "ro.build.version.release",
    "ro.build.version.sdk",
    "ro.product.cpu.abilist",
    "ro.kernel.qemu",
    "ro.boot.qemu",
];
const APK_ROOT: &str = "android/app/build/outputs/apk";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Options {
    adb: PathBuf,
    serial: String,
    output: PathBuf,
    install: bool,
}

fn command(program: &Path, args: &[OsString], timeout: u64, log: Option<&Path>) -> Result<String> {
    let (result, code) =
        ProcessRunner.run_with_code(program, args, Duration::from_secs(timeout))?;
    let text = String::from_utf8_lossy(&result.stdout).into_owned()
        + &String::from_utf8_lossy(&result.stderr);
    if let Some(log) = log {
        pyos::write_text(log, &text)?;
    }
    if !result.success {
        let label = log
            .and_then(Path::file_name)
            .and_then(OsStr::to_str)
            .unwrap_or("device diagnostics");
        let code = code.map_or_else(|| "terminated".to_owned(), |code| code.to_string());
        return Err(format!("Command failed ({code}); inspect {label}").into());
    }
    Ok(text)
}

impl Options {
    fn adb(&self, rest: &[&OsStr], timeout: u64, log: Option<&str>) -> Result<String> {
        let mut args = vec![OsString::from("-s"), OsString::from(&self.serial)];
        args.extend(rest.iter().map(|arg| arg.to_os_string()));
        command(
            &self.adb,
            &args,
            timeout,
            log.map(|name| self.output.join(name)).as_deref(),
        )
    }

    fn shell(&self, arguments: &[&str], timeout: u64) -> Result<String> {
        let mut args = vec![OsStr::new("shell")];
        args.extend(arguments.iter().map(OsStr::new));
        self.adb(&args, timeout, None)
    }
}

fn probe(options: &Options, report: &mut Value) -> Result<()> {
    report["stage"] = json!("device inspection");
    if options.adb(&[OsStr::new("get-state")], 30, None)?.trim() != "device" {
        return Err("Authorize USB debugging before running this probe".into());
    }
    let mut properties = Map::new();
    for key in PROPERTIES {
        properties.insert(
            (*key).to_owned(),
            json!(options.shell(&["getprop", key], 30)?.trim()),
        );
    }
    report["properties"] = json!(properties);
    let page_size: u32 = options
        .shell(&["getconf", "PAGE_SIZE"], 30)?
        .trim()
        .parse()?;
    report["page_size"] = json!(page_size);
    let string = |key| properties[key].as_str().expect("property string");
    if string("ro.build.version.sdk").parse::<u32>()? < 30
        || !string("ro.product.cpu.abilist")
            .split(',')
            .any(|abi| abi == "arm64-v8a")
    {
        return Err("This build requires Android 11+ and arm64-v8a".into());
    }
    if !matches!(page_size, 4096 | 16384) {
        return Err("Unmeasured native page size".into());
    }
    report["reported_emulator"] = json!(
        ["ro.kernel.qemu", "ro.boot.qemu"]
            .iter()
            .any(|key| string(key) == "1")
    );

    report["stage"] = json!("built APK inspection");
    let apks = [
        (APP, Path::new(APK_ROOT).join("debug/app-debug.apk")),
        (
            TEST_APP,
            Path::new(APK_ROOT).join("androidTest/debug/app-debug-androidTest.apk"),
        ),
    ];
    let adb = pyos::resolve(&options.adb);
    let aapt = adb
        .parent()
        .and_then(Path::parent)
        .ok_or("Invalid Android SDK path")?
        .join("build-tools/35.0.0/aapt2.exe");
    let package_name = Regex::new(r"(?m)^package: name='([^']+)'")?;
    report["apks"] = json!([]);
    for (package, path) in &apks {
        let badging = command(
            &aapt,
            &["dump".into(), "badging".into(), path.into()],
            30,
            None,
        )?;
        if package_name
            .captures(&badging)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
            != Some(package)
        {
            return Err("Built APK has an unexpected package; refuse installation".into());
        }
        report["apks"].as_array_mut().unwrap().push(json!({
            "package": package, "bytes": fs::metadata(path)?.len(), "sha256": pyos::sha256_file(path)?,
        }));
    }
    let native_log = options.output.join("native-inspection.log");
    let (native, failed) = match inventory::report(&apks[0].1) {
        Ok(result) => result,
        Err(error) => {
            pyos::write_text(&native_log, &format!("{error}\n"))?;
            return Err("Command failed (1); inspect native-inspection.log".into());
        }
    };
    pyos::write_text(
        &options.output.join("native-inventory.json"),
        &pyos::dumps(&native, Layout::Indent2),
    )?;
    let mut log = format!(
        "Inspected {} native libraries; {} lack 16 KB ELF alignment\n",
        native["libraries"].as_object().unwrap().len(),
        failed.len(),
    );
    for name in &failed {
        log.push_str(name);
        log.push('\n');
    }
    // The reference captures the subprocess' platform newlines, then writes them in text mode.
    if cfg!(windows) {
        log = log.replace('\n', "\r\n");
    }
    pyos::write_text(&native_log, &log)?;
    if !failed.is_empty() {
        return Err("Command failed (1); inspect native-inspection.log".into());
    }
    if options.install {
        report["stage"] = json!("development APK installation");
        for (index, (_, path)) in apks.iter().enumerate() {
            let output = options.adb(
                &[OsStr::new("install"), OsStr::new("-r"), path.as_os_str()],
                180,
                Some(&format!("install-{index}.log")),
            )?;
            if !output.lines().any(|line| line.trim_end() == "Success") {
                return Err("Development APK installation did not acknowledge success".into());
            }
        }
    }

    report["stage"] = json!("installed development APK identity");
    report["installed_apks"] = json!([]);
    let installed_path = Regex::new(r"^package:(/data/app/[A-Za-z0-9._/~+=-]+/base\.apk)$")?;
    for (index, (package, _)) in apks.iter().enumerate() {
        let paths = options.shell(&["pm", "path", "--user", "0", package], 30)?;
        if paths.trim().lines().count() != 1 {
            return Err("Development app is missing or split".into());
        }
        let path = installed_path
            .captures(paths.trim())
            .and_then(|c| c.get(1))
            .ok_or("Unexpected installed development APK path")?
            .as_str();
        let digest = options.shell(&["sha256sum", path], 60)?;
        let digest = digest
            .split_whitespace()
            .next()
            .ok_or("Missing installed APK hash")?;
        let length: u64 = options
            .shell(&["stat", "-c", "%s", path], 30)?
            .trim()
            .parse()?;
        if report["apks"][index]["sha256"] != digest || report["apks"][index]["bytes"] != length {
            return Err("Installed development APK differs from the inspected build".into());
        }
        report["installed_apks"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "package": package, "bytes": length, "sha256": digest,
            }));
    }
    report["stage"] = json!("codec instrumentation");
    let classes = format!("{APP}.EngineProbeTest,{APP}.NativeDependencyProbeTest");
    let runner = format!("{TEST_APP}/androidx.test.runner.AndroidJUnitRunner");
    let arguments = [
        "shell",
        "am",
        "instrument",
        "-w",
        "-r",
        "-e",
        "class",
        &classes,
        "-e",
        "requireFullCodecs",
        "true",
        &runner,
    ];
    let args = arguments.map(OsStr::new);
    let output = options.adb(&args, 240, Some("codec-probes.log"))?;
    if !output.lines().any(|line| line.trim_end() == "OK (2 tests)")
        || output.contains("FAILURES!!!")
    {
        return Err("Both codec tests must pass; an ADB exit code is not sufficient".into());
    }
    report["passed"] = json!(true);
    report["stage"] = json!("complete");
    report["game_mutated"] = json!(false);
    report["device_16k_loading_observed"] = json!(page_size == 16_384);
    report["limits"] = json!(
        "Required codec imports/frame/font operations only; physical-device identity must be confirmed separately. No full game build, watched rendering, FGS timeout or patch acceptance"
    );
    Ok(())
}

fn options() -> Result<Options> {
    let usage = "Run from the repo root: check_android_platform --adb <path> --serial <serial> --output <new-directory> [--install]";
    let mut args = env::args_os().skip(1);
    let (mut adb, mut serial, mut output, mut install) = (None, None, None, false);
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--adb") if adb.is_none() => adb = Some(PathBuf::from(args.next().ok_or(usage)?)),
            Some("--serial") if serial.is_none() => {
                serial = Some(args.next().ok_or(usage)?.into_string().map_err(|_| usage)?)
            }
            Some("--output") if output.is_none() => {
                output = Some(PathBuf::from(args.next().ok_or(usage)?))
            }
            Some("--install") if !install => install = true,
            _ => return Err(usage.into()),
        }
    }
    Ok(Options {
        adb: adb.ok_or(usage)?,
        serial: serial.ok_or(usage)?,
        output: output.ok_or(usage)?,
        install,
    })
}

fn run() -> Result<()> {
    let options = options()?;
    if let Some(parent) = options
        .output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(&options.output)?;
    let mut report = json!({
        "schema": 1, "serial": options.serial, "passed": false,
        "scope": "development app native loading and codec operations; no game access or Shizuku changes",
    });
    let started = Instant::now();
    let result = probe(&options, &mut report);
    if let Err(error) = &result {
        report["error"] = json!(error.to_string());
    }
    report["elapsed_seconds"] = json!((started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0);
    let text = pyos::dumps(&report, Layout::Indent2);
    pyos::write_text(&options.output.join("report.json"), &format!("{text}\n"))?;
    println!("{text}");
    result
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
