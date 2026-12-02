"""Compare fresh Android checkpoint orchestration with the Python bridge offline."""

from __future__ import annotations

import argparse
from collections.abc import Callable
from contextlib import ExitStack, nullcontext
from importlib.machinery import ExtensionFileLoader
from importlib.util import module_from_spec, spec_from_loader
import json
import os
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch
from zipfile import ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools/research"), str(ROOT / "tools")]
sys.path.append(str(ROOT / "resources/runtime"))

import check_bridge_continuation as reference  # noqa: E402
import codec_backend  # noqa: E402

bridge = reference.bridge
artifacts = reference.artifacts


def check_identity_measurement() -> None:
    fixture = reference.BridgeContinuation()
    fixture.setUp()
    try:
        identity = fixture.identity
        default = {
            "target": identity["target"], "request": identity["request"],
            "current_files": identity["game"]["files"], "readiness": identity["game"]["readiness"],
            "prepared_apks": identity["apks"]["prepared"], "producer": identity["producer"],
        }

        def measure(backend, *, keep=fixture.keep, malformed=None, **changes):
            evidence = {key: json.dumps(value) for key, value in (default | changes).items()}
            if malformed:
                evidence[malformed] = "{"
            with ExitStack() as stack:
                stack.enter_context(patch.dict(os.environ, {"HOK_BUILD_CHECKPOINT": backend}))
                if backend == "native":
                    for module, name in (
                        (bridge, "_delta_identity"), (artifacts, "make_input_identity"),
                        (artifacts, "tree_manifest"), (sys.modules["mobile_snapshot"], "verify_snapshot"),
                    ):
                        stack.enter_context(patch.object(
                            module, name, side_effect=AssertionError(f"Rust called Python {name}"),
                        ))
                try:
                    encoded = bridge.checkpoint_identity(
                        str(fixture.engine), str(fixture.session), str(fixture.apk),
                        str(keep) if keep else None, *(evidence[key] for key in default),
                    )
                except (ValueError, OSError, KeyError, TypeError, bridge.PatchError) as error:
                    cause = error.__cause__
                    return (type(error).__name__, str(error),
                            (type(cause).__name__, str(cause)) if cause else None)
                return json.loads(encoded)

        def compare(**changes):
            before = artifacts.tree_manifest(fixture.root)
            expected = measure("python", **changes)
            assert artifacts.tree_manifest(fixture.root) == before
            actual = measure("native", **changes)
            assert artifacts.tree_manifest(fixture.root) == before
            assert expected == actual, (changes, expected, actual)
            return expected

        assert compare() == {"reusable": True, "identity": identity}
        assert compare(keep=None)["identity"]["delta"] is None
        assert compare(producer=None, malformed="request") == {"reusable": False, "identity": None}
        assert compare(producer=None, current_files={})[0] == "PatchError"
        assert compare(producer={"kind": "windows"})[0] == "ArtifactError"
        assert compare(producer={"kind": "android"})[:2] == ("KeyError", "'components'")
        assert compare(request={"action": "rebuild"})[0] == "PatchError"
        assert compare(request={"action": "translate", "options": {"cycle": True}})[0] == "PatchError"
        assert compare(request={"action": []})[:2] == ("TypeError", "unhashable type: 'list'")
        assert compare(prepared_apks={})[0] == "PatchError"
        assert compare(malformed="producer")[0] == "JSONDecodeError"
        assert compare(malformed="readiness")[0] == "JSONDecodeError"
        assert compare(request=identity["request"] | {"action": "remove"})["identity"]["request"]["action"] == "remove"

        delta_path = fixture.keep / reference.pristine_delta.DELTA_NAME
        delta_path.write_bytes(b"corrupt delta")
        error = compare()
        assert error[0] == "PatchError" and error[2][0] == "DeltaError"
        delta_path.unlink()
        (fixture.engine / "code.bin").write_bytes(b"changed engine")
        assert compare()[:2] == ("ArtifactError", "Current engine differs from producer evidence")
        (fixture.session / "snapshot/packages/1/1.db").write_bytes(b"changed snapshot")
        assert "Snapshot file changed" in compare()[1]
    finally:
        fixture.doCleanups()
    print("16/16 Android checkpoint identity measurement cases matched Python")


def check_reuse(fixture: reference.BridgeContinuation, checkpoint: dict, backend: str, remove: bool) -> tuple:
    """Exercise retained attempt inspection and a byte copy under a different session owner."""
    prior = Path(checkpoint["result_root"])
    original = artifacts.tree_manifest(prior)
    identity = fixture.identity
    current = fixture.root / "current"
    shutil.copytree(fixture.session / "snapshot", current / "snapshot")
    (current / "snapshot" / artifacts.RECEIPT_NAME).unlink()
    run_id = "760d3db7-1785-4f4a-84b0-9470462b3a8f"
    reference.checkpoint_snapshot(
        current / "snapshot", identity=identity, run_id=run_id, publish=True,
    )
    engine, apk, keep = map(str, (fixture.engine, fixture.apk, fixture.keep))
    encoded = json.dumps(identity)

    def inspect(session, owner, attempt):
        return json.loads(bridge.inspect_build_checkpoint(engine, str(session), owner, attempt, apk, keep, encoded))

    def copy(payload=encoded):
        return json.loads(bridge.copy_completed_checkpoint(
            engine, str(current), run_id, apk, keep, payload, str(prior), "b" * 64,
        ))

    def refuse(call, expected, error_type=artifacts.ArtifactError):
        try:
            call()
        except error_type as error:
            assert expected in str(error), str(error)
            return type(error).__name__, str(error)
        raise AssertionError(f"Expected refusal containing {expected!r}")

    forbidden = patch.multiple(bridge, **{
        name: Mock(side_effect=AssertionError(f"Rust checkpoint reuse called {name}"))
        for name in ("_validate_checkpoint_inputs", "_owned_attempt", "_verify_final_build")
    }) if backend == "native" else nullcontext()
    with forbidden:
        assert inspect(fixture.session, fixture.run_id, checkpoint["attempt"]) == checkpoint
        errors = [refuse(
            lambda: inspect(fixture.session, fixture.run_id, "invalid"),
            "badly formed hexadecimal UUID string", ValueError,
        )]
        errors.append(refuse(
            lambda: inspect(fixture.session, fixture.run_id, "z" * 32),
            "invalid literal for int() with base 16", ValueError,
        ))
        errors.append(refuse(
            lambda: inspect(fixture.session, fixture.run_id, fixture.run_id.upper()),
            "Invalid attempt id",
        ))
        errors.append(refuse(
            lambda: inspect(fixture.session, run_id, checkpoint["attempt"]),
            "Snapshot owner differs",
        ))
        owner_path = prior.parent / "attempt-owner.json"
        owner_bytes = owner_path.read_bytes()
        owner_path.write_text("{}", encoding="utf-8")
        errors.append(refuse(lambda: inspect(fixture.session, fixture.run_id, checkpoint["attempt"]),
                             "Attempt owner differs"))
        owner_path.write_bytes(owner_bytes)
        alternate = json.loads(encoded)
        alternate["request"]["language"] = "id"
        errors.append(refuse(lambda: copy(json.dumps(alternate)), "Completed build inputs changed: request"))
        alternate = json.loads(encoded)
        alternate["game"]["readiness"]["fixture_closed_and_downloads_finished"] = False
        errors.append(refuse(lambda: copy(json.dumps(alternate)), "Completed build readiness evidence changed"))
        retained = fixture.session / "snapshot/packages/1/1.db"
        retained_bytes = retained.read_bytes()
        retained.write_bytes(b"tampered original snapshot")
        errors.append(refuse(copy, "Snapshot file changed: packages/1/1.db", ValueError))
        retained.write_bytes(retained_bytes)
        original_output = prior / "out/1/1.db"
        payload = original_output.read_bytes()
        original_output.write_bytes(b"tampered artifact")
        errors.append(refuse(copy, "Artifact file set or bytes differ"))
        original_output.write_bytes(payload)
        assert not (current / "build-attempts").exists()
        copied = copy()
        copied_root = Path(copied["result_root"])
        assert copied["receipt"]["run_id"] == run_id
        assert copied_root.parent.parent.parent == current
        assert copied_root != prior
        assert copied["summary"] == checkpoint["summary"]
        assert inspect(current, run_id, copied["attempt"]) == copied
        provenance = artifacts.read_record(copied_root / "reuse-provenance.json")
        assert provenance["run_id"] == fixture.run_id
        assert provenance["completion_sha256"] == "b" * 64
        assert provenance["summary"] == artifacts.file_identity(prior / "bridge-summary.json")
        plan = json.loads(bridge.finalization_plan(engine, str(copied_root), remove))
        assert plan["redownload_done"] is None
        assert artifacts.tree_manifest(prior) == original
    return artifacts.file_identity(copied_root / artifacts.RECEIPT_NAME), errors


def check_keep_delta(fixture, result: Path, backend: str, remove: bool) -> None:
    keep = fixture.keep
    marker = keep / bridge.REDOWNLOAD_NAME
    refused = keep / bridge.RESTORE_REFUSED_NAME
    kept_delta = keep / reference.pristine_delta.DELTA_NAME
    forbidden = patch.multiple(bridge, **{
        name: Mock(side_effect=AssertionError(f"Rust kept-delta publication called {name}"))
        for name in ("_verify_final_build", "_redownload_done", "_drop_redownload_done")
    }) if backend == "native" else nullcontext()
    with forbidden:
        def promote(directory: Path):
            return json.loads(bridge.keep_delta(str(fixture.engine), str(directory), str(keep)))

        marker.write_bytes(b"Re-download changed after staging")
        refused.write_text("{}", encoding="utf-8")
        delta = reference.pristine_delta.read(result / bridge.SESSION_DELTA)
        expected = {"files": len(delta.files), "bytes": delta.range_bytes}
        if remove:
            kept_delta.write_bytes(b"previous delta replaced on verified removal")
            assert promote(result) == expected
            assert not kept_delta.exists() and not refused.exists()
            assert marker.is_file()
            return

        assert promote(result) == expected
        assert marker.is_file() and not refused.exists()
        refused.write_text("{}", encoding="utf-8")

        # Use receipt-free output for independent final manifest and claim checks.
        (result / artifacts.RECEIPT_NAME).unlink(missing_ok=True)
        summary_path = result / "bridge-summary.json"
        summary = json.loads(summary_path.read_text(encoding="utf-8"))
        summary["redownload_done"] = artifacts.file_identity(marker)
        summary_path.write_text(json.dumps(summary), encoding="utf-8")
        staged = result / "out/1/1.db"
        payload = staged.read_bytes()
        staged.write_bytes(b"tampered")
        before = artifacts.tree_manifest(keep)
        try:
            promote(result)
        except artifacts.ArtifactError as error:
            assert str(error) == "Final staged output changed"
        else:
            raise AssertionError("Changed payload was promoted")
        assert artifacts.tree_manifest(keep) == before
        staged.write_bytes(payload)

        provenance = result / "reuse-provenance.json"
        provenance.write_text("{}", encoding="utf-8")
        assert promote(result) == expected
        assert marker.is_file() and not refused.exists()
        provenance.unlink()
        marker.write_bytes(b"A newer record")
        assert promote(result) == expected
        assert marker.read_bytes() == b"A newer record"
        summary["redownload_done"] = artifacts.file_identity(marker)
        summary_path.write_text(json.dumps(summary), encoding="utf-8")
        assert promote(result) == expected
        assert not marker.exists()
        assert kept_delta.read_bytes() == (result / bridge.SESSION_DELTA).read_bytes()


def run_case(case: str, backend: str) -> tuple:
    fixture = reference.BridgeContinuation()
    try:
        fixture.setUp()
        pinned = artifacts.file_identity(fixture.apk)["sha256"]
        identity = fixture.identity
        remove = case in {"remove", "wrong-action"}
        if case == "remove":
            identity["request"]["action"] = "remove"
        if case == "source-drift":
            (fixture.session / "snapshot/packages/1/1.db").write_bytes(b"tampered")
        if case == "wrong-apk":
            pinned = "f" * 64
        if case == "damaged-delta":
            (fixture.keep / reference.pristine_delta.DELTA_NAME).write_bytes(b"damaged")
        if case == "changed-kept-identity":
            (fixture.keep / bridge.REDOWNLOAD_NAME).write_text("{}", encoding="utf-8")

        def stage(*args) -> str:
            if case == "stage-refusal":
                raise ValueError("fixture staging refused")
            if case == "empty":
                scratch = args[1]
                (scratch / "out").mkdir()
                (scratch / "out/device_patch_summary.json").write_text("{}", encoding="utf-8")
                (scratch / "staged-hashes.json").write_text("{}", encoding="utf-8")
                reference.pristine_delta.write(
                    reference.pristine_delta.Delta(()), scratch / bridge.SESSION_DELTA)
                return "{}"
            if case in {"runtime-report", "invalid-report", "orphan-metadata"}:
                summary = fixture.phone_output_stage(*args)
                output = args[1] / "out"
                if case == "invalid-report":
                    report = output / "package1_stage_manifest.json"
                    record = json.loads(report.read_text(encoding="utf-8"))
                    record["assets"][0]["raw_sha256"] = "bad"
                    report.write_text(json.dumps(record), encoding="utf-8")
                if case == "orphan-metadata":
                    (output / "package2_metadata_axwzfeqp").mkdir()
            else:
                summary = fixture.stage(*args)
            if case == "translate":
                record = json.loads(summary)
                record["redownload_done"] = {"size": 17, "sha256": "a" * 64}
                summary = json.dumps(record)
            if case == "payload-drift":
                (args[1] / "out/1/1.db").write_bytes(b"tampered")
            if case == "missing-restored":
                record = json.loads(summary)
                record["pristine"]["restored"].append("1/1_3.db")
                summary = json.dumps(record)
            if case == "kept-drift":
                (fixture.keep / bridge.REDOWNLOAD_NAME).write_text("{}", encoding="utf-8")
            if case == "apk-drift":
                fixture.apk.write_bytes(b"different APK")
            if case == "engine-drift":
                (fixture.engine / "code.bin").write_bytes(b"different producer")
            return summary

        forbidden_manifest = patch.object(
            bridge, "_final_build_manifest",
            side_effect=AssertionError("Rust checkpoint called the Python manifest writer"),
        ) if backend == "native" else nullcontext()
        with forbidden_manifest, patch.dict(os.environ, {"HOK_BUILD_CHECKPOINT": backend}), patch.object(
            bridge, "_stage_translation", side_effect=stage,
        ) as staged, patch.object(bridge, "_stage_removal", side_effect=fixture.remove_stage) as removed, patch.object(
            bridge.time, "monotonic", return_value=5.0,
        ):
            try:
                forbidden_audit = patch.multiple(bridge, **{
                    name: Mock(side_effect=AssertionError(f"Rust checkpoint called {name}"))
                    for name in ("_delta_identity", "_check_checkpoint_inputs")
                }) if backend == "native" else nullcontext()
                with forbidden_audit:
                    checkpoint = json.loads(bridge.build_checkpoint(
                        str(fixture.engine), str(fixture.session), fixture.run_id, str(fixture.apk),
                        pinned, "en", str(fixture.keep),
                        json.dumps(None if case == "receipt-free" else identity), remove))
            except (bridge.PatchError, artifacts.ArtifactError, ValueError) as error:
                attempts = sorted((fixture.session / "build-attempts").glob("*"))
                assert not list((fixture.session / "build-attempts").glob("*/result/build-receipt.json"))
                return (type(error).__name__, str(error), len(attempts), staged.call_count + removed.call_count)

            result = Path(checkpoint["result_root"])
            attempt = result.parent
            assert checkpoint["attempt"] == attempt.name
            assert Path(checkpoint["output_root"]) == result / "out"
            assert Path(checkpoint["hashes_path"]) == result / "staged-hashes.json"
            assert Path(checkpoint["delta_path"]) == result / bridge.SESSION_DELTA
            assert (attempt / "scratch/snapshot").resolve() == (fixture.session / "snapshot").resolve()
            assert not (attempt / "scratch/out").exists()
            calls = staged.call_count + removed.call_count
            assert calls == 1
            if checkpoint["reusable"]:
                inspected = json.loads(bridge.inspect_build_checkpoint(
                    str(fixture.engine), str(fixture.session), fixture.run_id, attempt.name,
                    str(fixture.apk), str(fixture.keep), json.dumps(identity)))
                assert inspected == checkpoint
                assert staged.call_count + removed.call_count == calls, "Reuse called the stager"
            else:
                assert not (result / artifacts.RECEIPT_NAME).exists()
            outputs = artifacts.tree_manifest(result)
            copied = check_reuse(fixture, checkpoint, backend, remove) if case in {"translate", "remove"} else None
            assert staged.call_count + removed.call_count == calls, "Checkpoint copy called the stager"
            forbidden_plan = patch.multiple(bridge, **{
                name: Mock(side_effect=AssertionError(f"Rust finalization plan called {name}"))
                for name in ("_verify_final_build", "_redownload_done")
            }) if backend == "native" else nullcontext()
            with forbidden_plan:
                def finalization():
                    return bridge.finalization_plan(str(fixture.engine), str(result), remove)

                plans = [finalization()]
                if case == "translate":
                    summary_path = result / "bridge-summary.json"
                    summary_bytes = summary_path.read_bytes()
                    summary = json.loads(summary_path.read_text(encoding="utf-8"))
                    claim = {"size": 17, "sha256": "a" * 64}
                    summary["redownload_done"] = claim
                    summary_path.write_text(json.dumps(summary), encoding="utf-8")
                    plans.append(finalization())
                    assert json.loads(plans[-1])["redownload_done"] == claim
                    summary["redownload_done"] = {**claim, "size": True}
                    summary_path.write_text(json.dumps(summary), encoding="utf-8")
                    try:
                        finalization()
                    except artifacts.ArtifactError as error:
                        assert str(error) == "Invalid Re-download record claim"
                    else:
                        raise AssertionError("A boolean claim size was accepted")
                    (result / "reuse-provenance.json").write_text("{}", encoding="utf-8")
                    plans.append(finalization())
                    assert json.loads(plans[-1])["redownload_done"] is None
                    output = result / "out/1/1.db"
                    payload = output.read_bytes()
                    output.write_bytes(b"tampered")
                    try:
                        finalization()
                    except artifacts.ArtifactError as error:
                        assert str(error) == "Final staged output changed"
                    else:
                        raise AssertionError("Changed payload was accepted in the finalization plan")
                    # Restore the previously verified output before testing publication separately.
                    output.write_bytes(payload)
                    summary_path.write_bytes(summary_bytes)
                    (result / "reuse-provenance.json").unlink()
            if case in {"translate", "remove"}:
                check_keep_delta(fixture, result, backend, remove)
            return (checkpoint["summary"], checkpoint["receipt"], checkpoint["reusable"], outputs,
                    artifacts.file_identity(attempt / "attempt-owner.json"), plans, copied)
    finally:
        fixture.doCleanups()


class CheckpointReset(reference.BridgeContinuation):
    def test_snapshot_receipt_publish_and_reopen(self) -> None:
        receipt = self.session / "snapshot" / artifacts.RECEIPT_NAME
        expected = receipt.read_bytes()
        receipt.unlink()
        arguments = str(self.engine), str(self.session), self.run_id, json.dumps(self.identity)
        published = json.loads(bridge.snapshot_checkpoint(*arguments, publish=True))
        self.assertEqual(receipt.read_bytes(), expected)
        self.assertEqual(json.loads(bridge.snapshot_checkpoint(*arguments)), published)
        with self.assertRaisesRegex(artifacts.ArtifactError, "Snapshot checkpoint is already published"):
            bridge.snapshot_checkpoint(*arguments, publish=True)
        self.assertEqual(receipt.read_bytes(), expected)

    def test_owned_products_only(self) -> None:
        attempt, scratch = self._killed_attempt()
        bridge._own_legacy_build(scratch)
        (scratch / "work").mkdir()
        (scratch / "work/partial.bin").write_bytes(b"partial staging")
        (scratch / "metrics.json").write_text("{}", encoding="utf-8")
        result = attempt / "result"
        result.mkdir()
        (result / "partial.bin").write_bytes(b"partially moved output")
        watchdog = self.session / "snapshot/Watchdog/BrokenList.db"
        watchdog_bytes = watchdog.read_bytes()
        owner = (attempt / "attempt-owner.json").read_bytes()
        self.assertEqual(self.reset(attempt), "{}")
        self.assertEqual(self.reset(attempt), "{}")
        self.assertFalse(scratch.exists())
        self.assertFalse(result.exists())
        self.assertEqual(watchdog.read_bytes(), watchdog_bytes)
        self.assertEqual((attempt / "attempt-owner.json").read_bytes(), owner)

    def test_damaged_receipt_pins_partial_products(self) -> None:
        attempt, scratch = self._killed_attempt()
        result = attempt / "result"
        result.mkdir()
        receipt = result / artifacts.RECEIPT_NAME
        receipt.write_bytes(b"{")
        with self.assertRaisesRegex(bridge.PatchError, "Published or damaged checkpoints must be retained"):
            self.reset(attempt)
        self.assertEqual(receipt.read_bytes(), b"{")
        self.assertTrue((scratch / "snapshot").is_symlink())

    def test_legacy_clear_preserves_recovery(self) -> None:
        bridge._own_legacy_build(self.session)
        saved = artifacts.tree_manifest(self.session / "snapshot")
        (self.session / "game").mkdir()
        (self.session / "normal.apk").write_bytes(b"staged APK copy")
        self.assertEqual(bridge.clear_build(str(self.session)), "{}")
        self.assertFalse((self.session / "build-owner.json").exists())
        self.assertFalse((self.session / "game").exists())
        self.assertFalse((self.session / "normal.apk").exists())
        self.assertEqual(artifacts.tree_manifest(self.session / "snapshot"), saved)


def check_resets(backend: str) -> tuple[int, int]:
    names = (
        "test_reset_preserves_published_and_prior_checkpoint",
        "test_crash_before_scratch_link_clears_empty_scratch_and_restarts_fresh",
        "test_phone_c3_killed_before_build_owner_clears_link_never_target",
        "test_scratch_without_build_owner_refuses_anything_unexpected",
        "test_scratch_without_build_owner_requires_attempt_owner",
        "test_reset_refuses_linked_products_and_preserves_watchdog",
        "test_snapshot_attempt_reset_never_adopts_fragments",
        "test_owned_products_only",
        "test_damaged_receipt_pins_partial_products",
        "test_legacy_clear_preserves_recovery",
        "test_snapshot_receipt_publish_and_reopen",
    )
    forbidden = patch.multiple(bridge, **{
        name: Mock(side_effect=AssertionError(f"Rust reset called {name}"))
        for name in ("_owned_attempt", "_clear_scratch_shell", "_remove_build_products")
    }) if backend == "native" else nullcontext()
    forbidden_snapshot = patch(
        "mobile_snapshot.checkpoint_snapshot",
        side_effect=AssertionError("Rust snapshot receipt called Python"),
    ) if backend == "native" else nullcontext()
    with forbidden, forbidden_snapshot, patch.dict(os.environ, {"HOK_BUILD_CHECKPOINT": backend}):
        suite = unittest.TestSuite(CheckpointReset(name) for name in names)
        result = unittest.TextTestRunner(stream=sys.stdout, verbosity=0).run(suite)
    assert result.wasSuccessful(), backend
    return result.testsRun, len(result.skipped)


def check_direct_staging(build_native: Callable[..., str] | None = None,
                         device_fixture: Path | None = None) -> None:
    from android_scratch_smoke import fixture as stage_fixture
    from runtime_tap import _index

    with TemporaryDirectory(prefix="hc-direct-") as temporary:
        root = Path(temporary)
        engine = root / "engine"
        source = stage_fixture(engine)
        (source / "1/1.info").write_text('{"version":"checkpoint-fixture"}', encoding="utf-8")
        (source / "2").mkdir()
        (source / "2/2.db").write_bytes(_index([]))
        pristine = root / "pristine"
        shutil.move(source, pristine)
        shutil.rmtree(engine / "game")
        shutil.copytree(ROOT / "resources/catalog_supplement", engine / "catalog_supplement")
        apk = root / "normal.apk"
        with ZipFile(apk, "w") as archive:
            archive.writestr(ZipInfo("marker"), "private checkpoint APK fixture")
        apk_identity = artifacts.file_identity(apk)
        producer = {"schema": 1, "complete": True, "kind": "android", "components": {
            "installed_apks": {"base.apk": apk_identity},
            "engine": {"manifest_sha256": "a" * 64,
                       "files_key": artifacts.identity_key(artifacts.tree_manifest(engine))},
            "native": {"packaged_in_apks": True}, "abi": ["fixture-abi"]}}
        session = root / "session"
        keep = root / "keep"
        translated = root / "translated"
        run_id = "91e93575-6767-45f6-8144-80bfa64ece0f"

        def check(build: Callable[..., str], language: str, layer: Path,
                  kept: Path | None, remove: bool) -> tuple[tuple, Path]:
            if session.exists():
                shutil.rmtree(session)
            snapshot = session / "snapshot"
            shutil.copytree(layer, snapshot / "packages")
            files = artifacts.tree_manifest(snapshot)
            manifest = {"schema": 1, "bytes": sum(item["size"] for item in files.values()), "directories": [],
                        "game_info": {"version": "checkpoint-fixture"},
                        "files": {name: {"sha256": item["sha256"], "bytes": item["size"]}
                                  for name, item in files.items()}}
            (snapshot / "manifest.json").write_text(json.dumps(manifest, sort_keys=True), encoding="utf-8")
            identity = artifacts.make_input_identity(
                target={"device": "fixture", "provider": "root", "android_user": 0,
                        "package": "com.tencent.tmgp.osgame"},
                request={"action": "remove" if remove else "translate", "language": language, "options": {}},
                game={"files": files, "readiness": {"finished": True}},
                apks={"normal": apk_identity, "prepared": {"fixture": True}}, delta=bridge._delta_identity(kept),
                translation={"engine_files_key": producer["components"]["engine"]["files_key"]}, producer=producer)
            reference.checkpoint_snapshot(snapshot, identity=identity, run_id=run_id, publish=True)
            snapshot_before = artifacts.tree_manifest(snapshot)
            kept_before = artifacts.tree_manifest(kept) if kept is not None else None
            checkpoint = json.loads(build(
                str(engine), str(session), run_id, str(apk), apk_identity["sha256"],
                language, str(kept) if kept is not None else None, json.dumps(identity), remove))
            result = Path(checkpoint["result_root"])
            assert checkpoint["reusable"]
            assert artifacts.verify_receipt(result, identity=identity, stage="staged") == checkpoint["receipt"]
            assert artifacts.tree_manifest(snapshot) == snapshot_before
            if kept is not None:
                assert artifacts.tree_manifest(kept) == kept_before
            metrics = json.loads((result / "metrics.json").read_text(encoding="utf-8"))
            assert metrics["elapsed_seconds"] >= 0
            payload = artifacts.tree_manifest(result / "out")
            del payload["device_patch_summary.json"]
            for name in ("staged-hashes.json", bridge.SESSION_DELTA):
                payload[name] = artifacts.file_identity(result / name)
            summary = json.dumps(checkpoint["summary"], sort_keys=True).replace(checkpoint["attempt"], "<attempt>")
            plan = json.loads(bridge.finalization_plan(str(engine), str(result), remove))
            if device_fixture is not None and build is bridge.build_checkpoint and os.environ["HOK_SCRATCH"] == "python":
                fixture = device_fixture / ("remove" if remove else language)
                fixture.mkdir(parents=True)
                shutil.copytree(engine, fixture / "engine")
                shutil.copytree(snapshot, fixture / "session/snapshot")
                if kept is not None:
                    shutil.copytree(kept, fixture / "keep")
                shutil.copyfile(apk, fixture / "normal.apk")
                request = {"run_id": run_id, "apk_sha256": apk_identity["sha256"], "language": language,
                           "identity": identity, "remove": remove,
                           "staged": json.loads((result / "staged-hashes.json").read_bytes())}
                (fixture / "request.json").write_text(json.dumps(request), encoding="utf-8")
            return (summary, payload, plan), result

        def run(backend: str) -> tuple:
            for directory in (keep, translated):
                if directory.exists():
                    shutil.rmtree(directory)
            keep.mkdir()
            blocked = patch.multiple(bridge, **{
                name: Mock(side_effect=AssertionError(f"Rust checkpoint staging called {name}"))
                for name in ("_stage_checkpoint", "_stage_translation", "_stage_removal", "_build_scratch",
                             "_finish_mixed_restore", "_fresh_checkpoint_delta")
            }) if backend == "native" else nullcontext()
            config = {name: backend for name in ("HOK_BUILD_CHECKPOINT", "HOK_SCRATCH", "HOK_REMOVAL", "HOK_MIXED")}
            if build_native is not None:
                # The external host supplies the build. Read its products with the Python reference.
                config["HOK_BUILD_CHECKPOINT"] = "python"
            with patch.dict(os.environ, {**config, "HOK_PIPELINE": "python"}), blocked, patch.object(
                bridge, "_prepare",
            ), patch.object(bridge, "REQUIRED_CODECS", ()), patch.object(
                bridge.time, "strftime", return_value="2026-11-30T12:00:00",
            ):
                build = (build_native if backend == "native" else None) or bridge.build_checkpoint
                english, result = check(build, "en", pristine, None, False)
                shutil.copytree(pristine, translated)
                for package in (result / "out").iterdir():
                    if package.is_dir():
                        shutil.copytree(package, translated / package.name, dirs_exist_ok=True)
                bridge.keep_delta(str(engine), str(result), str(keep))
                (keep / bridge.REDOWNLOAD_NAME).write_text('{"packages":["1"]}', encoding="utf-8")
                indonesian, _ = check(build, "id", translated, keep, False)
                removed, _ = check(build, "en", translated, keep, True)
                assert indonesian[2]["redownload_done"] == artifacts.file_identity(keep / bridge.REDOWNLOAD_NAME)
            return english, indonesian, removed

        left, right = (run(backend) for backend in ("python", "native"))
        for action, expected, actual in zip(("English", "Indonesian switch", "Remove"), left, right, strict=True):
            assert expected == actual, (action, expected, actual)
        host = "JNI" if build_native is not None else "PyO3"
        print(f"3/3 real Android {host} checkpoint staging cases matched Python")


def main(extension: Path) -> None:
    loader = ExtensionFileLoader("hok_codecs", str(extension.resolve()))
    spec = spec_from_loader(loader.name, loader)
    native = module_from_spec(spec)
    loader.exec_module(native)
    assert hasattr(native, "mobile_build_checkpoint"), "Build the debug extension with the checkpoint export"
    cases = {
        "translate": True, "remove": True, "receipt-free": False, "empty": False,
        "kept-drift": "changed during build", "source-drift": "differ",
        "apk-drift": "changed during build", "engine-drift": "Engine identity changed",
        "stage-refusal": "fixture staging refused", "wrong-action": "action/language",
        "wrong-apk": "Pinned normal APK differs",
        "runtime-report": True, "invalid-report": "Invalid runtime stage asset report",
        "orphan-metadata": "Runtime metadata directory is nonempty or orphaned",
        "payload-drift": "Final staged hashes omit or differ from output",
        "missing-restored": "Declared restored output is missing",
        "damaged-delta": "record of the untranslated game files is damaged",
        "changed-kept-identity": "Kept pristine delta identity changed",
    }
    with patch.dict(sys.modules, {"android_bridge": bridge}), patch.object(
        codec_backend, "native_module", return_value=native,
    ):
        check_identity_measurement()
        for case, expected in cases.items():
            python, rust = (run_case(case, backend) for backend in ("python", "native"))
            assert python == rust, (case, python, rust)
            if isinstance(expected, bool):
                assert python[2] is expected, (case, python)
            else:
                assert expected.lower() in python[1].lower(), (case, python)
        print(f"{len(cases)}/{len(cases)} Android build checkpoint cases matched Python")
        python, rust = (check_resets(backend) for backend in ("python", "native"))
        assert python == rust, (python, rust)
        total, skipped = rust
        print(f"{total - skipped}/{total} Android reset and attempt cases passed in both modes")
        check_direct_staging()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    main(parser.parse_args().extension)
