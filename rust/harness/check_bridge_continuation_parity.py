"""Compare the standalone Rust continuation checker with the Python reference.

Run with Python 3.12 and pass the debug or release checker executable.
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import copy
from functools import wraps
import json
from pathlib import Path
import shutil
import subprocess
import sys
import unittest
from unittest.mock import patch
from uuid import uuid4

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/research"))
import check_bridge_continuation as reference

bridge = reference.bridge
artifacts = reference.artifacts
BASE = reference.BridgeContinuation
READ_COUNTS = {
    "test_build_verifies_source_once_on_each_side_of_staging",
    "test_snapshot_checkpoint_reads_each_game_file_once_per_receipt_audit",
}


@contextmanager
def workspace(parent: Path, prefix: str):
    # Python 3.12's private Windows tempfile ACL excludes the sandbox token.
    directory = parent / (prefix + uuid4().hex[:12])
    directory.mkdir()
    try:
        yield directory
    finally:
        shutil.rmtree(directory)


@contextmanager
def fixture(method: str):
    probe = BASE(method)
    try:
        probe.setUp()
        yield probe
    finally:
        probe.doCleanups()


def record_outputs() -> dict:
    """Compare real emitted records, including hashes of receipt-bound files."""
    report = {}
    method = "test_complete_reuse_performs_zero_stage_calls"
    with fixture(method) as probe:
        built = probe.build()
        out = Path(built["result_root"])
        assert probe.inspect(built) == built
        report[method] = {
            "receipt": built["receipt"],
            "snapshot_receipt": artifacts.read_record(probe.session / "snapshot" / artifacts.RECEIPT_NAME),
            "final_manifest": artifacts.read_record(out / "final-manifest.json"),
            "finalization_plan": json.loads(bridge.finalization_plan(str(probe.engine), str(out))),
            "summary": built["summary"],
            "stage_calls": probe.stage_calls,
        }
    method = "test_remove_receipt_explicit_null_delta"
    with fixture(method) as probe:
        identity = copy.deepcopy(probe.identity)
        identity["request"]["action"] = "remove"
        report[method] = probe.build(identity=identity, remove=True)["receipt"]
    method = "test_phone_runtime_metadata_does_not_enter_staged_payload"
    with fixture(method) as probe, patch.object(bridge, "_stage_translation", probe.phone_output_stage):
        built = build(probe)
        report[method] = {
            "receipt": built["receipt"], "hashes": artifacts.read_record(Path(built["hashes_path"])),
        }
    method = "test_phone_f15a72e_build_after_redownload_keeps_record_and_publishes"
    with fixture(method) as probe:
        identity = probe._kept_after_redownload(["1"])
        built = probe._real_build(identity)
        claim = built["summary"]["redownload_done"]
        bridge._drop_redownload_done(probe.keep, claim)
        identity["delta"] = bridge._delta_identity(probe.keep)
        again = probe._real_build(identity)
        report[method] = {
            "record": claim, "retry_claim": again["summary"].get("redownload_done"),
            "stage_calls": probe.stage_calls,
        }
    return report


def build(probe: BASE) -> dict:
    return json.loads(bridge.build_checkpoint(
        str(probe.engine), str(probe.session), probe.run_id, str(probe.apk),
        artifacts.file_identity(probe.apk)["sha256"], "en", str(probe.keep), json.dumps(probe.identity),
    ))


class ObservedReference(BASE):
    """Run the original assertions and capture outcomes from their real calls."""

    def __init__(self, method: str, report: dict):
        super().__init__(method)
        self.report = report
        self.refusals = []
        self.boundaries = {}

    def setUp(self) -> None:
        super().setUp()
        method = self._testMethodName

        def observe(operation):
            @wraps(operation)
            def wrapper(*args, **kwargs):
                try:
                    return operation(*args, **kwargs)
                except (bridge.PatchError, artifacts.ArtifactError, ValueError) as error:
                    self.refusals.append(str(error))
                    raise
            return wrapper

        def publish(root, *args, **kwargs):
            try:
                return publish_receipt(root, *args, **kwargs)
            except InterruptedError as error:
                self.boundaries[str(error)] = (root / artifacts.RECEIPT_NAME).is_file()
                raise

        if method in {
            "test_build_does_not_publish_when_source_changes_during_staging",
            "test_redownload_record_still_waiting_refuses_and_is_kept",
            "test_any_kept_change_during_build_still_refuses",
        }:
            self.enterContext(patch.object(bridge, "build_checkpoint", observe(bridge.build_checkpoint)))
        elif method == "test_changed_source_producer_apk_delta_declines_reuse":
            self.enterContext(patch.object(self, "inspect", observe(self.inspect)))
        elif method in {
            "test_publication_interruption_before_after_commit",
            "test_snapshot_publication_interrupted_before_after_commit",
        }:
            publish_receipt = artifacts.publish_receipt
            self.enterContext(patch.object(artifacts, "publish_receipt", publish))

    def tearDown(self) -> None:
        method = self._testMethodName
        if self.boundaries:
            self.report[method] = self.boundaries
        elif method == "test_any_kept_change_during_build_still_refuses":
            self.report[method] = dict(zip(
                [bridge.REDOWNLOAD_NAME, "redownload rewritten", reference.pristine_delta.STAGED_HASHES_NAME,
                 bridge.RESTORE_REFUSED_NAME, reference.pristine_delta.DELTA_NAME], self.refusals, strict=True,
            ))
        elif method == "test_changed_source_producer_apk_delta_declines_reuse":
            self.report[method] = dict(zip(("game", "producer", "apks", "delta"), self.refusals, strict=True))
        elif self.refusals:
            self.report[method], = self.refusals


class Outcomes(unittest.TextTestResult):
    def __init__(self, *args):
        super().__init__(*args)
        self.passed = set()
        self.variants = {}

    def addSuccess(self, test):
        self.passed.add(test._testMethodName)
        super().addSuccess(test)

    def addSubTest(self, test, subtest, error):
        if error is None and subtest.params:
            self.variants.setdefault(test._testMethodName, []).extend(subtest.params.values())
        super().addSubTest(test, subtest, error)


def verify(binary: Path, parent: Path) -> None:
    with workspace(parent, "b-") as work:
        # Replace only the reference fixture's directory creation. All byte checks stay live.
        class FixtureDirectories:
            class TemporaryDirectory:
                def __init__(self, *, prefix):
                    self.context = workspace(work, prefix[:2])
                    self.name = self.context.__enter__()

                def cleanup(self):
                    self.context.__exit__(None, None, None)
        outputs = {}
        methods = unittest.defaultTestLoader.getTestCaseNames(BASE)
        config = {name: "python" for name in ("HOK_BUILD_CHECKPOINT", "HOK_SNAPSHOT", "HOK_SCRATCH",
                                              "HOK_MIXED", "HOK_REMOVAL", "HOK_STORAGE")}
        with patch.object(reference, "tempfile", FixtureDirectories), patch.dict(
            bridge.os.environ, config,
        ), patch.object(bridge.time, "monotonic", return_value=5.0):
            results = unittest.TextTestRunner(verbosity=2, resultclass=Outcomes).run(
                unittest.TestSuite(ObservedReference(method, outputs) for method in methods)
            )
            assert results.wasSuccessful() and not results.skipped
            outputs.update(record_outputs())

        run = subprocess.run([binary, work], check=True, stdout=subprocess.PIPE, encoding="utf-8")
        rust = json.loads(run.stdout)
        assert results.passed == rust.keys() | READ_COUNTS, (results.passed, rust.keys())
        assert not rust.keys() & READ_COUNTS
        for method, expected in results.variants.items():
            if method not in outputs:
                outputs[method] = expected
        outputs["test_declared_output_cannot_disappear_from_output_hashes_and_delta"] = [
            "identified", "unidentified",
        ]
        for method in sorted(rust):
            actual = rust[method]
            if method in outputs:
                expected = outputs[method]
                assert expected == actual, (
                    method, json.dumps(expected, sort_keys=True), json.dumps(actual, sort_keys=True),
                )
                detail = f" ({', '.join(actual)})" if isinstance(actual, list) and actual else ""
                print(f"MATCH {method}{detail}")
            else:
                assert actual == [], (method, actual)
                print(f"PASS both {method}")
        print(f"{len(rust)} Rust scenarios passed. {len(outputs)} compared outputs or variants against Python.")
        for method in sorted(READ_COUNTS):
            print(f"PYTHON ONLY {method}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--work-parent", type=Path, default=ROOT / "build")
    args = parser.parse_args()
    if sys.version_info[:2] != (3, 12):
        parser.error("Python 3.12 required")
    args.work_parent.mkdir(parents=True, exist_ok=True)
    verify(args.binary.resolve(strict=True), args.work_parent.resolve())


if __name__ == "__main__":
    main()
