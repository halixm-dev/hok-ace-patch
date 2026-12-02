package dev.halixm.hokacepatcher;

import android.content.Context;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import com.chaquo.python.PyObject;
import com.chaquo.python.Python;
import com.chaquo.python.android.AndroidPlatform;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

/** Exercise libraries not necessarily reached by a successful package-build result. */
@RunWith(AndroidJUnit4.class)
public final class NativeDependencyProbeTest {
    @Test public void testRustStorageAndSummaryBindings() throws Exception {
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        String engine = EngineAssets.INSTANCE.prepare(context).getPath();
        if (!Python.isStarted()) Python.start(new AndroidPlatform(context));
        Python python = Python.getInstance();
        python.getModule("android_bridge").callAttr("engine_preflight", engine);
        PyObject builtins = python.getModule("builtins");
        PyObject scope = builtins.callAttr("dict");
        scope.callAttr("__setitem__", "engine", engine);
        builtins.callAttr("exec", """
            import json
            import os
            import tempfile
            from pathlib import Path
            from unittest.mock import patch
            import android_bridge
            import pristine_delta

            with tempfile.TemporaryDirectory() as work:
                root = Path(work)
                for layer, contents in (("clean", b"original"), ("staged", b"translated")):
                    package = root / layer / "1"
                    package.mkdir(parents=True)
                    (package / "1.db").write_bytes(contents)
                delta = root / pristine_delta.DELTA_NAME
                for backend in ("python", "native"):
                    with patch.dict(os.environ, {"HOK_STORAGE": backend}):
                        assert android_bridge.removal_bytes(engine, work) == 0
                        pristine_delta.write(
                            pristine_delta.make(root / "clean", root / "staged"), delta)
                        assert android_bridge.removal_bytes(engine, work) == len(b"original")
                        delta.unlink()

                packages = root / "packages"
                for name in ("10", "2"):
                    (packages / name).mkdir(parents=True)
                errors = []
                for backend in ("python", "native"):
                    with patch.dict(os.environ, {"HOK_SNAPSHOT": backend}):
                        try:
                            android_bridge._refuse_unfinished_download(packages)
                        except android_bridge.PatchError as error:
                            errors.append(str(error))
                        else:
                            raise AssertionError(f"{backend} accepted unfinished packages")
                assert errors[0] == errors[1] and "package 2, 10." in errors[0]
                for name in ("10", "2"):
                    (packages / name / f"{name}.db").touch()
                with patch.dict(os.environ, {"HOK_SNAPSHOT": "native"}):
                    android_bridge._refuse_unfinished_download(packages)

            summary = {"packages": [
                {"mode": "full", "stage_report": {"replacement_count": 4}}
            ]}
            for backend in ("python", "native"):
                with patch.dict(os.environ, {"HOK_SUMMARY": backend}):
                    assert json.loads(android_bridge.result_counts(engine, json.dumps(summary))) == {
                        "text_tables": 4, "applied_textures": 0,
                        "skipped_tables": 0, "skipped_textures": 0
                    }
            """, scope);
        if (BuildConfig.NATIVE_ENGINE_HOST) {
            PyObject json = python.getModule("json");
            String summary = json.callAttr("dumps", scope.callAttr("__getitem__", "summary")).toString();
            JSONObject counts = new JSONObject(NativeEngine.resultCounts(summary));
            assertEquals(4, counts.getInt("text_tables"));
            assertEquals(0, counts.getInt("applied_textures"));
            assertEquals(0, counts.getInt("skipped_tables"));
            assertEquals(0, counts.getInt("skipped_textures"));
        }
    }

    @Test public void testRustRemovalCheckpoint() throws Exception {
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        String engine = EngineAssets.INSTANCE.prepare(context).getCanonicalPath();
        if (!Python.isStarted()) Python.start(new AndroidPlatform(context));
        Python python = Python.getInstance();
        python.getModule("android_bridge").callAttr("engine_preflight", engine);
        PyObject builtins = python.getModule("builtins");
        PyObject scope = builtins.callAttr("dict");
        scope.callAttr("__setitem__", "engine", engine);
        scope.callAttr("__setitem__", "cache", context.getCacheDir().getCanonicalPath());
        builtins.callAttr("exec", """
            import json
            import os
            import tarfile
            import tempfile
            from contextlib import nullcontext
            from pathlib import Path
            from unittest.mock import patch
            import android_bridge
            import pristine_delta
            import run_artifacts

            with tempfile.TemporaryDirectory(dir=cache) as work:
                root = Path(work)
                clean, patched = root / "clean", root / "patched"
                for layer, contents in ((clean, b"original"), (patched, b"translated")):
                    package = layer / "1"
                    package.mkdir(parents=True)
                    (package / "1.db").write_bytes(contents)
                (patched / "1" / "1.info").write_text('{"version":"fixture"}', encoding="utf-8")
                keep = root / "keep"
                keep.mkdir()
                delta = pristine_delta.make(clean, patched)
                pristine_delta.write(delta, keep / pristine_delta.DELTA_NAME)
                pristine_delta.record_staged_hashes(keep / pristine_delta.STAGED_HASHES_NAME,
                                                    delta.staged_hashes)
                archive = root / "snapshot.tar"
                with tarfile.open(archive, "w") as stream:
                    stream.add(patched, arcname="packages")
                apk = root / "pinned.apk"
                apk.write_bytes(b"fixture for APK identity")
                producer = {"schema": 1, "complete": True, "kind": "android", "components": {
                    "installed_apks": {"base.apk": run_artifacts.file_identity(apk)},
                    "engine": {"files_key": run_artifacts.identity_key(run_artifacts.tree_manifest(Path(engine))),
                               "manifest_sha256": "1" * 64},
                    "native": {"packaged_in_apks": True}, "abi": ["arm64-v8a"],
                }}
                identities = []
                summaries = []
                for backend in ("python", "native"):
                    session = root / backend
                    session.mkdir()
                    no_python_staging = patch.object(
                        android_bridge, "_stage_checkpoint",
                        side_effect=AssertionError("Rust checkpoint called Python staging"),
                    ) if backend == "native" else nullcontext()
                    with patch.dict(os.environ, {"HOK_SNAPSHOT": backend, "HOK_REMOVAL": backend,
                                                 "HOK_BUILD_CHECKPOINT": backend, "HOK_MIXED": backend}), no_python_staging:
                        snapshot = json.loads(android_bridge.unpack_snapshot(
                            str(engine), str(archive), str(session / "snapshot"), 65536))
                        evidence = (
                            {"device": "fixture", "provider": "root", "android_user": 0,
                             "package": "com.tencent.tmgp.osgame"},
                            {"action": "remove", "language": "en", "options": {}},
                            {name: {"size": item["bytes"], "sha256": item["sha256"]}
                             for name, item in snapshot["files"].items()},
                            {"fixture_closed_and_downloads_finished": True}, {"fixture": True}, producer,
                        )
                        measured = json.loads(android_bridge.checkpoint_identity(
                            str(engine), str(session), str(apk), str(keep),
                            *(json.dumps(item) for item in evidence)))
                        assert measured["reusable"] and measured["identity"]["delta"]["present"]
                        identities.append(measured["identity"])
                        checkpoint = json.loads(android_bridge.build_checkpoint(
                            str(engine), str(session), "91e93575-6767-45f6-8144-80bfa64ece0f",
                            str(apk), pristine_delta.sha256_file(apk), "en", str(keep), remove=True))
                    summaries.append(checkpoint["summary"])
                    assert (Path(checkpoint["output_root"]) / "1" / "1.db").read_bytes() == b"original"
                    assert checkpoint["receipt"] is None and not checkpoint["reusable"]
                assert identities[0] == identities[1]
                assert summaries[0] == summaries[1]
                assert summaries[0]["removed"] == ["1/1.db"]
                assert (patched / "1" / "1.db").read_bytes() == b"translated"
            """, scope);
    }

    @Test public void testFrameCodecAndFreeTypeRender() {
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        if (!Python.isStarted()) Python.start(new AndroidPlatform(context));
        Python python = Python.getInstance();
        byte[] raw = new byte[]{0, 1, 2, 3, 4, 5, (byte)255};
        PyObject frame = python.getModule("lz4.frame");
        PyObject encoded = frame.callAttr("compress", raw);
        assertArrayEquals(raw, frame.callAttr("decompress", encoded).toJava(byte[].class));
        assertTrue(python.getModule("lz4").callAttr("library_version_number").toInt() >= 10900);
        assertEquals("cext", python.getModule("zstandard").get("backend").toString());
        PyObject font = python.getModule("PIL.ImageFont").callAttr("load_default", 12);
        assertNotEquals("None", font.callAttr("getmask", "HOK ACE").callAttr("getbbox").toString());
        assertEquals("2.9.1", python.getModule("PIL._imagingft").get("freetype2_version").toString());
    }
}
