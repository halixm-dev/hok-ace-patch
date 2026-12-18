"""Compare the Python and Rust Windows phone workflows using a fake adb.exe."""

from __future__ import annotations

import argparse
import hashlib
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
from types import SimpleNamespace
from unittest.mock import patch
from zipfile import ZipFile


PACKAGE = "com.tencent.tmgp.osgame"
SERIAL = "fixture-phone"
REMOTE_APK = "/data/app/fixture/base.apk"
PACKAGE_FILE = "packages/1/1.info"
SHARD_FILE = "packages/1/1_0.db"
STATIC_SHELL = {
    "am get-current-user": "0",
    "getprop ro.product.brand": "Fixture",
    "getprop ro.product.model": "Phone",
    "getprop ro.build.version.release": "14",
    f"am force-stop {PACKAGE}": "",
    f"pm list packages --user 0 {PACKAGE}": f"package:{PACKAGE}",
    f"pm path {PACKAGE}": f"package:{REMOTE_APK}",
}


def identity(path: Path) -> dict | None:
    if not path.exists():
        return None
    with path.open("rb") as stream:
        return {"size": path.stat().st_size, "sha256": hashlib.file_digest(stream, "sha256").hexdigest()}


def fake_adb(args: list[str]) -> None:
    """Serve only the fixture commands, with independently checked remote writes."""
    if args == ["devices"]:
        serial = SERIAL
        if probe := os.environ.get("HOKACE_FIXTURE_CONNECT_ONCE"):
            try:
                Path(probe).touch(exist_ok=False)
                serial = "other-phone"
            except FileExistsError:
                pass
        print(f"List of devices attached\n{serial}\tdevice")
        return
    if args == ["start-server"]:
        return
    phone = Path(os.environ["HOKACE_FIXTURE_PHONE"])
    layer = phone / "layer"
    installed = phone / "installed.apk"
    assert args[:2] == ["-s", SERIAL], args
    command, *args = args[2:]
    if command == "pull":
        assert args[0] == REMOTE_APK
        shutil.copyfile(installed, args[1])
    elif command == "install":
        assert args[0] == "-r"
        from axml_set_debuggable import is_debuggable
        with ZipFile(args[1]) as archive:
            role = "access" if is_debuggable(archive.read("AndroidManifest.xml")) else "normal"
        shutil.copyfile(args[1], installed)
        with (phone / "mutations").open("a", encoding="utf-8") as trace:
            trace.write(role + "\n")
        print("Success")
    elif command == "push":
        assert args[1].startswith("/data/local/tmp/hokace/")
        shutil.copyfile(args[0], phone / Path(args[1]).name)
    elif command == "exec-out":
        directories = {
            f"run-as {PACKAGE} tar -cf - -C files/QtsVFSCache packages Watchdog": ("packages", "Watchdog"),
            f"run-as {PACKAGE} tar -cf - -C files/QtsVFSCache Watchdog": ("Watchdog",),
        }
        assert len(args) == 1 and args[0] in directories, args
        with tarfile.open(fileobj=sys.stdout.buffer, mode="w|") as archive:
            for name in directories[args[0]]:
                archive.add(layer / name, arcname=name)
    else:
        assert command == "shell" and len(args) == 1, args
        script = args[0]
        replies = {
            **STATIC_SHELL,
            f"sha256sum '{REMOTE_APK}'": f"{identity(installed)['sha256']}  {REMOTE_APK}",
            f"run-as {PACKAGE} cat files/QtsVFSCache/{PACKAGE_FILE}": (layer / PACKAGE_FILE).read_text(),
        }
        if script in replies:
            print(replies[script])
        elif script.startswith(f"run-as {PACKAGE} sh -c "):
            import re as _re
            import shlex as _shlex

            outer = _shlex.split(script)[-1]
            # _locked ends with: exec /system/bin/sh -c <body> 9>&9
            body = _shlex.split(outer)[-2]
            if body.startswith("cd files/QtsVFSCache || exit 1;"):
                for path in sorted(layer.rglob("*")):
                    name = path.relative_to(layer).as_posix()
                    if path.is_dir():
                        print(f"D {name}")
                    else:
                        info = identity(path)
                        print(f"F {info['sha256']} {info['size']} {name}")
            elif " && mv -f " in body:
                m = _re.search(r"cp (/data/local/tmp/hokace/\S+) \S+ && .*? && mv -f \S+ files/QtsVFSCache/(\S+)", body)
                assert m is not None, body
                upload_path, rel_name = m.group(1), m.group(2)
                assert rel_name in {
                    PACKAGE_FILE, "packages/1/1.db", SHARD_FILE, "Watchdog/state",
                }, rel_name
                upload = phone / Path(upload_path).name
                target = layer / rel_name
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(upload, target)
                info = identity(target)
                with (phone / "mutations").open("a", encoding="utf-8") as trace:
                    trace.write(f"write {info['sha256']}\n")
            elif " && rm -f files/QtsVFSCache/" in body and ".tmp" not in body:
                m = _re.search(r"&& rm -f files/QtsVFSCache/(\S+)", body)
                assert m is not None, body
                rel_name = m.group(1)
                assert rel_name == "Watchdog/state", rel_name
                target = layer / rel_name
                target.unlink()
                with (phone / "mutations").open("a", encoding="utf-8") as trace:
                    trace.write("remove Watchdog/state\n")
            elif " && rm -f files/QtsVFSCache/" in body and ".tmp" in body:
                pass
            elif "mkdir -p files/QtsVFSCache/" in body:
                m = _re.search(r"mkdir -p files/QtsVFSCache/(\S+)", body)
                assert m is not None, body
                (layer / m.group(1)).mkdir(parents=True, exist_ok=True)
            else:
                raise AssertionError(f"Unexpected locked shell body: {body}")
        elif script.startswith("[ ! -L /data ] && ") and "mkdir -p /data/local/tmp/hokace/" in script:
            pass
        elif script.startswith("# hok-file-transaction "):
            marker = json.loads(script.splitlines()[0].removeprefix("# hok-file-transaction "))
            operation = marker["operation"]
            if operation == "inventory":
                for path in sorted(layer.rglob("*")):
                    name = path.relative_to(layer).as_posix()
                    if path.is_dir():
                        print(f"D {name}")
                    else:
                        info = identity(path)
                        print(f"F {info['sha256']} {info['size']} {name}")
            elif operation == "directory":
                (layer / marker["name"]).mkdir(parents=True, exist_ok=True)
            elif operation == "clear_temp":
                pass
            elif operation == "remove":
                assert marker["name"] == "Watchdog/state", marker
                target = layer / marker["name"]
                assert identity(target) == marker["before"], marker
                target.unlink()
                with (phone / "mutations").open("a", encoding="utf-8") as trace:
                    trace.write("remove Watchdog/state\n")
            else:
                assert operation == "write" and marker["name"] in {
                    PACKAGE_FILE, "packages/1/1.db", SHARD_FILE, "Watchdog/state",
                }, marker
                target = layer / marker["name"]
                upload = phone / Path(marker["upload"]).name
                assert identity(target) == marker["before"]
                assert identity(upload) == marker["after"]
                shutil.copyfile(upload, target)
                with (phone / "mutations").open("a", encoding="utf-8") as trace:
                    trace.write(f"write {marker['after']['sha256']}\n")
        elif script.startswith("# hok-file-upload ") or (
            script.startswith("[ ! -L /data/local/tmp/hokace/") and "chmod 644 " in script
        ):
            pass
        elif script.startswith("rm -f /data/local/tmp/hokace/"):
            (phone / Path(script.removeprefix("rm -f ")).name).unlink()
        else:
            raise AssertionError(f"Unexpected shell command: {script}")


def build_fake_adb(base: Path) -> Path:
    # Inherit stdin/stdout and forward Windows argv unchanged so both apps
    # exercise their real ADB process adapters.
    launcher = base / "fixture.rs"
    script = base / "fake_adb.py"
    shutil.copyfile(Path(__file__), script)
    replies = ",\n".join(f"({json.dumps(key)}, {json.dumps(value)})" for key, value in STATIC_SHELL.items())
    launcher.write_text(f"""
fn main() {{
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() == 4 && args[..3] == ["-s", "{SERIAL}", "shell"] {{
        for (command, reply) in [{replies}] {{
            if args[3] == command {{
                println!("{{reply}}");
                return;
            }}
        }}
    }}
    let status = std::process::Command::new({json.dumps(sys._base_executable)})
        .arg({json.dumps(str(script))}).arg("--fake-adb")
        .args(args).status().unwrap();
    std::process::exit(status.code().unwrap_or(1));
}}
""", encoding="utf-8")
    bundle = base / "bundle"
    (bundle / "adb").mkdir(parents=True)
    subprocess.run(["rustc", str(launcher), "-o", str(bundle / "adb" / "adb.exe")], check=True)
    return bundle


def main(extension: Path, apk: Path | None, game: Path | None, only: str | None) -> None:
    root = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(root / "app"))
    import patcher_core
    import codec_backend

    loader = importlib.machinery.ExtensionFileLoader("hok_codecs", str(extension.resolve()))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    native = importlib.util.module_from_spec(spec)
    loader.exec_module(native)

    class Ui:
        def __init__(self) -> None:
            self.events: list[dict] = []

        def log(self, line: str) -> None:
            raise AssertionError(f"Unexpected work: {line}")

        def run_event(self, event: dict) -> None:
            self.events.append(event)

    # Python's journal temp names include two generation UUIDs and a third
    # random suffix. Keep the work root short enough for legacy Windows paths.
    with tempfile.TemporaryDirectory(prefix="hw-") as temporary:
        base = Path(temporary)
        work = base / "work"
        work.mkdir()
        state = base / "state"
        settings = state / "settings.json"
        results = []
        with patch.object(patcher_core, "SETTINGS", settings), patch.object(
            codec_backend, "native_module", return_value=native
        ), patch.object(patcher_core, "Adb", side_effect=AssertionError("Unexpected ADB")):
            for backend in ("python", "native"):
                with patch.dict(os.environ, {"HOK_WINDOWS_WORKFLOW": backend}):
                    ui = Ui()
                    result = patcher_core.Patcher(ui, work, recovery_only=True).run()
                    results.append((result, ui.events))
        assert results[0] == results[1]
        assert results[0][0] == {"nothing_to_recover": True}
        assert not (work / "sessions" / "run-intent.json").exists()
        request = json.dumps({"work": str(work), "state": str(state), "resources": str(base),
                              "adb": str(base / "no-adb.exe"), "recovery_only": True})

        def no_callback(*args: object) -> str:
            raise AssertionError(f"Unexpected native callback: {args}")

        assert json.loads(native.windows_mobile_run(request, no_callback)) == {
            "ok": {"nothing_to_recover": True}
        }
        print("Windows workflow recovery-only startup: Python and Rust match, no ADB")

        def full_disk(operation: str, payload: str) -> str:
            assert operation == "select"
            assert Path(json.loads(payload)) == work
            raise patcher_core.PatchError("error_work_dir_full", path=work, free="0.1")

        fresh = json.loads(request)
        fresh["recovery_only"] = False
        error = json.loads(native.windows_mobile_run(json.dumps(fresh), full_disk))["error"]
        assert error["key"] == "error_work_dir_full", error
        assert error["values"] == {"path": str(work), "free": "0.1"}
        assert not (work / "sessions" / "run-intent.json").exists()
        print("Windows workflow preserves the localized low-space error before claiming a run")

        store = patcher_core.RunStore(state)
        pending = work / "sessions" / "legacy" / "delta.pending.bin"
        pending.parent.mkdir(parents=True)
        pending.write_bytes(b"legacy pending data")
        before = store.discover(work)
        assert before and before[0]["kind"] != "authorized"

        with patch.object(patcher_core, "SETTINGS", settings), patch.dict(
            os.environ, {"HOK_WINDOWS_WORKFLOW": "python"}
        ), patch.object(patcher_core, "Adb", side_effect=AssertionError("Unexpected ADB")):
            try:
                patcher_core.Patcher(Ui(), work, recovery_only=True).run()
            except patcher_core.PatchError as error:
                python_message = str(error)
            else:
                raise AssertionError("Python accepted an unauthorized pending run")

        error = json.loads(native.windows_mobile_run(request, no_callback))["error"]
        assert error["key"] == "error_run_pending", error
        assert str(patcher_core.PatchError(error["key"], **error["values"])) == python_message
        assert store.discover(work) == before
        assert pending.read_bytes() == b"legacy pending data"
        print("Windows workflow unauthorized pending run: Python and Rust refuse identically")

        pending.unlink()
        target = {"serial": SERIAL, "android_user": 0,
                  "package": "com.tencent.tmgp.osgame"}
        with store.claim(work, target) as owner:
            owner.authorize("remove", "en")
            owner.stop()
            before = store.load(work)
            try:
                store.claim(work, target, run_id=before["run_id"])
            except patcher_core.SessionError as error:
                assert error.key == "error_run_busy", error
            else:
                raise AssertionError("Python reclaimed a held run")
            error = json.loads(native.windows_mobile_run(request, no_callback))["error"]
            assert error["class"] == "SessionError", error
            assert error["message"].startswith("error_run_busy:"), error
            assert store.load(work) == before
            assert before["stop_requested"] is True
        print("Windows workflow held Stop request: Rust honors the Python owner's lock")

        if apk is None:
            return
        bundle = build_fake_adb(base)
        resume_work = base / "resume"
        resume_work.mkdir()
        # Give this case a separate registry so the stopped run above stays pending.
        resume_state = base / "resume-state"
        resume_store = patcher_core.RunStore(resume_state)
        with resume_store.claim(resume_work, target) as owner:
            owner.authorize("translate", "en")
        connection_events = []

        def resume_full_disk(operation: str, payload: str) -> str:
            if operation == "control":
                return '{}'
            if operation == "run_event":
                connection_events.append(json.loads(payload)[:2])
                return 'null'
            assert operation == "check_work_dir"
            assert Path(json.loads(payload)) == resume_work
            raise patcher_core.PatchError("error_work_dir_full", path=resume_work, free="0.1")

        resume = {**json.loads(request), "work": str(resume_work), "state": str(resume_state),
                  "adb": str(bundle / "adb" / "adb.exe")}
        with patch.dict(os.environ, {"HOKACE_FIXTURE_CONNECT_ONCE": str(base / "first-probe")}):
            error = json.loads(native.windows_mobile_run(json.dumps(resume), resume_full_disk))["error"]
        assert error["key"] == "error_work_dir_full", error
        assert error["values"] == {"path": str(resume_work), "free": "0.1"}
        saved = resume_store.load(resume_work)
        assert saved["lifecycle"] == "preparing"
        assert saved["children"] == {}
        assert connection_events == [["continuing", "reconcile"], ["waiting", "connect_saved_phone"]]
        print("Windows workflow waits for the saved phone and rechecks disk space before APK preparation")
        exercise_workflows(base, bundle, apk, game, only, patcher_core, codec_backend, native)


def exercise_workflows(base: Path, bundle: Path, apk: Path, game: Path | None, only: str | None,
                       core, codecs, native) -> None:
    import apk_tools
    import pristine_delta
    from axml_set_debuggable import patch as set_debuggable
    from run_artifacts import verify_receipt
    from pipeline_case import _without_work

    key_der = (core.BUNDLE / "key" / "key.pk8").read_bytes()
    cert_der = (core.BUNDLE / "key" / "cert.der").read_bytes()
    unsigned = base / "fixture-unsigned.apk"
    normal = base / "fixture-normal.apk"
    manifest = set_debuggable(core.apk_manifest(apk), debuggable=False)
    with ZipFile(unsigned, "w") as archive:
        archive.writestr("AndroidManifest.xml", manifest)
    apk_tools.sign_v2(unsigned, normal, key_der, cert_der)
    assert not apk_tools.apk_identity(normal)["debuggable"]

    original = b"fixture pristine shard"
    translated = b"fixture rewritten shard"
    pristine = base / "pristine-fixture"
    staged = base / "translated-fixture"
    for layer, data in ((pristine, original), (staged, translated)):
        (layer / "1").mkdir(parents=True)
        (layer / "1" / "1_0.db").write_bytes(data)
    delta = pristine_delta.make(pristine, staged)
    file = {"size": 1, "sha256": "1" * 64}
    producer = {"schema": 1, "complete": True, "kind": "windows-frozen", "components": {
        "executable": file, "bundle": {"manifest_key": "2" * 64, "files": 1},
        "native": {"module": file},
    }}

    class Ui:
        def __init__(self, control: str | None) -> None:
            self.control = control
            self.events = []
            self.lines = []

        def log(self, line: str) -> None:
            self.lines.append(line)

        def run_event(self, event: dict) -> None:
            self.events.append(event["state"])

        def set_step(self, key: str, state: str, detail: str = "") -> None:
            if self.control and (key, state) == ("pull", "done"):
                self.patcher.queue_control(**{self.control: True})
                self.control = None

        def set_device(self, text: str, connected: bool) -> None:
            assert connected, text

    def run_case(backend: str, control: str | None, *, remove: bool = True) -> tuple:
        action = "r" if remove else "i"
        case = base / f"{backend[0]}-{action}-{control or 'go'}"
        work, phone = case / "w", case / "phone"
        keep = work / "pristine"
        keep.mkdir(parents=True)
        packages = phone / "layer" / "packages"
        (packages / "1").mkdir(parents=True)
        if remove:
            pristine_delta.write(delta, keep / "delta.bin")
            (phone / "layer" / PACKAGE_FILE).write_bytes(b'{"version":"fixture"}')
            (packages / "1" / "1.db").write_bytes(b"fixture index")
            (phone / "layer" / SHARD_FILE).write_bytes(translated)
        else:
            for name in ("1.db", "1_0.db", "1.info"):
                shutil.copyfile(game / "1" / name, packages / "1" / name)
        (phone / "layer" / "Watchdog").mkdir()
        (phone / "layer" / "Watchdog" / "state").write_bytes(b"fixture watchdog")
        shutil.copyfile(normal, phone / "installed.apk")
        (phone / "mutations").touch()
        settings = case / "state" / "settings.json"
        app = Path(core.__file__).parent
        with patch.dict(os.environ, {
            "HOK_WINDOWS_WORKFLOW": backend, "HOK_APK": "python", "HOK_PIPELINE": "python",
            "HOK_ASTC_ENCODER": "python",
            "HOKACE_FIXTURE_PHONE": str(phone),
            "PYTHONPATH": os.pathsep.join(map(str, (app, app.parent / "tools"))),
        }), patch.object(core, "SETTINGS", settings), patch.object(
            codecs, "native_module", return_value=native
        ), patch.object(codecs, "_NATIVE", None), patch.object(
            core.Patcher, "producer_identity", return_value=producer
        ), patch.object(
            core, "check_work_dir"
        ), patch.object(core, "free_space", return_value=16 * 1024**3), patch.object(
            shutil, "disk_usage", return_value=SimpleNamespace(free=16 * 1024**3)
        ), patch.object(
            sys.modules["adb_device"], "BUNDLE", bundle
        ):
            def run(recovery_only: bool, requested: str | None) -> tuple:
                ui = Ui(requested)
                ui.patcher = core.Patcher(ui, work, remove=remove, recovery_only=recovery_only)
                try:
                    outcome = ui.patcher.run()
                except core.PatchError as error:
                    if error.keys not in {("error_cancelled",), ("error_close_preserved",)}:
                        adb_error = phone / "adb-error"
                        detail = adb_error.read_text(encoding="utf-8") if adb_error.exists() else ""
                        raise AssertionError((backend, control, ui.lines, detail)) from error
                    outcome = error.keys
                saved = core.RunStore(settings.parent).load(work)
                assert all(name in saved["children"] for name in ("apk_session", "data_session")), saved
                session = work / "sessions" / saved["children"]["data_session"]
                completion = session / "completion-receipt.json"
                installed = apk_tools.apk_identity(phone / "installed.apk")
                assert not installed["debuggable"]
                if completion.exists():
                    completion = json.loads(completion.read_text(encoding="utf-8"))
                    assert completion["result"] == outcome
                    assert completion["normal"] == installed
                    layer = phone / "layer"
                    assert completion["files"] == {
                        path.relative_to(layer).as_posix(): identity(path)
                        for path in layer.rglob("*") if path.is_file()
                    }
                    build = session / "build-attempts" / saved["children"]["build_attempt"] / "committed"
                    assert verify_receipt(build, stage="staged")["run_id"] == saved["run_id"]
                    terminal = completion["outcome"]
                else:
                    terminal = None
                if saved["lifecycle"] == "cancelled":
                    assert ui.events[-1] == "cancelled"
                watchdog = phone / "layer" / "Watchdog" / "state"
                if terminal is None:
                    assert watchdog.read_bytes() == b"fixture watchdog"
                else:
                    assert not watchdog.exists()
                return (_without_work(outcome, str(session)), saved["lifecycle"], saved["stop_requested"],
                        saved["close_preserves_continuation"],
                        (phone / "layer" / SHARD_FILE).read_bytes(),
                        (phone / "mutations").read_text().splitlines(),
                        (keep / "delta.bin").exists(),
                        terminal)

            first = run(False, control)
            return (first, run(True, None)) if control == "close" else (first,)

    for control in (None, "stop", "close"):
        if only not in (None, control or "remove"):
            continue
        reference = run_case("python", control)
        actual = run_case("native", control)
        assert actual == reference, (control, reference, actual)
        if control == "stop":
            assert actual[0][:3] == (("error_cancelled",), "cancelled", True)
            assert actual[0][4:] == (translated, ["access", "normal"], True, None)
        else:
            assert actual[-1][0] == {"packages": [], "removed": ["1/1_0.db"]}, actual[-1]
            assert actual[-1][1] == "finalized" and actual[-1][4] == original
            assert actual[-1][-2:] == (False, "verified_complete")
        print(f"Windows workflow Remove ({control or 'uninterrupted'}): Python and Rust match")
    if game is not None and only in (None, "install"):
        reference = run_case("python", None, remove=False)
        actual = run_case("native", None, remove=False)
        assert actual == reference, (reference, actual)
        assert actual[0][0]["packages"] and actual[0][-2:] == (True, "verified_complete")
        print("Windows workflow Install (package 1): Python and Rust match")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fake-adb"]:
        try:
            fake_adb(sys.argv[2:])
        except Exception:
            import traceback

            with (Path(os.environ["HOKACE_FIXTURE_PHONE"]) / "adb-error").open(
                "a", encoding="utf-8"
            ) as errors:
                traceback.print_exc(file=errors)
            raise
    else:
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("extension", type=Path)
        parser.add_argument("apk", type=Path, nargs="?", help="read-only APK used as the manifest source")
        parser.add_argument("game", type=Path, nargs="?", help="read-only package root for Install")
        parser.add_argument("--only", choices=("remove", "stop", "close", "install"))
        args = parser.parse_args()
        if args.only and (args.apk is None or args.only == "install" and args.game is None):
            parser.error("selected case requires an APK and Install also requires the package root")
        main(args.extension, args.apk, args.game, args.only)
