"""Compare Android platform checks with the built debug APKs and a fake ADB executable."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
APK_ROOT = ROOT / "android/app/build/outputs/apk"
CASES = {
    "success": "complete",
    "install": "complete",
    "offline": "device inspection",
    "command": "device inspection",
    "page": "device inspection",
    "bad-install": "development APK installation",
    "digest": "installed development APK identity",
    "instrument": "codec instrumentation",
}

FAKE_ADB = r"""
use std::{env, process};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let case = env::var("HOK_PLATFORM_CASE").unwrap();
    match args.as_slice() {
        ["-s", "fixture", "get-state"] if case == "command" => process::exit(3),
        ["-s", "fixture", "get-state"] => {
            println!("{}", if case == "offline" { "offline" } else { "device" });
        }
        ["-s", "fixture", "install", "-r", _] => {
            assert!(matches!(case.as_str(), "install" | "bad-install"));
            println!("{}", if case == "install" { "Success" } else { "Unexpected reply" });
        }
        ["-s", "fixture", "shell", "getprop", key] => println!("{}", match *key {
            "ro.build.version.sdk" => "35",
            "ro.product.cpu.abilist" => "arm64-v8a,armeabi-v7a",
            "ro.kernel.qemu" | "ro.boot.qemu" => "0",
            "ro.product.model" => "Parity fixture",
            _ => "",
        }),
        ["-s", "fixture", "shell", "getconf", "PAGE_SIZE"] => {
            println!("{}", if case == "page" { 8192 } else { 16384 });
        }
        ["-s", "fixture", "shell", "pm", "path", "--user", "0", package] => {
            println!("package:/data/app/{package}/base.apk");
        }
        ["-s", "fixture", "shell", "sha256sum", path] => {
            let app = if path.contains(".test/") { "TEST" } else { "APP" };
            let digest = if case == "digest" { "bad".into() } else {
                env::var(format!("HOK_PLATFORM_{app}_HASH")).unwrap()
            };
            println!("{digest}  {path}");
        }
        ["-s", "fixture", "shell", "stat", "-c", "%s", path] => {
            let app = if path.contains(".test/") { "TEST" } else { "APP" };
            println!("{}", env::var(format!("HOK_PLATFORM_{app}_SIZE")).unwrap());
        }
        ["-s", "fixture", "shell", "am", "instrument", ..] => {
            println!("{}", if case == "instrument" { "FAILURES!!!" } else { "OK (2 tests)" });
        }
        _ => { eprintln!("Unexpected fixture command: {args:?}"); process::exit(4); }
    }
}
"""


def compare(binary: Path, aapt: Path, folder: Path) -> None:
    adb = folder / "sdk/platform-tools/adb.exe"
    badging = folder / "sdk/build-tools/35.0.0/aapt2.exe"
    adb.parent.mkdir(parents=True)
    badging.parent.mkdir(parents=True)
    shutil.copyfile(aapt, badging)
    source = folder / "fake_adb.rs"
    source.write_text(FAKE_ADB, encoding="utf-8")
    subprocess.run(["rustc", source, "-o", adb], check=True)
    environment = os.environ.copy()
    for role, relative in (("APP", "debug/app-debug.apk"), ("TEST", "androidTest/debug/app-debug-androidTest.apk")):
        path = APK_ROOT / relative
        environment[f"HOK_PLATFORM_{role}_SIZE"] = str(path.stat().st_size)
        with path.open("rb") as stream:
            environment[f"HOK_PLATFORM_{role}_HASH"] = hashlib.file_digest(stream, "sha256").hexdigest()
    commands = {
        "python": [sys.executable, ROOT / "tools/research/check_android_platform.py"],
        "rust": [binary],
    }
    for case, stage in CASES.items():
        results = {}
        for name, command in commands.items():
            output = folder / f"{case}-{name}"
            args = ["--adb", adb, "--serial", "fixture", "--output", output]
            if case in ("install", "bad-install"):
                args.append("--install")
            process = subprocess.run(
                [*command, *args], cwd=ROOT, env=dict(environment, HOK_PLATFORM_CASE=case), capture_output=True,
            )
            passed = stage == "complete"
            assert (process.returncode == 0) == passed, (case, name, process.stderr[-1000:])
            report = json.loads((output / "report.json").read_bytes())
            assert report.pop("elapsed_seconds") >= 0
            assert report["stage"] == stage and report["passed"] == passed, (case, name, report)
            artifacts = {p.name: p.read_bytes() for p in output.iterdir() if p.name != "report.json"}
            results[name] = report, artifacts
        assert results["python"][0] == results["rust"][0], (case, "report")
        assert results["python"][1] == results["rust"][1], (case, "inventory or log bytes")
        print(f"Matched {case}", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("aapt2", type=Path)
    args = parser.parse_args()
    build = ROOT / "build"
    build.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=build, prefix="android-platform-") as folder:
        compare(args.binary.resolve(), args.aapt2.resolve(), Path(folder))


if __name__ == "__main__":
    main()
