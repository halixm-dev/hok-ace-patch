"""Compare Android startup, snapshot and checkpoint JNI with the Python reference."""

from __future__ import annotations

import argparse
from copy import deepcopy
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
from typing import Any
from unittest.mock import patch
from zipfile import ZipFile

from android_engine_preflight_smoke import ROOT, inventory, load_extension
from android_checkpoint_smoke import check_direct_staging, reference
from android_redownload_smoke import check_replay as check_redownload
from snapshot_tap import INFO, build_tar

PROBE = """\
import dev.halixm.hokacepatcher.NativeEngine;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

public class NativeEngineSmoke {
    public static void main(String[] args) throws Exception {
        if (args[0].equals("records")) {
            try {
                var result = switch (args[1]) {
                    case "redownloadPlan" -> NativeEngine.redownloadPlan(args[2], args[3], args[4], args[5],
                        metric -> System.err.println(metric));
                    case "redownloadEvidence" -> NativeEngine.redownloadEvidence(args[2]);
                    case "keepRedownload" -> NativeEngine.keepRedownload(args[2], args[3], args[4]);
                    case "keepDelta" -> NativeEngine.keepDelta(args[2], args[3]);
                    default -> throw new AssertionError("Unknown records operation");
                };
                System.out.println(result);
            } catch (IllegalStateException error) {
                System.out.println(error.getMessage());
                System.exit(3);
            }
            return;
        }
        if (args[0].equals("stage")) {
            stage(args);
            return;
        }
        Path root = Path.of(args[0]);
        System.out.println(NativeEngine.preflight(root.resolve("engine 日本語").toString()));
        refuse(() -> NativeEngine.preflight(root.resolve("missing").toString()),
            "The Bahasa Indonesia catalog is missing from the engine");
        refuse(() -> NativeEngine.preflight(root.resolve("invalid").toString()),
            "The Bahasa Indonesia catalog could not be loaded");
        snapshot(root, args[1]);
        checkpoints(root.resolve("checkpoints"), args[1], args[2]);
        measureInputs(root.resolve("checkpoints"));
        storage(root.resolve("storage"));
    }

    private static void stage(String[] args) throws Exception {
        String[] paths = {args[1], args[2], args[4], args[7]};
        String[] fields = {args[3], args[5], args[6], args[8]};
        boolean remove = Boolean.parseBoolean(args[9]);
        String[] wrong = fields.clone();
        wrong[1] = "00".repeat(32);
        refuse(() -> NativeEngine.buildCheckpoint(paths, wrong, remove,
            () -> { throw new AssertionError("Clock read on APK refusal"); },
            metric -> { throw new AssertionError("Metrics published on APK refusal"); }),
            "Pinned normal APK differs");
        if (remove) {
            var clockFailure = new IllegalArgumentException("Clock fixture failed");
            try {
                NativeEngine.buildCheckpoint(paths, fields, true, () -> { throw clockFailure; }, metric -> {});
                throw new AssertionError("Accepted failed clock");
            } catch (IllegalArgumentException actual) {
                check(actual == clockFailure, "JNI replaced the Java clock failure");
            }
            var attempts = Path.of(paths[1], "build-attempts");
            try (var files = Files.walk(attempts)) {
                check(files.noneMatch(path -> path.getFileName().toString().equals("build-receipt.json")),
                    "Failed clock published a receipt");
            }
        }
        var metrics = new java.util.ArrayList<String>();
        var result = NativeEngine.buildCheckpoint(paths, fields, remove, () -> "2026-11-30T12:00:00",
            metrics::add);
        System.out.println(result);
        metrics.forEach(System.err::println);
    }

    private static void measureInputs(Path root) throws Exception {
        String[] paths = {root.resolve("engine").toString(), root.resolve("original").toString(),
            root.resolve("normal.apk").toString(), root.resolve("keep").toString()};
        String[] evidence = Files.readAllLines(root.resolve("evidence.jsonl")).toArray(String[]::new);
        System.out.println(NativeEngine.checkpointIdentity(paths, evidence));
        String[] remove = evidence.clone();
        remove[1] = remove[1].replace("translate", "remove");
        System.out.println(NativeEngine.checkpointIdentity(paths, remove));
        String[] noProducer = evidence.clone();
        noProducer[1] = "{";
        noProducer[5] = "null";
        System.out.println(NativeEngine.checkpointIdentity(paths, noProducer));
        String[] changed = evidence.clone();
        changed[2] = "{}";
        refuse(() -> NativeEngine.checkpointIdentity(paths, changed),
            "Snapshot differs from current measured game files");
        Path delta = root.resolve("keep/delta.bin");
        Files.writeString(delta, "damaged");
        try {
            refuse(() -> NativeEngine.checkpointIdentity(paths, evidence),
                "The patcher's record of the untranslated game files is damaged");
        } finally {
            Files.delete(delta);
        }
        Path engine = root.resolve("engine/code.bin");
        byte[] original = Files.readAllBytes(engine);
        Files.writeString(engine, "changed engine");
        try {
            refuse(() -> NativeEngine.checkpointIdentity(paths, evidence), "Current engine differs");
        } finally {
            Files.write(engine, original);
        }
    }

    private static void storage(Path root) throws Exception {
        Path session = root.resolve("session");
        Path keep = root.resolve("keep");
        String[] paths = {root.resolve("engine").toString(), session.toString(),
            root.resolve("normal.apk").toString(), keep.toString()};
        for (String language : List.of("en", "id")) {
            System.out.println(NativeEngine.estimateSnapshotBuild(paths, language));
        }
        System.out.println(NativeEngine.removalBytes(session.toString(), keep.toString()));
        refuse(() -> NativeEngine.estimateSnapshotBuild(paths, "invalid"), "unknown language");
        Path delta = keep.resolve("delta.bin");
        byte[] original = Files.readAllBytes(delta);
        Files.writeString(delta, "damaged");
        try {
            refuse(() -> NativeEngine.removalBytes(session.toString(), keep.toString()),
                "The patcher's record of the untranslated game files is damaged");
        } finally {
            Files.write(delta, original);
        }
        Path incomplete = session.resolve("snapshot/packages/2");
        Files.createDirectory(incomplete);
        try {
            refuse(() -> NativeEngine.estimateSnapshotBuild(paths, "en"),
                "The game was still downloading game files: package 2.");
        } finally {
            Files.delete(incomplete);
        }
        try (var children = Files.list(session)) {
            check(children.allMatch(path -> path.equals(session.resolve("snapshot"))),
                "Storage estimate left build work");
        }
    }

    private static void checkpoints(Path root, String originalRun, String copiedRun) throws Exception {
        String[] paths = {root.resolve("engine").toString(), root.resolve("original").toString(),
            root.resolve("normal.apk").toString(), root.resolve("keep").toString()};
        String identity = Files.readString(root.resolve("identity.json"));
        String attempt = Files.readString(root.resolve("attempt.txt"));
        Path result = root.resolve("original/build-attempts").resolve(attempt).resolve("result");
        System.out.println(NativeEngine.inspectBuildCheckpoint(paths, originalRun, attempt, identity));
        refuse(() -> NativeEngine.inspectBuildCheckpoint(paths, copiedRun, attempt, identity),
            "Snapshot owner differs");
        System.out.println(NativeEngine.finalizationPlan(result.toString(), false));
        System.out.println(NativeEngine.resultCounts(Files.readString(root.resolve("summary.json"))));
        refuse(() -> NativeEngine.resultCounts("{\\"packages\\":[{}]}"), "'stage_report'");
        String removeAttempt = Files.readString(root.resolve("remove-attempt.txt"));
        Path removeResult = root.resolve("original/build-attempts").resolve(removeAttempt).resolve("result");
        System.out.println(NativeEngine.finalizationPlan(removeResult.toString(), true));

        paths[1] = root.resolve("copied").toString();
        String completion = "ab".repeat(32);
        System.out.println(NativeEngine.copyCompletedCheckpoint(
            paths, copiedRun, identity, result.toString(), completion));
        try (var attempts = Files.list(root.resolve("copied/build-attempts"))) {
            String copy = attempts.findFirst().orElseThrow().getFileName().toString();
            System.out.println(NativeEngine.inspectBuildCheckpoint(paths, copiedRun, copy, identity));
        }
        Files.writeString(result.resolve("out/1/1.db"), "changed");
        refuse(() -> NativeEngine.finalizationPlan(result.toString(), false), "Final");
    }

    private static void snapshot(Path root, String runId) throws Exception {
        Path archive = root.resolve("input.tar");
        Path unpacked = root.resolve("unpacked");
        try (InputStream input = Files.newInputStream(archive)) {
            System.out.println(NativeEngine.unpackSnapshotStream(input, unpacked.toString(), 6_000_000));
        }
        Path shortBudget = root.resolve("short-budget");
        try (InputStream input = Files.newInputStream(archive)) {
            refuse(() -> NativeEngine.unpackSnapshotStream(input, shortBudget.toString(), 4096),
                "Snapshot stream exceeds its storage budget");
        }
        check(!Files.exists(shortBudget), "Budget failure left a snapshot");
        Path broken = root.resolve("broken");
        try (InputStream input = new InputStream() {
            @Override public int read() throws IOException { throw new IOException("provider cut the stream"); }
        }) {
            try {
                NativeEngine.unpackSnapshotStream(input, broken.toString(), 6_000_000);
                throw new AssertionError("Broken Java stream was accepted");
            } catch (IOException error) {
                check("provider cut the stream".equals(error.getMessage()), "Java exception changed");
            }
        }
        check(!Files.exists(broken), "Stream failure left a snapshot");

        Path session = root.resolve("session");
        String sessionPath = session.toString();
        String identity = Files.readString(root.resolve("identity.json"));
        String committed = NativeEngine.snapshotCheckpoint(sessionPath, runId, identity, true);
        System.out.println(committed);
        check(committed.equals(NativeEngine.snapshotCheckpoint(sessionPath, runId, identity, false)),
            "Reused receipt differs");
        refuse(() -> NativeEngine.snapshotCheckpoint(sessionPath, runId, "{}", false),
            "Snapshot differs from independently measured source set");

        System.out.println(NativeEngine.beginSnapshotAttempt(sessionPath, runId));
        Path attempt;
        try (var attempts = Files.list(session.resolve("snapshot-attempts"))) {
            attempt = attempts.findFirst().orElseThrow();
        }
        Path destination = attempt.resolve("snapshot");
        check(!Files.exists(destination), "Attempt created the extraction destination");
        String id = attempt.getFileName().toString();
        Files.createDirectory(destination);
        Files.writeString(destination.resolve("partial"), "incomplete");
        refuse(() -> NativeEngine.resetCheckpointAttempt(sessionPath,
            "760d3db7-1785-4f4a-84b0-9470462b3a8f", id, "snapshot"), "Attempt owner differs");
        Path receipt = destination.resolve("build-receipt.json");
        Files.writeString(receipt, "damaged");
        refuse(() -> NativeEngine.resetCheckpointAttempt(sessionPath, runId, id, "snapshot"),
            "Published or damaged checkpoints must be retained");
        Files.delete(receipt);
        check("{}".equals(NativeEngine.resetCheckpointAttempt(sessionPath, runId, id, "snapshot")),
            "Reset failed");
        check("{}".equals(NativeEngine.resetCheckpointAttempt(sessionPath, runId, id, "snapshot")),
            "Second reset was not a no-op");
        check(!Files.exists(destination) && Files.exists(attempt.resolve("attempt-owner.json")),
            "Reset removed the wrong files");
    }

    private interface CheckedAction { void run() throws Exception; }

    private static void check(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }

    private static void refuse(CheckedAction action, String message) throws Exception {
        try {
            action.run();
            throw new AssertionError("Expected refusal: " + message);
        } catch (IllegalStateException error) {
            if (!error.getMessage().startsWith(message)) throw error;
        }
    }
}
"""


def snapshot_fixture(root: Path) -> tuple[str, dict[str, Any], bytes, dict[str, str]]:
    from mobile_snapshot import extract_snapshot_stream

    archive = root / "input.tar"
    archive.write_bytes(build_tar([("packages/1/1.info", INFO),
                                   ("packages/1/1.db", bytes(range(256)) * 20_000)]))
    with archive.open("rb") as stream:
        expected = extract_snapshot_stream(stream, root / "reference-stream", maximum_bytes=6_000_000)
    files = inventory(root / "reference-stream")
    snapshot = reference.BridgeContinuation()
    snapshot.setUp()
    try:
        session = root / "session"
        shutil.copytree(snapshot.session, session, ignore=shutil.ignore_patterns("build-receipt.json"))
        (root / "identity.json").write_text(json.dumps(snapshot.identity), encoding="utf-8")
        receipt = (snapshot.session / "snapshot/build-receipt.json").read_bytes()
        return snapshot.run_id, expected, receipt, files
    finally:
        snapshot.doCleanups()


def checkpoint_fixture(root: Path) -> tuple[str, dict, str, str, dict, dict, dict[str, str]]:
    from mobile_snapshot import checkpoint_snapshot

    fixture = reference.BridgeContinuation()
    fixture.setUp()
    try:
        build = fixture.build()
        attempt = build["attempt"]
        remove_identity = deepcopy(fixture.identity)
        remove_identity["request"]["action"] = "remove"
        remove_attempt = fixture.build(identity=remove_identity, remove=True)["attempt"]
        root.mkdir()
        shutil.copytree(fixture.engine, root / "engine")
        shutil.copytree(fixture.keep, root / "keep")
        shutil.copyfile(fixture.apk, root / "normal.apk")
        shutil.copytree(fixture.session, root / "original")
        build["result_root"] = str(root / "original/build-attempts" / attempt / "result")
        (root / "identity.json").write_text(json.dumps(fixture.identity), encoding="utf-8")
        value = fixture.identity
        evidence = [value["target"], value["request"], value["game"]["files"],
                    value["game"]["readiness"], value["apks"]["prepared"], value["producer"]]
        (root / "evidence.jsonl").write_text("\n".join(map(json.dumps, evidence)), encoding="utf-8")
        (root / "attempt.txt").write_text(attempt, encoding="utf-8")
        (root / "remove-attempt.txt").write_text(remove_attempt, encoding="utf-8")
        bridge = reference.bridge
        plan = bridge.finalization_plan(str(root / "engine"), build["result_root"])
        inspected = json.loads(bridge.inspect_build_checkpoint(
            str(root / "engine"), str(root / "original"), fixture.run_id, attempt, str(root / "normal.apk"),
            str(root / "keep"), json.dumps(fixture.identity)))
        remove_plan = bridge.finalization_plan(
            str(root / "engine"), str(root / "original/build-attempts" / remove_attempt / "result"), True)
        summary = {"packages": [{"mode": "graphics", "stage_report": {"replacement_count": 3}},
                                {"mode": "full", "stage_report": {"replacement_count": 7}}],
                   "append_skipped": [{"assets": 4, "textures": 1}]}
        (root / "summary.json").write_text(json.dumps(summary), encoding="utf-8")
        counts = json.loads(bridge.result_counts(str(root / "engine"), json.dumps(summary)))
        run_id = "760d3db7-1785-4f4a-84b0-9470462b3a8f"
        for session in ("reference-copy", "copied"):
            snapshot = root / session / "snapshot"
            shutil.copytree(fixture.session / "snapshot", snapshot,
                            ignore=shutil.ignore_patterns("build-receipt.json"))
            checkpoint_snapshot(snapshot, identity=fixture.identity, run_id=run_id, publish=True)
        copied = json.loads(bridge.copy_completed_checkpoint(
            str(root / "engine"), str(root / "reference-copy"), run_id, str(root / "normal.apk"),
            str(root / "keep"), json.dumps(fixture.identity), build["result_root"], "ab" * 32))
        return run_id, inspected, plan, remove_plan, counts, copied, inventory(Path(copied["result_root"]))
    finally:
        fixture.doCleanups()


def storage_fixture(root: Path) -> tuple[list[dict], int, dict[str, str]]:
    from android_scratch_smoke import fixture
    from mobile_snapshot import extract_snapshot
    import pristine_delta

    engine = root / "engine"
    packages = fixture(engine)
    (packages / "1/1.info").write_bytes(INFO)
    session = root / "session"
    session.mkdir()
    members = [(f"packages/{path.relative_to(packages).as_posix()}", path.read_bytes())
               for path in sorted(packages.rglob("*")) if path.is_file()]
    extract_snapshot(io.BytesIO(build_tar(members)), session / "snapshot")
    shutil.rmtree(engine / "game")
    patched = root / "patched"
    shutil.copytree(session / "snapshot/packages", patched)
    changed = patched / "1/1_0.db"
    changed.write_bytes(changed.read_bytes() + b"staged")
    keep = root / "keep"
    keep.mkdir()
    delta = pristine_delta.make(session / "snapshot/packages", patched, fingerprint=False)
    pristine_delta.write(delta, keep / pristine_delta.DELTA_NAME)
    apk = root / "normal.apk"
    with ZipFile(apk, "w") as archive:
        archive.write(session / "snapshot/packages/1/1.db", "assets/bin/Data/Package/builtin/1/1.db")
    bridge = reference.bridge
    with patch.object(bridge, "_prepare"), patch.dict(os.environ, {"HOK_STORAGE": "python", "HOK_SNAPSHOT": "python"}):
        estimates = [json.loads(bridge.estimate_snapshot_build(str(engine), str(session), str(apk), language, str(keep)))
                     for language in ("en", "id")]
        removal = bridge.removal_bytes(str(engine), str(keep), str(session))
    assert removal > 0
    return estimates, removal, inventory(root)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    parser.add_argument("library_dir", type=Path)
    parser.add_argument("--jdk", type=Path, required=True)
    parser.add_argument("--device-fixture", type=Path, help="Export the private reference inputs to a new directory")
    args = parser.parse_args()
    if args.device_fixture is not None:
        args.device_fixture.mkdir()
    javac, java = (args.jdk / "bin" / name for name in ("javac.exe", "java.exe"))
    host = ROOT / "android/app/src/main/java/dev/halixm/hokacepatcher/NativeEngine.java"
    with TemporaryDirectory(prefix="hokace-native-host-") as temp:
        root = Path(temp)
        valid, missing, invalid = (root / name for name in ("engine 日本語", "missing", "invalid"))
        for engine in (valid, missing, invalid):
            for catalog in ("catalog", "catalog_id"):
                if engine == missing and catalog == "catalog_id":
                    continue
                target = engine / catalog / "catalog.json.gz"
                target.parent.mkdir(parents=True)
                shutil.copyfile(ROOT / "resources" / catalog / target.name, target)
        (invalid / "catalog_id/catalog.json.gz").write_bytes(b"bad gzip")
        before = {path: inventory(path) for path in (valid, missing, invalid)}
        run_id, stream_result, receipt, extracted = snapshot_fixture(root)
        copy_run, build, plan, remove_plan, counts, copied, copy_files = checkpoint_fixture(root / "checkpoints")
        estimates, removal_bytes, storage_files = storage_fixture(root / "storage")
        probe = root / "NativeEngineSmoke.java"
        probe.write_text(PROBE, encoding="utf-8")
        subprocess.run([javac, "-encoding", "UTF-8", "-d", root, host, probe], check=True)
        command = [java, "-Xcheck:jni", f"-Djava.library.path={args.library_dir.resolve()}",
                   "-cp", root, "NativeEngineSmoke"]
        output = subprocess.check_output([*command, root, run_id, copy_run], encoding="utf-8")
        (startup, stream, commit, snapshot, inspected, planned, counted, removal, reused, rechecked,
         measured, measured_remove, no_producer, estimate_en, estimate_id, remove_bytes) = output.splitlines()
        started, streamed, committed, attempt = map(json.loads, (startup, stream, commit, snapshot))
        expected = load_extension(args.extension).mobile_engine_preflight(valid)
        assert started == json.loads(expected)
        assert all(inventory(path) == files for path, files in before.items())
        assert streamed == {"bytes": stream_result["bytes"], "sha256": stream_result["sha256"],
                            "files": len(stream_result["manifest"]["files"])}
        assert inventory(root / "unpacked") == extracted
        assert committed == json.loads(receipt)
        assert (root / "session/snapshot/build-receipt.json").read_bytes() == receipt
        attempt_root = root / "session/snapshot-attempts" / attempt["attempt"]
        assert Path(attempt["destination"]) == attempt_root / "snapshot"
        assert json.loads((attempt_root / "attempt-owner.json").read_bytes()) == {
            "schema": 1, "run_id": run_id, "stage": "snapshot",
        }
        inspected_build = json.loads(inspected)
        assert inspected_build == build, {key: (build.get(key), inspected_build.get(key))
                                         for key in build.keys() | inspected_build.keys()
                                         if build.get(key) != inspected_build.get(key)}
        assert planned == plan
        assert removal == remove_plan
        assert json.loads(counted) == counts
        reused_checkpoint = json.loads(reused)
        assert reused_checkpoint == json.loads(rechecked)
        copied_root = Path(reused_checkpoint["result_root"])
        assert copied_root == root / "checkpoints/copied/build-attempts" / reused_checkpoint["attempt"] / "result"
        assert copied_root != Path(copied["result_root"])
        reference_root = Path(copied["result_root"])
        for field in ("result_root", "output_root", "hashes_path", "delta_path"):
            assert Path(reused_checkpoint[field]).relative_to(copied_root) == Path(copied[field]).relative_to(reference_root)
        location_fields = {"attempt", "result_root", "output_root", "hashes_path", "delta_path"}
        assert {key: value for key, value in reused_checkpoint.items() if key not in location_fields} == {
            key: value for key, value in copied.items() if key not in location_fields
        }
        assert inventory(copied_root) == copy_files
        expected_identity = json.loads((root / "checkpoints/identity.json").read_bytes())
        assert json.loads(measured) == {"reusable": True, "identity": expected_identity}
        expected_identity["request"]["action"] = "remove"
        assert json.loads(measured_remove) == {"reusable": True, "identity": expected_identity}
        assert json.loads(no_producer) == {"reusable": False, "identity": None}
        assert [json.loads(estimate_en), json.loads(estimate_id)] == estimates
        assert int(remove_bytes) == removal_bytes
        assert inventory(root / "storage") == storage_files

        def stage(engine: str, session: str, run: str, apk: str, digest: str,
                  language: str, keep: str | None, identity: str, remove: bool) -> str:
            result = subprocess.run(
                [*command, "stage", engine, session, run, apk, digest, language, keep or "", identity, str(remove)],
                encoding="utf-8", capture_output=True,
            )
            assert result.returncode == 0, (result.stdout, result.stderr)
            metrics = [json.loads(line) for line in result.stderr.splitlines()]
            assert len(metrics) <= 1 and (keep or not metrics), metrics
            assert all(item["mixed"]["computed"] == 1 for item in metrics), metrics
            return result.stdout

        check_direct_staging(stage, args.device_fixture)

        def records(operation: str, *paths: Path) -> str:
            result = subprocess.run([*command, "records", operation, *paths],
                                    encoding="utf-8", capture_output=True)
            if result.returncode == 3:
                raise RuntimeError(result.stdout.rstrip("\r\n"))
            assert result.returncode == 0, (result.stdout, result.stderr)
            if result.stderr:
                stats = json.loads(result.stderr)
                assert operation == "redownloadPlan" and "mixed" in stats, stats
            return result.stdout

        check_redownload(args.extension, records,
                         args.device_fixture / "redownload" if args.device_fixture else None)
        keep = root / "promoted"
        keep.mkdir()
        with patch.dict(os.environ, {"HOK_BUILD_CHECKPOINT": "python"}), patch.object(reference.bridge, "_prepare"):
            expected = root / "reference-promoted"
            expected.mkdir()
            original = Path(build["result_root"])
            removal_attempt = (root / "checkpoints/remove-attempt.txt").read_text(encoding="utf-8")
            removal_root = original.parent.parent / removal_attempt / "result"
            for result_root in (copied_root, removal_root):
                reference_value = reference.bridge.keep_delta(str(root / "checkpoints/engine"),
                                                               str(result_root), str(expected))
                assert json.loads(records("keepDelta", result_root, keep)) == json.loads(reference_value)
                assert inventory(keep) == inventory(expected)
            try:
                records("keepDelta", original, keep)
            except RuntimeError as error:
                assert "Artifact file set or bytes differ" in str(error), str(error)
            else:
                raise AssertionError("Kept delta accepted changed staged bytes")
            assert inventory(keep) == inventory(expected)
    print("Standalone JVM matches startup and snapshot transport, extracted bytes and receipt. "
          "Checkpoint identity, storage estimates, inspection, copy, finalization plan, counts and refusals match Python.")


if __name__ == "__main__":
    main()
