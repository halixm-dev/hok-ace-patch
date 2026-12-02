"""Record `app/patch_session.py` for the Rust port (`hokace-core::patch_session`).

    .venv\\Scripts\\python.exe rust\\harness\\session_tap.py <dir> [--work <scratch>]
    cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-core --example session_replay -- <dir>

Each scenario is a script of ops over one scratch folder (`--work`, default
`build/hokace-session-codex`), which is emptied first. The UUIDs, the clock and the
process id are fixed (uuid n is `00000000-0000-4000-8000-{n:012x}`, the clock's n-th reading is
`2026-11-28T12:00:00.{n:06}+00:00`, pid 4242), both restarting with each scenario. Each line of
`calls.jsonl` is one op: `{"fn", "args", "result", "files"}`, where `files` is every `*.json`
under the scratch folder after the op, by its path relative to the folder.
"""
from __future__ import annotations

import argparse
import datetime as _datetime
import json
import os
import re
import shutil
import subprocess
import sys
import uuid
import zipfile
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "app"), str(ROOT / "tools")]
import patch_session as ps  # noqa: E402
import apk_tools  # noqa: E402
import adb_device  # noqa: E402
import device_transaction  # noqa: E402
from run_artifacts import file_identity  # noqa: E402
from axml_set_debuggable import patch as patch_manifest  # noqa: E402
import pristine_delta  # noqa: E402
import windows_checkpoints  # noqa: E402

PACKAGE = ps.PACKAGE
HEX_A, HEX_B, HEX_C = "a" * 64, "b" * 64, "c" * 64


class Env:
    def __init__(self) -> None:
        self.uuids = 0
        self.clock = 0

    def uuid4(self) -> uuid.UUID:
        self.uuids += 1
        return uuid.UUID(f"00000000-0000-4000-8000-{self.uuids:012x}")

    def now(self) -> _datetime.datetime:
        self.clock += 1
        return _datetime.datetime(2026, 11, 28, 12, 0, 0, self.clock, tzinfo=_datetime.timezone.utc)


ENV = Env()


class _Clock(_datetime.datetime):
    @classmethod
    def now(cls, tz=None):  # noqa: D102 - datetime's own signature
        return ENV.now()


ps.uuid = windows_checkpoints.uuid = SimpleNamespace(uuid4=ENV.uuid4, UUID=uuid.UUID)
ps.datetime = _Clock
ps.os.getpid = lambda: 4242


def failure(error: BaseException) -> dict:
    return {"error": {"class": type(error).__name__, "message": str(error)}}


def jsonable(value):
    if isinstance(value, Path):
        return str(value)
    if isinstance(value, ps.Resume):
        return value.value
    if isinstance(value, dict):
        return {k: jsonable(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [jsonable(v) for v in value]
    return value


def identity(**changes) -> dict:
    value = {"size": 100, "sha256": HEX_A, "package": PACKAGE, "version": 5,
             "signers": [HEX_B], "debuggable": False}
    value.update(changes)
    return value


class Saved:
    def __init__(self, **fields) -> None:
        self.__dict__.update(fields)


class Tap:
    def __init__(self, out: Path, work: Path) -> None:
        self.work = work
        self.stream = (out / "calls.jsonl").open("w", encoding="utf-8")
        self.count = 0
        self.objects: dict[str, object] = {}

    def path(self, name: str) -> str:
        return str(self.work / name) if name else str(self.work)

    def files(self) -> dict:
        found = {}
        for path in sorted(self.work.rglob("*.json")):
            if path.is_file():
                try:
                    found[path.relative_to(self.work).as_posix()] = path.read_text(encoding="utf-8")
                except OSError as error:
                    found[path.relative_to(self.work).as_posix()] = failure(error)
        return found

    def op(self, fn: str, **args):
        try:
            result = {"ok": jsonable(self.run(fn, args))}
        except Exception as error:  # noqa: BLE001 - the failure is the result
            result = failure(error)
        self.stream.write(json.dumps({"fn": fn, "args": args, "result": result, "files": self.files()},
                                     ensure_ascii=False) + "\n")
        self.count += 1
        return result

    def run(self, fn: str, a: dict):
        o = self.objects
        if fn == "reset":
            for item in o.values():
                if isinstance(item, ps.OwnedRun):
                    item.close()
            o.clear()
            shutil.rmtree(self.work, ignore_errors=True)
            self.work.mkdir(parents=True)
            ENV.uuids = ENV.clock = 0
            return None
        if fn == "mkdir":
            Path(self.path(a["path"])).mkdir(parents=True, exist_ok=True)
            return None
        if fn == "write":
            Path(self.path(a["path"])).write_bytes(a["text"].encode("utf-8"))
            return None
        if fn == "copy_fixture":
            shutil.copyfile(ROOT / a["source"], self.path(a["path"]))
            return None
        if fn == "prepared_content":
            return windows_checkpoints.PreparedApks.content(ROOT / a["source"])
        if fn == "write_empty_delta":
            Path(self.path(a["path"])).write_bytes(pristine_delta.encode(pristine_delta.Delta(())))
            return None
        if fn == "active_delta_identity":
            return windows_checkpoints.active_delta_identity(Path(self.path(a["path"])))
        if fn == "adb_client":
            client = object.__new__(adb_device.Adb)
            events = []
            client.boundary = lambda: events.append(["boundary"])
            client.owner = client.serial = client.android_user = None
            client.exe = self.path("adb.exe")
            responses = iter(a["responses"])

            def execute(args, **_kwargs):
                result = next(responses)
                event = args[1:].copy()
                if len(event) >= 3 and event[2] == "pull" and Path(event[-1]).name == "observed.apk":
                    if "fixture" in result:
                        shutil.copyfile(result["fixture"], event[-1])
                    event[-1] = "<observed.apk>"
                events.append(event)
                return SimpleNamespace(stdout=result.get("stdout", ""), stderr=result.get("stderr", ""),
                                       returncode=result.get("returncode", 0))

            with patch.object(adb_device.subprocess, "run", execute):
                if a["serial"] is not None:
                    client.bind(a["serial"], a["user"])
                if a["mode"] == "bind":
                    client.bind(a["args"][0], a["args"][1])
                    value = None
                elif a["mode"] == "shell":
                    value = client.shell(a["args"][0], check=a["check"])
                elif a["mode"] == "exec_out":
                    value = client.exec_out(a["args"][0])
                elif a["mode"] == "installed_identity":
                    value = client.installed_identity()
                elif a["mode"] == "install":
                    value = client.install(Path(a["args"][0]))
                else:
                    value = client.run(*a["args"], check=a["check"])
            return {"value": value, "events": events, "user": client.android_user}
        if fn == "shell_transport":
            trace = []

            def clean(text):
                return re.sub(r"/[0-9a-f-]{36}\.upload", "/upload-id.upload", text)

            def shell(command):
                trace.append(["shell", clean(command)])
                return a.get("output", "")

            def run(*args):
                trace.append(["adb", *map(clean, args)])

            transport = device_transaction.ShellTransport(
                SimpleNamespace(serial=a["serial"], android_user=a["user"], shell=shell, run=run),
                reserve_bytes=a["reserve"],
            )
            transport.bind_target(a["target"])
            operation = a["operation"]
            session = a["session"]
            if operation == "inventory":
                return {"inventory": transport.inventory(session), "trace": trace}
            if operation == "write":
                transport.write(session, a["name"], Path(self.path(a["source"])), a["before"], a["after"])
            if operation == "remove":
                transport.remove(session, a["name"], a["before"])
            if operation == "clear_temp":
                transport.clear_temp(session, a["name"])
            if operation == "directories":
                transport.directories(session, a["names"])
            return {"trace": trace}
        if fn in {"transaction_validate", "transaction_verify_metadata"}:
            tx = object.__new__(device_transaction.DeviceTransaction)
            tx.record = a["record"]
            if fn == "transaction_validate":
                tx.owner = Saved(run_id=a["run_id"], target=a["target"])
                tx.session = a["session"]
                return tx._validate()
            return tx._verify_final_metadata(Path(self.path(a["path"])))
        if fn == "hardlink":
            os.link(self.path(a["source"]), self.path(a["path"]))
            return None
        if fn == "junction":
            subprocess.run(["cmd", "/c", "mklink", "/J", self.path(a["path"]), self.path(a["target"])],
                           check=True, capture_output=True)
            return None
        if fn == "remove":
            Path(self.path(a["path"])).unlink()
            return None
        if fn == "read":
            return Path(self.path(a["path"])).read_text(encoding="utf-8")
        if fn == "validate":
            return ps.validate(a["record"], Path(a["root"]))
        if fn == "validate_apk_identity":
            return ps.validate_apk_identity(a["value"])
        if fn == "next_action":
            return ps.next_action(a["record"])
        if fn == "resume_point":
            return ps.resume_point(Saved(**a["saved"]))
        if fn == "iso":
            return _datetime.datetime.fromisoformat(a["text"]).tzinfo is not None
        if fn == "exact_root":
            return ps.exact_root(Path(a["path"]))
        if fn == "store":
            o[a["name"]] = ps.RunStore(Path(self.path(a["state"])))
            return None
        if fn == "discover":
            selected = a.get("selected")
            return o[a["store"]].discover(Path(self.path(selected)) if selected is not None else None)
        if fn == "load":
            return o[a["store"]].load(Path(self.path(a["root"])))
        if fn == "claim":
            run_id = a.get("run_id")
            if "run_id_of" in a:
                run_id = o[a["run_id_of"]].run_id
            run = o[a["store"]].claim(Path(self.path(a["root"])), a["target"], run_id=run_id)
            o[a["run"]] = run
            return {"run_id": run.run_id, "record": run.record}
        run = o.get(a.get("run"))
        if fn == "transaction_prepare":
            transport = SimpleNamespace(inventory=lambda _: {"files": a["live"], "directories": a["directories"]})
            tx = device_transaction.DeviceTransaction(run, transport)
            outputs = {name: Path(self.path(path)) if path is not None else None for name, path in a["outputs"].items()}
            metadata = {name: Path(self.path(path)) for name, path in a["metadata"].items()}
            return tx.prepare(outputs, metadata, remove_delta=a["remove_delta"], initial_cycle=a["cycle"])
        if fn in {"transaction_apply", "transaction_rollback", "transaction_reapply", "transaction_finalize"}:
            live = dict(a["live"])
            trace = []

            def write(_, name, source, before, after):
                trace.append(["write", name, before, after])
                assert live.get(name) == before and file_identity(source) == after
                live[name] = after
                if a.get("lose_reply"):
                    raise RuntimeError("simulated lost reply")

            def remove(_, name, before):
                trace.append(["remove", name, before])
                assert live.pop(name) == before

            transport = SimpleNamespace(
                inventory=lambda _: {"files": live, "directories": a["directories"]},
                write=write, remove=remove,
                clear_temp=lambda _, name: trace.append(["clear", name]),
                directories=lambda _, names: trace.append(["directories", names]),
            )
            tx = device_transaction.DeviceTransaction(run, transport)
            if fn == "transaction_finalize":
                def verify_normal():
                    trace.append(["verify_normal"])
                    if a.get("fail_normal"):
                        raise RuntimeError("simulated normal APK failure")
                tx.finalize(Path(self.path(a["path"])), verify_normal)
            else:
                getattr(tx, fn.removeprefix("transaction_"))()
            return {"trace": trace, "live": live}
        if fn in {"transaction_material", "transaction_reconcile"}:
            transport = SimpleNamespace(inventory=lambda _: {"files": a.get("live", {})})
            tx = device_transaction.DeviceTransaction(run, transport)
            if fn == "transaction_reconcile":
                return tx.reconcile()
            return tx.verify_material(outputs=a["outputs"])
        if fn == "prune_sessions":
            return [str(path) for path in windows_checkpoints.prune_sessions(run, Path(self.path(a["keep"])))]
        if fn.startswith("checkpoint_"):
            checkpoints = windows_checkpoints.Checkpoints(run, Path(self.path(a["session"])))
            if fn == "checkpoint_snapshot":
                return checkpoints.snapshot()
            if fn == "checkpoint_identity":
                return checkpoints.identity(a["apks"], a["producer"], snapshot_only=a["snapshot_only"])
            if fn == "checkpoint_verify_snapshot":
                return checkpoints.verify_snapshot(a["apks"], a["live"])
            if fn == "checkpoint_publish_snapshot":
                return checkpoints.publish_snapshot(a["apks"], a["producer"])
            if fn == "checkpoint_owned_attempt":
                return windows_checkpoints.owned_attempt(run, Path(self.path(a["session"])), a["kind"])
            if fn == "checkpoint_publish_build":
                return checkpoints.publish_build(Path(self.path(a["root"])), a["identity"], remove=a["remove"])
            if fn == "checkpoint_build_root":
                return checkpoints.build_root()
            if fn == "checkpoint_reset_pristine":
                return checkpoints.reset_pristine_input()
            if fn == "checkpoint_verify_build":
                return checkpoints.verify_build(a["identity"])
        if fn == "authorize":
            return run.authorize(a["action"], a["language"])
        if fn == "update":
            return run.update(**a["changes"])
        if fn == "stop":
            return run.stop()
        if fn == "preserve_close":
            return run.preserve_close()
        if fn == "apply_control":
            return run.apply_control(stop=a["stop"], close=a["close"])
        if fn == "winding_down":
            return run.winding_down
        if fn == "read_only":
            run.dispatch_read_only = a["value"]
            return None
        if fn == "begin_attempt":
            return run.begin_attempt(a["key"], destructive=a.get("destructive", False),
                                     safety_recovery=a.get("safety_recovery", False))
        if fn == "attempt":
            operation = ps.Operation(a["key"], safety=a.get("safety", False), destructive=a.get("destructive", False))
            with run.attempt(operation, retained_invalid=a.get("retained_invalid", False),
                             failure=a.get("failure")) as number:
                if a["outcome"] == "raise":
                    raise RuntimeError("boom")
                return number
        if fn == "complete_observed":
            return run.complete_observed(a["key"])
        if fn == "rearm_idempotent":
            return run.rearm_idempotent()
        if fn == "record_failure":
            return run.record_failure(a["key"], a["failure"])
        if fn == "complete_attempt":
            return run.complete_attempt(a["key"], reconciled_success=a["reconciled"])
        if fn == "invalidate_checkpoint":
            return run.invalidate_checkpoint(a["key"], retained_proof_invalid=a["proof"])
        if fn == "wait":
            return run.wait(a["key"], a["reason"])
        if fn == "rearm":
            return run.rearm(a["key"], safe_idempotent=a["safe"], explicit_retry=a["explicit"],
                             safety_recovery=a.get("safety", False))
        if fn == "close":
            return run.close()
        if fn == "journal":
            journal = ps.ApkJournal(run, create=a["create"])
            o[a["name"]] = journal
            return {"directory": str(journal.directory), "record": journal.record}
        journal = o.get(a.get("journal"))
        if fn.startswith("prepared_"):
            with zipfile.ZipFile(ROOT / a["manifest_apk"]) as archive:
                manifest = archive.read("AndroidManifest.xml")
            prepared = windows_checkpoints.PreparedApks(run, journal, a["producer"])
            role = a["role"]
            if fn == "prepared_identity":
                return prepared.identity(role, manifest)
            if fn == "prepared_publish":
                return prepared.publish(role, manifest)
            if fn == "prepared_verify":
                return prepared.verify(role, manifest)
        if fn == "journal_load":
            return journal.load()
        if fn == "journal_update":
            return journal.update(**a["changes"])
        if fn == "journal_apk":
            return journal.apk(a["role"])
        raise ValueError(f"unknown op {fn}")


TARGET = {"serial": "R5CT1234", "android_user": 0, "package": PACKAGE}


def record_for(root: str, **changes) -> dict:
    record = {"schema": 1, "run_id": "00000000-0000-4000-8000-000000000001", "action": "translate",
              "language": "en", "provider": "adb", "target": dict(TARGET), "work_root": root,
              "authorized_at": "2026-11-28T12:00:00.000001+00:00", "authorization_source": "explicit_start",
              "lifecycle": "authorized", "continuation": True, "stop_requested": False,
              "close_preserves_continuation": False, "children": {}, "retry": {}, "consents": {}, "revision": 0}
    record.update(changes)
    return record


def retry_item(**changes) -> dict:
    item = {"attempts": 1, "failures": 0, "last_failure": None, "exhausted": False, "waiting": None,
            "completed": False}
    item.update(changes)
    return item


def pure(tap: Tap) -> None:
    tap.op("reset")
    root = tap.path("run")
    tap.op("validate", record=record_for(root), root=root)
    mutations = [
        {"schema": 2}, {"schema": True}, {"schema": "1"}, {"run_id": "not-a-uuid"},
        {"run_id": "00000000-0000-4000-8000-00000000000A"}, {"work_root": root + "\\x"},
        {"action": "other"}, {"action": "remove"}, {"action": "first_setup"}, {"language": "fr"},
        {"language": "id"}, {"provider": "root"}, {"lifecycle": "done"}, {"lifecycle": "waiting"},
        {"authorization_source": "auto"}, {"authorized_at": 5}, {"authorized_at": "2026-11-28"},
        {"authorized_at": "2026-11-28T12:00:00"}, {"authorized_at": "2026-11-28T12:00:00Z"},
        {"authorized_at": "2026-11-28T12:00:00+07:00"}, {"authorized_at": "2026-11-28 12:00+0700"},
        {"authorized_at": "20261128T120000+00:00"}, {"authorized_at": "2026-13-28T12:00:00+00:00"},
        {"authorized_at": "2026-02-30T12:00:00+00:00"}, {"authorized_at": "2026-11-28T25:00:00+00:00"},
        {"authorized_at": "2026-11-28T12:00:00.5+00:00"}, {"authorized_at": "garbage"},
        {"authorized_at": "2026-11-28T12:00:00+24:00"}, {"authorized_at": "2026-11-28T12:00:00+23:59"},
        {"target": {"serial": "R5CT 1234", "android_user": 0, "package": PACKAGE}},
        {"target": {"serial": "", "android_user": 0, "package": PACKAGE}},
        {"target": {"serial": "x" * 257, "android_user": 0, "package": PACKAGE}},
        {"target": {"serial": "192.168.1.5:5555", "android_user": 10, "package": PACKAGE}},
        {"target": {"serial": "R5", "android_user": -1, "package": PACKAGE}},
        {"target": {"serial": "R5", "android_user": True, "package": PACKAGE}},
        {"target": {"serial": "R5", "android_user": 0, "package": "other"}},
        {"target": {"serial": "R5", "android_user": 0}}, {"target": "R5"},
        {"continuation": 1}, {"stop_requested": None}, {"close_preserves_continuation": "no"},
        {"stop_requested": True}, {"stop_requested": True, "continuation": False},
        {"revision": -1}, {"revision": True}, {"revision": 7},
        {"children": {"apk_session": "bad"}}, {"children": {"apk_session": "00000000-0000-4000-8000-000000000009"}},
        {"children": []}, {"consents": {"x": {}}}, {"retry": []},
        {"children": {str(i): "00000000-0000-4000-8000-000000000009" for i in range(65)}},
        {"retry": {"": retry_item()}}, {"retry": {"k" * 257: retry_item()}}, {"retry": {"k": retry_item()}},
        {"retry": {"k": retry_item(attempts=3)}}, {"retry": {"k": retry_item(attempts=2)}},
        {"retry": {"k": retry_item(attempts=2, exhausted=True)}},
        {"retry": {"k": retry_item(failures=2)}}, {"retry": {"k": retry_item(attempts=0, completed=True)}},
        {"retry": {"k": retry_item(last_failure=5)}}, {"retry": {"k": retry_item(waiting="update")}},
        {"retry": {"k": retry_item(exhausted=1)}}, {"retry": {"k": {"attempts": 1}}},
        {"retry": {"k": retry_item(attempts=True)}},
    ]
    for change in mutations:
        tap.op("validate", record=record_for(root, **change), root=root)
    missing = record_for(root)
    del missing["consents"]
    tap.op("validate", record=missing, root=root)
    extra = record_for(root, extra=1)
    tap.op("validate", record=extra, root=root)

    tap.op("validate_apk_identity", value=identity())
    for change in [{"size": 0}, {"size": 4 * 1024**3}, {"size": 4 * 1024**3 + 1}, {"size": True}, {"size": "1"},
                   {"sha256": "A" * 64}, {"sha256": "a" * 63}, {"sha256": 5}, {"package": "x"},
                   {"version": -1}, {"version": 0}, {"version": False}, {"debuggable": 0},
                   {"debuggable": True}, {"signers": []}, {"signers": [HEX_B] * 2},
                   {"signers": [HEX_C, HEX_B]}, {"signers": [HEX_B, HEX_C]}, {"signers": HEX_B},
                   {"signers": [5]}, {"signers": [HEX_A] * 17}]:
        tap.op("validate_apk_identity", value=identity(**change))
    tap.op("validate_apk_identity", value={"size": 1})
    tap.op("validate_apk_identity", value=[1])

    for lifecycle in ps.LIFECYCLES:
        for change in [{}, {"stop_requested": True, "continuation": False}, {"continuation": False},
                       {"action": "first_setup"}, {"action": "redownload"},
                       {"retry": {"k": retry_item(attempts=2, exhausted=True)}},
                       {"retry": {"k": retry_item(attempts=2, exhausted=True, completed=True)}}]:
            tap.op("next_action", record=record_for(root, lifecycle=lifecycle, **change))

    phases = [None, "prepared", "ready", "install_intent"]
    tx = [None, "applying", "payload_verified", "finalizing", "finalized", "rolled_back"]
    for apk_session in (False, True):
        for normal in (False, True):
            for unconverted in (False, True):
                for phase in phases:
                    for access in (False, True):
                        for tx_phase in tx:
                            for stop in (False, True):
                                tap.op("resume_point", saved={
                                    "apk_session": apk_session, "normal_recorded": normal,
                                    "source_unconverted": unconverted, "setup_phase": phase,
                                    "access_unrecorded": access, "tx_phase": tx_phase, "stop_requested": stop})

    tap.op("mkdir", path="dir\\inner")
    tap.op("write", path="dir\\file.txt", text="x")
    tap.op("mkdir", path="target")
    tap.op("junction", path="link", target="target")
    for path in [tap.path("dir"), tap.path("dir\\inner"), tap.path("missing\\deeper"), tap.path("dir\\file.txt"),
                 tap.path("link"), tap.path("link\\inner"), "relative\\path", tap.path("dir\\..\\dir"),
                 tap.path("DIR"), tap.path("dir\\")]:
        tap.op("exact_root", path=path)


def lifecycle(tap: Tap) -> None:
    tap.op("reset")
    tap.op("mkdir", path="run")
    tap.op("store", name="s", state="state")
    tap.op("claim", store="s", root="missing", target=TARGET, run="bad")
    tap.op("claim", store="s", root="run", target={**TARGET, "serial": "bad serial"}, run="bad")
    tap.op("claim", store="s", root="run", target=TARGET, run="r")
    tap.op("claim", store="s", root="run", target=TARGET, run="busy")
    tap.op("update", run="r", changes={"lifecycle": "preparing"})
    tap.op("authorize", run="r", action="translate", language="en")
    tap.op("authorize", run="r", action="translate", language="en")
    tap.op("update", run="r", changes={"language": "id"})
    tap.op("update", run="r", changes={"lifecycle": "staged"})
    for step in ["preparing", "snapshot", "building", "staged", "applying"]:
        tap.op("update", run="r", changes={"lifecycle": step})
    tap.op("begin_attempt", run="r", key="file_apply")
    tap.op("begin_attempt", run="r", key="file_apply")
    tap.op("begin_attempt", run="r", key="file_apply")
    tap.op("next_action", record=json.loads((tap.work / "run" / "sessions" / "run-intent.json").read_text()))
    tap.op("rearm_idempotent", run="r")
    tap.op("attempt", run="r", key="files_push", outcome="ok")
    tap.op("attempt", run="r", key="files_push", outcome="ok")
    tap.op("attempt", run="r", key="build_stage", outcome="raise")
    tap.op("attempt", run="r", key="build_stage", outcome="raise", failure="build_failed")
    tap.op("attempt", run="r", key="uninstall_x", destructive=True, outcome="raise")
    tap.op("attempt", run="r", key="uninstall_x", destructive=True, outcome="ok")
    tap.op("rearm_idempotent", run="r")
    tap.op("invalidate_checkpoint", run="r", key="files_push", proof=True)
    tap.op("invalidate_checkpoint", run="r", key="files_push", proof=False)
    tap.op("attempt", run="r", key="files_push", retained_invalid=True, outcome="ok")
    tap.op("begin_attempt", run="r", key="snapshot_pull")
    tap.op("complete_observed", run="r", key="snapshot_pull")
    tap.op("complete_observed", run="r", key="never_started")
    tap.op("record_failure", run="r", key="missing", failure="x")
    tap.op("complete_attempt", run="r", key="snapshot_pull", reconciled=False)
    tap.op("read_only", run="r", value=True)
    tap.op("begin_attempt", run="r", key="prepare_x")
    tap.op("begin_attempt", run="r", key="control_reconcile_1")
    tap.op("begin_attempt", run="r", key="prepare_y", safety_recovery=True)
    tap.op("read_only", run="r", value=False)
    tap.op("wait", run="r", key="update_wait", reason="game update")
    tap.op("update", run="r", changes={"lifecycle": "finalized"})
    tap.op("update", run="r", changes={"lifecycle": "applying"})
    tap.op("update", run="r", changes={"lifecycle": "payload_verified"})
    tap.op("update", run="r", changes={"lifecycle": "attention"})
    tap.op("begin_attempt", run="r", key="file_x")
    tap.op("begin_attempt", run="r", key="file_x", safety_recovery=True)
    tap.op("begin_attempt", run="r", key="file_y", safety_recovery=True, destructive=True)
    tap.op("rearm", run="r", key="file_x", safe=True, explicit=False)
    tap.op("rearm", run="r", key="file_x", safe=True, explicit=True)
    tap.op("winding_down", run="r")
    tap.op("apply_control", run="r", stop=False, close=True)
    tap.op("apply_control", run="r", stop=True, close=True)
    tap.op("apply_control", run="r", stop=True, close=True)
    tap.op("winding_down", run="r")
    tap.op("update", run="r", changes={"stop_requested": False})
    tap.op("update", run="r", changes={"continuation": True})
    tap.op("rearm", run="r", key="file_x", safe=True, explicit=True)
    tap.op("rearm", run="r", key="file_x", safe=True, explicit=True, safety=True)
    tap.op("invalidate_checkpoint", run="r", key="files_push", proof=True)
    tap.op("begin_attempt", run="r", key="file_z")
    tap.op("begin_attempt", run="r", key="file_z", safety_recovery=True)
    tap.op("rearm_idempotent", run="r")
    tap.op("read", path="run\\.patch-owner.lock")
    tap.op("close", run="r")
    tap.op("read", path="run\\.patch-owner.lock")
    tap.op("update", run="r", changes={"lifecycle": "preparing"})
    tap.op("apply_control", run="r", stop=True, close=False)
    tap.op("claim", store="s", root="run", target=TARGET, run="r2", run_id_of="r")
    tap.op("claim", store="s", root="run", target={**TARGET, "android_user": 10}, run="r3", run_id_of="r")
    tap.op("close", run="r2")
    tap.op("claim", store="s", root="run", target=TARGET, run="r4", run_id="00000000-0000-4000-8000-0000000000ff")
    # Out-of-band edits.
    tap.op("claim", store="s", root="run", target=TARGET, run="r5", run_id_of="r")
    tap.op("write", path="run\\sessions\\run-intent.json",
           text=(tap.work / "run" / "sessions" / "run-intent.json").read_text().replace('"revision":', '"revision": '))
    tap.op("update", run="r5", changes={"lifecycle": "attention"})
    tap.op("close", run="r5")


def finished(tap: Tap) -> None:
    tap.op("reset")
    tap.op("mkdir", path="run")
    tap.op("store", name="s", state="state")
    tap.op("claim", store="s", root="run", target=TARGET, run="r")
    tap.op("authorize", run="r", action="remove", language="id")
    for step in ["normal_verified", "cancelled"]:
        tap.op("update", run="r", changes={"lifecycle": step})
    tap.op("update", run="r", changes={"lifecycle": "attention"})
    tap.op("apply_control", run="r", stop=True, close=True)
    tap.op("begin_attempt", run="r", key="file_x", safety_recovery=True)
    tap.op("close", run="r")
    tap.op("discover", store="s")
    tap.op("claim", store="s", root="run", target=TARGET, run="again")
    tap.op("authorize", run="again", action="translate", language="en")
    tap.op("discover", store="s")
    tap.op("close", run="again")


def discovery(tap: Tap) -> None:
    tap.op("reset")
    tap.op("store", name="s", state="state")
    tap.op("discover", store="s")
    tap.op("mkdir", path="one")
    tap.op("discover", store="s", selected="one")
    tap.op("discover", store="s", selected="missing")
    tap.op("claim", store="s", root="one", target=TARGET, run="a")
    tap.op("authorize", run="a", action="first_setup", language="en")
    tap.op("update", run="a", changes={"children": {"tx": "00000000-0000-4000-8000-0000000000aa"}})
    tap.op("close", run="a")
    tap.op("discover", store="s")
    tap.op("mkdir", path="one\\sessions\\00000000-0000-4000-8000-0000000000aa")
    tap.op("write", path="one\\sessions\\00000000-0000-4000-8000-0000000000aa\\delta.pending.bin", text="d")
    tap.op("mkdir", path="one\\sessions\\00000000-0000-4000-8000-0000000000bb")
    tap.op("write", path="one\\sessions\\00000000-0000-4000-8000-0000000000bb\\delta.pending.bin", text="d")
    tap.op("discover", store="s")
    tap.op("remove", path="one\\sessions\\00000000-0000-4000-8000-0000000000bb\\delta.pending.bin")
    tap.op("discover", store="s")
    tap.op("mkdir", path="legacy\\sessions\\old")
    tap.op("write", path="legacy\\sessions\\old\\delta.pending.bin", text="d")
    tap.op("discover", store="s", selected="legacy")
    tap.op("mkdir", path="two")
    tap.op("claim", store="s", root="two", target=TARGET, run="b")
    tap.op("authorize", run="b", action="translate", language="en")
    tap.op("close", run="b")
    tap.op("claim", store="s", root="two", target={**TARGET, "serial": "OTHER"}, run="c")
    tap.op("authorize", run="c", action="translate", language="en")
    tap.op("close", run="c")
    tap.op("discover", store="s")
    tap.op("load", store="s", root="two")
    tap.op("load", store="s", root="nowhere")
    tap.op("write", path="two\\sessions\\run-intent.json", text="{not json")
    tap.op("load", store="s", root="two")
    tap.op("discover", store="s")
    tap.op("write", path="two\\sessions\\run-intent.json", text=" " * (300 * 1024))
    tap.op("load", store="s", root="two")
    tap.op("write", path="two\\sessions\\run-intent.json", text="[1]")
    tap.op("load", store="s", root="two")
    good = (tap.work / "one" / "sessions" / "run-intent.json").read_text()
    tap.op("write", path="two\\sessions\\run-intent.json", text=good)
    tap.op("load", store="s", root="two")
    tap.op("remove", path="two\\sessions\\run-intent.json")
    tap.op("hardlink", source="one\\sessions\\run-intent.json", path="two\\sessions\\run-intent.json")
    tap.op("load", store="s", root="one")
    tap.op("remove", path="two\\sessions\\run-intent.json")
    # Registry shapes.
    registry = "state\\unfinished-runs.json"
    for text in ['{"schema":1,"roots":"x"}', '{"schema":2,"roots":[]}', '{"roots":[],"schema":1}',
                 '{"roots":[{"root":"%s","run_id":"x"}],"schema":1}' % tap.path("one").replace("\\", "\\\\"),
                 '{"roots":[{"root":"%s","run_id":"00000000-0000-4000-8000-000000000001"},'
                 '{"root":"%s","run_id":"00000000-0000-4000-8000-000000000002"}],"schema":1}'
                 % (tap.path("one").replace("\\", "\\\\"), tap.path("ONE").replace("\\", "\\\\")),
                 '{"roots":[{"root":"relative","run_id":"00000000-0000-4000-8000-000000000001"}],"schema":1}',
                 '{"roots":[{"root":"%s","run_id":"00000000-0000-4000-8000-000000000099"}],"schema":1}'
                 % tap.path("one").replace("\\", "\\\\"),
                 '{"roots":[],"schema":1}']:
        tap.op("write", path=registry, text=text)
        tap.op("discover", store="s")
    tap.op("store", name="bad", state="relative")


def journal(tap: Tap) -> None:
    tap.op("reset")
    tap.op("mkdir", path="run")
    tap.op("store", name="s", state="state")
    tap.op("claim", store="s", root="run", target=TARGET, run="r")
    tap.op("authorize", run="r", action="first_setup", language="en")
    tap.op("journal", run="r", name="none", create=False)
    tap.op("journal", run="r", name="j", create=True)
    child = str(Path(tap.objects["j"].directory).relative_to(tap.work))
    journal_path = child + "\\apk-journal.json"

    def journal_update(changes: dict) -> None:
        path = Path(tap.path(journal_path))
        before = path.read_text(encoding="utf-8")
        result = tap.op("journal_update", journal="j", changes=changes)
        if "error" in result and path.read_text(encoding="utf-8") != before:
            tap.op("write", path=journal_path, text=before)
            tap.op("journal_load", journal="j")
    tap.op("journal_apk", journal="j", role="source")
    tap.op("journal_apk", journal="j", role="other")
    journal_update({"apks": {"source": identity()}})
    tap.op("write", path=child + "\\source.apk", text="apk")
    journal_update({"apks": {"source": identity()}})
    journal_update({"apks": {"source": identity(version=6)}})
    journal_update({"apks": {"source": identity(size=0)}})
    tap.op("write", path=child + "\\normal.apk", text="apk")
    tap.op("write", path=child + "\\access.apk", text="apk")
    journal_update({"apks": {"source": identity(), "access": identity(debuggable=True)}})
    journal_update({"apks": {"source": identity(), "normal": identity(sha256=HEX_C)}})
    journal_update({"apks": {"source": identity(), "normal": identity(sha256=HEX_C),
                                                            "access": identity(sha256=HEX_B, debuggable=True)}})
    normal = identity(sha256=HEX_C)
    journal_update({"installs": {"apk_setup_normal": {
        "role": "normal", "expected": normal, "outcome": "intent"}}})
    journal_update({"installs": {"apk_x": {
        "role": "normal", "expected": identity(), "outcome": "intent"}}})
    journal_update({"installs": {"apk_x": {
        "role": "normal", "expected": normal, "outcome": "done"}}})
    consent = "00000000-0000-4000-8000-0000000000cc"
    plan = {"source": identity(), "normal": normal, "consequence": "delete_local_game_data_scan_login"}
    approval = {**plan, "id": consent, "approved_at": "2026-11-28T12:00:00+00:00",
                "plan_digest": ps.identity_key(plan), "consumed": "approved"}
    setup = {"consent": consent, "source": identity(), "normal": normal,
             "consequence": plan["consequence"], "phase": "prepared"}
    journal_update({"setup": setup})
    tap.op("update", run="r", changes={"consents": {consent: approval}})
    journal_update({"setup": setup})
    journal_update({"setup": {**setup, "phase": "uninstall_intent"}})
    tap.op("attempt", run="r", key="uninstall_" + consent, destructive=True, outcome="ok")
    journal_update({"setup": {**setup, "phase": "uninstall_intent"}})
    tap.op("update", run="r", changes={"consents": {consent: {**approval, "consumed": "uninstall_intent"}}})
    journal_update({"setup": {**setup, "phase": "uninstall_intent"}})
    journal_update({"setup": {**setup, "phase": "ready"}})
    journal_update({"setup": {**setup, "phase": "later"}})
    journal_update({"setup": {**setup, "consequence": "x"}})
    for change in [{"approved_at": "2026-11-28T12:00:00"}, {"approved_at": 5}, {"plan_digest": "0"},
                   {"consumed": "spent"}, {"id": "00000000-0000-4000-8000-0000000000dd"}]:
        tap.op("update", run="r", changes={"consents": {consent: {**approval, "consumed": "uninstall_intent", **change}}})
        tap.op("journal_load", journal="j")
    tap.op("update", run="r", changes={"consents": {consent: {**approval, "consumed": "uninstall_intent"}}})
    tap.op("journal_load", journal="j")
    tap.op("journal", run="r", name="j2", create=False)
    tap.op("remove", path=child + "\\access.apk")
    tap.op("hardlink", source=child + "\\normal.apk", path=child + "\\access.apk")
    tap.op("journal_apk", journal="j", role="access")
    tap.op("remove", path=child + "\\access.apk")
    tap.op("mkdir", path=child + "\\access.apk")
    tap.op("journal_apk", journal="j", role="access")
    tap.op("write", path=child + "\\apk-journal.json", text='{"schema":1}')
    tap.op("journal_load", journal="j")
    tap.op("close", run="r")


def active_delta(tap: Tap) -> None:
    tap.op("reset")
    tap.op("active_delta_identity", path="absent\\pristine")
    tap.op("mkdir", path="pristine")
    tap.op("active_delta_identity", path="pristine")
    tap.op("write", path="pristine\\staged-hashes.json", text='{"sha256":[]}')
    tap.op("write", path="pristine\\delta.pending.bin", text="pending")
    tap.op("active_delta_identity", path="pristine")
    tap.op("write", path="pristine\\delta.bin", text="truncated")
    tap.op("active_delta_identity", path="pristine")
    tap.op("write_empty_delta", path="pristine\\delta.bin")
    tap.op("active_delta_identity", path="pristine")
    tap.op("mkdir", path="pristine\\redownload.json")
    tap.op("active_delta_identity", path="pristine")


def producer() -> dict:
    binary = {"size": 1, "sha256": HEX_A}
    return {"schema": 1, "complete": True, "kind": "windows-frozen", "components": {
        "executable": binary, "bundle": {"manifest_key": HEX_B, "files": 1}, "native": {"module": binary},
    }}


def checkpoints(tap: Tap) -> None:
    tap.op("reset")
    tap.op("mkdir", path="run")
    tap.op("store", name="s", state="state")
    tap.op("claim", store="s", root="run", target=TARGET, run="r")
    tap.op("authorize", run="r", action="first_setup", language="en")
    tap.op("checkpoint_snapshot", run="r", session="wrong")
    child = "00000000-0000-4000-8000-0000000000ab"
    tap.op("update", run="r", changes={"children": {"data_session": child}})
    session = "run\\sessions\\" + child
    scope = {"run": "r", "session": session}
    tap.op("mkdir", path=session + "\\recovery")
    tap.op("checkpoint_snapshot", **scope)
    record = {"files": {}, "directories": [], "target": TARGET}
    manifest = session + "\\recovery-manifest.json"
    tap.op("write", path=manifest, text=json.dumps({**record, "target": {}}))
    tap.op("checkpoint_snapshot", **scope)
    tap.op("write", path=manifest, text=json.dumps(record))
    tap.op("checkpoint_snapshot", **scope)
    tap.op("write", path=session + "\\pull.json", text='{"data_version":"1.12"}')
    evidence = producer()
    tap.op("checkpoint_identity", **scope, apks={}, producer=evidence, snapshot_only=True)
    apks = {"normal": identity()}
    tap.op("checkpoint_identity", **scope, apks=apks, producer=evidence, snapshot_only=True)
    tap.op("mkdir", path="run\\pristine")
    tap.op("write", path="run\\pristine\\staged-hashes.json", text='{"sha256":[]}')
    build = tap.op("checkpoint_identity", **scope, apks=apks, producer=evidence, snapshot_only=False)["ok"]
    tap.op("checkpoint_verify_snapshot", **scope, apks={}, live={})
    tap.op("checkpoint_publish_snapshot", **scope, apks=apks, producer=None)
    tap.op("checkpoint_publish_snapshot", **scope, apks=apks, producer=evidence)
    live = {"files": {}, "directories": []}
    tap.op("checkpoint_verify_snapshot", **scope, apks=apks, live=live)
    tap.op("checkpoint_verify_snapshot", **scope, apks=apks, live={})
    tap.op("checkpoint_build_root", **scope)
    tap.op("checkpoint_verify_build", **scope, identity={})
    attempt = tap.op("checkpoint_owned_attempt", **scope, kind="build")["ok"]
    committed = str(Path(attempt).relative_to(tap.work) / "committed")
    tap.op("mkdir", path=committed)
    tap.op("checkpoint_build_root", **scope)
    tap.op("write", path=committed + "\\device_patch_summary.json", text="{}")
    tap.op("write", path=committed + "\\delta.pending.bin", text="staged delta")
    tap.op("write", path=committed + "\\payload.bin", text="payload")
    tap.op("checkpoint_publish_build", **scope, root=committed, identity=build, remove=False)
    tap.op("checkpoint_verify_build", **scope, identity=build)
    tap.op("write", path=committed + "\\payload.bin", text="changed")
    tap.op("checkpoint_verify_build", **scope, identity=build)
    tap.op("write", path=session + "\\cache-invalidated.json", text="{}")
    tap.op("checkpoint_verify_snapshot", **scope, apks={}, live={})
    tap.op("checkpoint_verify_build", **scope, identity={})
    tap.op("mkdir", path=session + "\\recovery\\packages")
    tap.op("write", path=session + "\\recovery\\packages\\sample.json", text="{}")
    tap.op("checkpoint_reset_pristine", **scope)
    layer = session + "\\game\\WXQ_Data\\Package\\builtin"
    tap.op("write", path=layer + "\\sample.json", text="changed")
    tap.op("write", path=layer + "\\stale.json", text="stale")
    tap.op("checkpoint_reset_pristine", **scope)


def preparations(tap: Tap, source: Path, inputs: Path) -> None:
    source_unsigned = inputs / "source-unsigned.apk"
    unsigned = inputs / "normal-unsigned.apk"
    normal = inputs / "normal.apk"
    inputs.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(source) as archive:
        debug = archive.read("AndroidManifest.xml")
    tap.op("prepared_content", source=str(source))
    manifest = patch_manifest(debug, False)
    with zipfile.ZipFile(source_unsigned, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("AndroidManifest.xml", debug)
        archive.writestr("assets/payload.bin", b"retained payload")
    source = inputs / "source.apk"
    key = ROOT / "resources" / "key"
    key_der, cert_der = (key / "key.pk8").read_bytes(), (key / "cert.der").read_bytes()
    apk_tools.sign_v2(source_unsigned, source, key_der, cert_der)
    apk_tools.rewrite_apk(source, unsigned, {"AndroidManifest.xml": manifest})
    apk_tools.sign_v2(unsigned, normal, key_der, cert_der)
    tap.op("reset")
    tap.op("mkdir", path="run")
    tap.op("store", name="s", state="state")
    tap.op("claim", store="s", root="run", target=TARGET, run="r")
    tap.op("authorize", run="r", action="first_setup", language="en")
    tap.op("journal", run="r", name="j", create=True)
    journal = tap.objects["j"]
    for role, apk in (("source", source), ("normal", normal)):
        tap.op("copy_fixture", source=str(apk), path=str(journal.apk(role).relative_to(tap.work)))
        tap.op("prepared_content", source=str(apk))
    tap.op("journal_update", journal="j", changes={
        "apks": {"source": apk_tools.apk_identity(source), "normal": apk_tools.apk_identity(normal)}
    })
    scope = {"run": "r", "journal": "j", "role": "normal", "manifest_apk": str(normal)}
    evidence = producer()
    tap.op("prepared_identity", **scope, producer=evidence)
    tap.op("prepared_publish", **scope, producer=None)
    tap.op("prepared_verify", **scope, producer=evidence)
    tap.op("prepared_publish", **{**scope, "manifest_apk": str(source)}, producer=evidence)
    tap.op("prepared_publish", **scope, producer=evidence)
    tap.op("prepared_verify", **scope, producer=evidence)
    tap.op("prepared_publish", **scope, producer=evidence)
    tap.op("prepared_verify", **{**scope, "manifest_apk": str(source)}, producer=evidence)


def transaction(tap: Tap) -> None:
    tap.op("reset")
    tap.op("mkdir", path="pristine")
    tap.op("write", path="pristine\\staged-hashes.json", text="{}")
    tap.op("write", path="pristine\\delta.bin", text="delta")
    keep = tap.work / "pristine"
    hashes = file_identity(keep / "staged-hashes.json")
    delta = file_identity(keep / "delta.bin")
    run_id = "00000000-0000-4000-8000-000000000001"
    session = "00000000-0000-4000-8000-0000000000ab"
    name = "packages/1/1.info"
    record = {"schema": 1, "run_id": run_id, "target": TARGET, "session": session,
              "phase": "prepared", "original": {name: hashes}, "expected": {name: delta},
              "directories": ["packages", "packages/1", "Watchdog"], "sources": {name: "staged/1/1.info"},
              "intents": {name: {"before": hashes, "after": delta, "direction": "apply", "ack": False}},
              "metadata": {"pending-delta.bin": delta, "new-hashes.json": hashes},
              "remove_delta": False, "cycle": 0}
    for change in ({}, {"schema": True}, {"cycle": True}, {"cycle": 33}, {"target": {}}, {"phase": "other"},
                   {"expected": {name: delta, "other/file": hashes}}, {"directories": [1]},
                   {"directories": [[]]}, {"sources": {"packages/2/2.info": "staged/file"}},
                   {"sources": {name: "../source"}}, {"metadata": {"pending-delta.bin": delta}},
                   {"intents": {"packages/2/2.info": {}}},
                   {"intents": {name: {"before": None, "after": delta, "direction": "apply", "ack": False}}},
                   {"intents": {name: {"before": hashes, "after": delta, "direction": "discard", "ack": False}}}):
        tap.op("transaction_validate", record={**record, **change}, run_id=run_id, target=TARGET, session=session)
    tap.op("transaction_verify_metadata", record=record, path="pristine")
    tap.op("transaction_verify_metadata", record={**record, "remove_delta": True}, path="pristine")
    tap.op("write", path="pristine\\delta.pending.bin", text="pending")
    tap.op("transaction_verify_metadata", record=record, path="pristine")
    tap.op("remove", path="pristine\\delta.pending.bin")
    tap.op("write", path="pristine\\delta.bin", text="changed")
    tap.op("transaction_verify_metadata", record=record, path="pristine")
    tap.op("remove", path="pristine\\delta.bin")
    tap.op("transaction_verify_metadata", record={**record, "remove_delta": True}, path="pristine")
    tap.op("write", path="pristine\\staged-hashes.json", text="changed")
    tap.op("transaction_verify_metadata", record=record, path="pristine")
    tap.op("mkdir", path="run")
    tap.op("store", name="s", state="state")
    tap.op("claim", store="s", root="run", target=TARGET, run="r")
    tap.op("authorize", run="r", action="translate", language="en")
    tap.op("transaction_material", run="r", outputs=True)
    tap.op("update", run="r", changes={"children": {"data_session": session}})
    folder = "run\\sessions\\" + session
    for path, contents in (("recovery/packages/1/1.info", "{}"), ("staged/1/1.info", "delta"),
                           ("transaction-meta/pending-delta.bin", "delta"),
                           ("transaction-meta/new-hashes.json", "{}")):
        path = folder + "\\" + path.replace("/", "\\")
        tap.op("mkdir", path=str(Path(path).parent))
        tap.op("write", path=path, text=contents)
    journal = folder + "\\file-transaction.json"
    tap.op("write", path=journal, text=json.dumps(record))
    tap.op("transaction_material", run="r", outputs=True)
    for live in ({name: hashes}, {name: delta}, {}, {name: {**delta, "size": 2}},
                 {name: hashes, "packages/1/unknown": delta}):
        tap.op("transaction_reconcile", run="r", live=live)
    tap.op("write", path=journal, text=json.dumps({**record, "intents": {}}))
    tap.op("transaction_reconcile", run="r", live={name: delta})
    tap.op("write", path=folder + "\\staged\\1\\1.info", text="changed")
    tap.op("transaction_material", run="r", outputs=True)
    tap.op("transaction_reconcile", run="r", live={name: hashes})
    tap.op("write", path=folder + "\\recovery\\packages\\1\\1.info", text="changed")
    tap.op("transaction_reconcile", run="r", live={name: hashes})
    tap.op("write", path=folder + "\\recovery\\packages\\1\\1.info", text="{}")
    tap.op("write", path=folder + "\\staged\\1\\1.info", text="delta")
    tap.op("transaction_apply", run="r", live={name: hashes}, directories=record["directories"], lose_reply=True)
    tap.op("transaction_apply", run="r", live={name: delta}, directories=record["directories"])
    tap.op("transaction_rollback", run="r", live={name: delta}, directories=record["directories"])
    tap.op("transaction_reapply", run="r", live={name: hashes}, directories=record["directories"])
    finalize = {"run": "r", "live": {name: delta}, "directories": record["directories"], "path": "run\\pristine"}
    tap.op("transaction_finalize", **finalize, fail_normal=True)
    tap.op("transaction_finalize", **finalize)
    tap.op("transaction_finalize", **finalize)
    tap.op("transaction_verify_metadata", record=record, path="run\\pristine")
    tap.op("reset")
    tap.op("mkdir", path="run")
    tap.op("store", name="s", state="state")
    tap.op("claim", store="s", root="run", target=TARGET, run="r")
    tap.op("authorize", run="r", action="remove", language="en")
    tap.op("update", run="r", changes={"children": {"data_session": session}})
    tap.op("mkdir", path=folder + "\\recovery\\packages\\1")
    tap.op("write", path=folder + "\\recovery\\packages\\1\\1.info", text="{}")
    tap.op("write", path=folder + "\\recovery-manifest.json", text=json.dumps({
        "files": {name: hashes}, "directories": record["directories"], "target": TARGET,
    }))
    tap.op("write_empty_delta", path=folder + "\\empty.bin")
    tap.op("write", path=folder + "\\hashes.json", text='{"schema":1,"sha256":[]}')
    prepare = {"run": "r", "live": {name: hashes}, "directories": record["directories"],
               "outputs": {"1/1.info": None}, "metadata": {"pending-delta.bin": folder + "\\empty.bin",
                                                         "new-hashes.json": folder + "\\hashes.json"},
               "remove_delta": True, "cycle": 0}
    for update in ({"cycle": 33}, {"metadata": {}}, {"remove_delta": False}, {"live": {}},
                   {"outputs": {"2/2.info": None}}, {}, {}):
        tap.op("transaction_prepare", **{**prepare, **update})
    tap.op("transaction_apply", run="r", live={name: hashes}, directories=record["directories"])
    tap.op("transaction_finalize", run="r", live={}, directories=record["directories"], path="run\\pristine")


def shell_transport(tap: Tap) -> None:
    tap.op("reset")
    tap.op("write", path="asset", text="payload")
    digest = file_identity(tap.work / "asset")
    session = "00000000-0000-4000-8000-0000000000ab"
    name = "packages/1/1.info"
    scope = {"session": session, "name": name, "serial": TARGET["serial"], "user": 0,
             "target": TARGET, "reserve": device_transaction.RESERVE_BYTES}
    file = f"F {digest['sha256']} {digest['size']} {name}"
    for output in ("", "junk", "D packages\nD packages", file + "\n" + file,
                   "F bad 0 " + name, "D packages\n" + file,
                   f"D packages\nF ignored 0 packages/1/.hok-{session}-1.info.tmp\n" + file,
                   "D Watchdog\nD packages/1\nD packages\n" + file):
        tap.op("shell_transport", **scope, operation="inventory", output=output)
    tap.op("shell_transport", **{**scope, "session": "../bad"}, operation="inventory", output=file)
    tap.op("shell_transport", **{**scope, "serial": "wrong"}, operation="inventory", output=file)
    tap.op("shell_transport", **{**scope, "user": 1}, operation="inventory", output=file)
    tap.op("shell_transport", **scope, operation="clear_temp")
    tap.op("shell_transport", **scope, operation="remove", before=digest)
    tap.op("shell_transport", **scope, operation="directories", names=["packages", "packages/1", "Watchdog"])
    tap.op("shell_transport", **scope, operation="write", source="asset", before=None, after=digest)
    tap.op("shell_transport", **scope, operation="write", source="asset", before=digest, after=digest)


def adb_client(tap: Tap) -> None:
    scope = {"serial": TARGET["serial"], "user": 0, "check": True}
    for case in (
        {"mode": "run", "args": ["devices"], "serial": None},
        {"mode": "run", "args": ["start-server"], "serial": None},
        {"mode": "run", "args": ["push", "asset", "/data/local/tmp/asset"]},
        {"mode": "run", "args": ["get-serialno"]},
        {"mode": "run", "args": ["-s", "foreign", "shell"]},
        {"mode": "run", "args": ["pull", "remote", "local"], "serial": None},
        {"mode": "shell", "args": ["printf x"], "user": None},
        {"mode": "exec_out", "args": ["echo x"]},
        {"mode": "shell", "args": ["am get-current-user"]},
        {"mode": "shell", "args": ["printf x"], "responses": [{"stdout": "10"}]},
        {"mode": "shell", "args": ["printf x"], "user": None, "responses": [{"stdout": "10"}]},
        {"mode": "shell", "args": ["printf x"], "responses": [{"stdout": "unknown"}]},
        {"mode": "shell", "args": ["ls"], "responses": [{"stdout": "0"}, {"stderr": "refused", "returncode": 1}]},
        {"mode": "shell", "args": ["ls"], "check": False,
         "responses": [{"stdout": "0"}, {"stderr": "refused", "returncode": 1}]},
        {"mode": "bind", "args": [TARGET["serial"], 1]},
        {"mode": "bind", "args": ["different", 0]},
        {"mode": "bind", "args": ["bad serial", 0], "serial": None},
    ):
        tap.op("adb_client", **{**scope, "responses": [{"stdout": "0"}, {"stdout": "ok"}], **case})


def adb_apk_audit(tap: Tap, source: Path) -> None:
    fixture = str(source.resolve())
    tap.op("write", path="wrong.apk", text="not an APK")
    remote = "/data/app/~~id/com.example-id/base.apk"
    user = {"stdout": "0"}
    listed = {"stdout": f"package:{PACKAGE}"}
    remote_path = {"stdout": f"package:{remote}"}
    checksum = {"stdout": f"{file_identity(source)['sha256']}  {remote}"}
    audit = [user, user, listed, user, remote_path, user, checksum, {"fixture": fixture},
             user, checksum, user, remote_path]
    scope = {"serial": TARGET["serial"], "user": 0, "check": True, "mode": "installed_identity", "args": []}
    for responses in ([user, user, {"stdout": ""}],
                      [user, user, {"stdout": "unexpected"}],
                      [user, user, listed, user, {"stdout": "package:/data/app/../base.apk"}],
                      audit,
                      [*audit[:9], {"stdout": "changed"}],
                      [*audit[:7], {"fixture": tap.path("wrong.apk")}, *audit[8:]]):
        tap.op("adb_client", **scope, responses=responses)
    scope = {**scope, "mode": "install", "args": [fixture]}
    tap.op("adb_client", **scope, responses=[user, user, {"stderr": "lost reply", "returncode": 1}, *audit])
    tap.op("adb_client", **scope, responses=[user, user, {"stderr": "INSTALL_FAILED_VERIFICATION_FAILURE",
                                                          "returncode": 1}, user, user, {"stdout": ""}])


def retention(tap: Tap) -> None:
    tap.op("reset")
    tap.op("mkdir", path="run")
    tap.op("store", name="s", state="state")
    tap.op("claim", store="s", root="run", target=TARGET, run="r")
    tap.op("authorize", run="r", action="translate", language="en")

    def session(number: int) -> str:
        return f"00000000-0000-4000-8000-{number:012d}"

    def path(number: int) -> str:
        return str(Path("run", "sessions", session(number)))

    def group(number: int, day: int, *, target: dict = TARGET, other: int | None = None) -> dict:
        members = [session(number)] if other is None else [session(number), session(other)]
        return {"schema": 1, "run_id": session(100 + number), "target": target,
                "lifecycle": "finalized", "references": members, "resolved_at": f"2026-11-{day:02d}T12:00:00+00:00"}

    def write(number: int, filename: str, record: dict) -> None:
        tap.op("mkdir", path=path(number))
        tap.op("write", path=str(Path(path(number), filename)), text=json.dumps(record))

    tap.op("update", run="r", changes={"children": {"apk_session": session(9)}})
    for number, day in ((1, 4), (2, 7), (4, 6), (8, 9), (9, 10), (10, 11)):
        other = 3 if number == 2 else None
        target = {**TARGET, "serial": "other-phone"} if number == 10 else TARGET
        write(number, "session-retention.json", group(number, day, target=target, other=other))
    write(3, "staged.json", {})
    write(5, "unknown.json", {})
    write(4, "file-transaction.json", {"run_id": session(104), "target": TARGET, "phase": "applying"})
    write(6, "session-retention.json", {**group(6, 5), "references": ["00000000-0000-4000-8000-0000000000FF"]})
    scope = {"run": "r", "keep": path(8)}
    tap.op("prune_sessions", **scope)
    write(6, "session-retention.json", group(6, 5))
    write(6, "apk-journal.json", {"run_id": session(100), "target": TARGET, "installs": {}})
    tap.op("prune_sessions", **scope)
    write(6, "apk-journal.json", {"run_id": session(106), "target": TARGET,
                                 "installs": {"access": {"outcome": "pending"}}})
    tap.op("prune_sessions", **scope)
    tap.op("prune_sessions", **scope)
    tap.op("close", run="r")
    tap.op("prune_sessions", **scope)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, default=ROOT / "build" / "hokace-session-codex")
    parser.add_argument("--apk", type=Path, help="Signed, debuggable fixture APK for preparation cases")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    tap = Tap(args.out, args.work.resolve())
    for scenario in (pure, lifecycle, finished, discovery, journal, active_delta, checkpoints, retention,
                     transaction, shell_transport, adb_client):
        scenario(tap)
    if args.apk:
        preparations(tap, args.apk.resolve(), args.out.resolve() / "inputs")
        adb_apk_audit(tap, args.apk.resolve())
    tap.op("reset")
    tap.stream.close()
    print(f"{tap.count} calls recorded in {args.out / 'calls.jsonl'} (work {tap.work})")


if __name__ == "__main__":
    main()
