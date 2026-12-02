"""Compare the Android process-death drivers without connecting to a phone."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
UUID = "91e93575-6767-45f6-8144-80bfa64ece0f"
CASES = {
    "fresh": None,
    "recover": None,
    "busy": "Foreground patch/recovery service is active",
    "unfinished": "Unfinished sessions",
    "dirty": "Terminal patch journal still has unresolved recovery state",
    "pending": "Emergency APK verification is pending",
    "failed-recovery": "Recovery instrumentation did not pass",
    "bad-receipt": "Recovered receipt does not prove the required file-only rollback",
    "apk-changed": "Fixture APK changed",
    "dirty-cleanup": "Fixture cleanup not independently confirmed",
}

FAKE_ADB = r"""
use std::{env, fs, io::{self, Write}, path::PathBuf, process, thread, time::Duration};

const APP: &str = "dev.halixm.hokacepatcher";
const FIXTURE: &str = "io.github.hokace.fixture";
const TEST: &str = "dev.halixm.hokacepatcher.ProcessDeathFixtureProbeTest";
const RUNNER: &str = "dev.halixm.hokacepatcher.test/androidx.test.runner.AndroidJUnitRunner";
const APK: &str = "/data/app/io.github.hokace.fixture/base.apk";

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let state = PathBuf::from(env::var_os("HOK_DEATH_STATE").unwrap());
    let scenario = env::var("HOK_DEATH_SCENARIO").unwrap();
    let case_file = state.join("case");
    let stopped = state.join("stopped");
    match args.as_slice() {
        ["-s", "fixture", "shell", "dumpsys", "activity", "services", APP] => {
            if scenario == "busy" { println!("{APP}/.PatchWorkerService"); }
        }
        ["-s", "fixture", "exec-out", "run-as", APP, "sh", "-c", script] => {
            match *script {
                "[ ! -d files/sessions ] || ls -1 files/sessions" => {
                    if matches!(scenario.as_str(), "unfinished" | "dirty") {
                        println!("{}", fs::read_to_string(case_file).unwrap());
                    }
                }
                "[ ! -d files/first-setups ] || ls -1 files/first-setups" |
                "[ ! -f files/emergency-restore.json ] || cat files/emergency-restore.json" => {}
                "[ ! -f files/emergency-restore.json.bak ] || cat files/emergency-restore.json.bak" => {
                    if scenario == "pending" {
                        println!(r#"{{"schema":1,"status":"verification_pending"}}"#);
                    }
                }
                _ => panic!("unexpected shell script {script}"),
            }
        }
        ["-s", "fixture", "exec-out", "run-as", APP, "cat", path] => {
            let case = fs::read_to_string(case_file).unwrap_or_else(|_| process::exit(1));
            let probe = format!("files/process-death-fixture-probes/{case}");
            if *path == format!("files/sessions/{case}/journal.json") {
                let phase = if scenario == "unfinished" { "RESTORING" } else { "COMPLETE" };
                println!(r#"{{"phase":"{phase}","normal_verified":true,"packages_dirty":true,"mutation_intent":null}}"#);
            } else if *path == format!("{probe}/armed.json") {
                println!(r#"{{"case":"{case}","pid":4321,"boundary":"index-renamed-before-acknowledgement"}}"#);
            } else if *path == format!("{probe}/recovered.json") {
                let files = if scenario == "bad-receipt" { 4 } else { 5 };
                println!(r#"{{"case":"{case}","pid":4322,"verified_files":{files},"apk_install_tested":false,"journal":{{"phase":"RESTORING","normal_verified":false,"packages_dirty":false,"mutation_intent":null}}}}"#);
            } else {
                panic!("unexpected receipt {path}");
            }
        }
        ["-s", "fixture", "shell", "pm", "path", "--user", "0", FIXTURE] => {
            if scenario == "unsafe-path" {
                println!("package:/data/app/../other/base.apk");
            } else {
                println!("package:{APK}");
            }
        }
        ["-s", "fixture", "exec-out", "cat", APK] => {
            let read = state.join("apk-read");
            let byte = if read.exists() && scenario == "apk-changed" { 2 } else { 1 };
            fs::write(read, []).unwrap();
            let mut out = io::stdout().lock();
            out.write_all(b"PK").unwrap();
            out.write_all(&[byte; 1000]).unwrap();
        }
        ["-s", "fixture", "shell", "am", "instrument", "-w", "-r", "-e", "class", TEST,
          "-e", "probePhase", phase, "-e", "probeCase", case, RUNNER] => {
            if *phase == "arm" {
                println!("Armed");
                io::stdout().flush().unwrap();
                let pending = state.join("pending-case");
                fs::write(&pending, case).unwrap();
                fs::rename(pending, case_file).unwrap();
                for _ in 0..500 {
                    if stopped.exists() { process::exit(7); }
                    thread::sleep(Duration::from_millis(10));
                }
                panic!("test never stopped instrumentation");
            }
            assert_eq!(*phase, "recover");
            println!("{}", if scenario == "failed-recovery" { "FAILURES!!!" } else { "OK (1 test)" });
        }
        ["-s", "fixture", "shell", "pidof", APP] => {
            if stopped.exists() { process::exit(1); }
            println!("{}", if scenario == "wrong-pid" { 4322 } else { 4321 });
        }
        ["-s", "fixture", "shell", "am", "force-stop", APP] => {
            fs::write(stopped, []).unwrap();
        }
        ["-s", "fixture", "shell", "run-as", FIXTURE, "sh", "-c",
          "'[ ! -e files/QtsVFSCache ] && [ ! -e files/hokace-process-probe-owner ] && printf fixture-clean'"] => {
            if scenario != "dirty-cleanup" { print!("fixture-clean"); }
        }
        _ => panic!("unexpected fixture command {args:?}"),
    }
}
"""


def run(command: list[str], fake: Path, root: Path, case: str, failure: str | None) -> dict[str, bytes]:
    state = root / "state"
    state.mkdir(parents=True)
    fresh = case in {"fresh", "wrong-pid"}
    if not fresh:
        (state / "case").write_text(UUID, encoding="ascii")
    out = root / "output"
    arguments = ["--adb", str(fake), "--serial", "fixture", "--output", str(out)]
    if not fresh:
        arguments.extend(["--recover-case", UUID])
    result = subprocess.run(
        [*command, *arguments], capture_output=True, timeout=15,
        env={**os.environ, "HOK_DEATH_SCENARIO": case, "HOK_DEATH_STATE": str(state)},
    )
    assert (result.returncode == 0) == (failure is None), (case, result.stderr)
    report_path = out / "report.json"
    report = json.loads(report_path.read_bytes())
    assert report["passed"] == (failure is None), report
    assert (state / "stopped").exists() == (case == "fresh"), report
    assert (out / "arm.log").exists() == fresh, report
    assert report["elapsed_seconds"] >= 0, report
    if failure is not None:
        assert report["error"].startswith(failure), report
    else:
        assert report["recovered"]["verified_files"] == 5, report
        assert report["fixture_cleanup_verified"], report
    written = {
        entry.name: entry.read_bytes().replace(report["case"].encode(), b"<case>")
        for entry in out.iterdir()
    }
    # Retain byte comparisons for every artifact aside from the measured runtime.
    elapsed = next(line for line in written["report.json"].splitlines(keepends=True)
                   if b'"elapsed_seconds":' in line)
    written["report.json"] = written["report.json"].replace(elapsed, b"")
    return written


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    rust = [str(args.binary.resolve())]
    python = [sys.executable, str(ROOT / "tools/research/check_android_process_death.py")]
    (ROOT / "build").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="process-death-parity-", dir=ROOT / "build") as scratch:
        root = Path(scratch)
        source = root / "fake_adb.rs"
        fake = root / ("fake_adb.exe" if os.name == "nt" else "fake_adb")
        source.write_text(FAKE_ADB, encoding="utf-8")
        subprocess.run(["rustc", "--edition=2024", str(source), "-o", str(fake)], check=True)
        for case, failure in CASES.items():
            expected = run(python, fake, root / case / "python", case, failure)
            actual = run(rust, fake, root / case / "rust", case, failure)
            for name in expected.keys() | actual.keys():
                assert expected.get(name) == actual.get(name), (case, name, expected.get(name), actual.get(name))
        run(rust, fake, root / "wrong-pid", "wrong-pid", "Armed app PID is no longer live")
        run(rust, fake, root / "unsafe-path", "unsafe-path", "Fixture is missing or split")
    print(f"{len(CASES)} process-death cases match Python, plus 2 safety guard cases")


if __name__ == "__main__":
    main()
