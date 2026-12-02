package dev.halixm.hokacepatcher;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import android.content.Context;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import com.chaquo.python.PyObject;
import com.chaquo.python.Python;
import com.chaquo.python.android.AndroidPlatform;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.Comparator;
import java.util.stream.Stream;
import org.json.JSONObject;
import org.junit.Assume;
import org.junit.Test;
import org.junit.runner.RunWith;

/** Test private snapshot parsing and refusal paths; no privileged/game operations. */
@RunWith(AndroidJUnit4.class)
public final class SnapshotProbeTest {
    @Test public void testDirectRustSnapshotStream() throws Exception {
        Assume.assumeTrue(BuildConfig.NATIVE_ENGINE_HOST);
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        if (!Python.isStarted()) Python.start(new AndroidPlatform(context));
        PyObject builtins = Python.getInstance().getModule("builtins");
        PyObject fixture = builtins.callAttr("dict");
        builtins.callAttr("exec",
            "import io, tarfile\n" +
            "fixture = io.BytesIO()\n" +
            "with tarfile.open(fileobj=fixture, mode='w') as archive:\n" +
            "    for name, value in [('packages/1/1.info', b'{\"version\":\"1.4.0.2\"}'), ('packages/1/1.db', b'index')]:\n" +
            "        member = tarfile.TarInfo(name); member.size = len(value)\n" +
            "        archive.addfile(member, io.BytesIO(value))\n" +
            "payload = fixture.getvalue()\n", fixture);
        byte[] archive = fixture.callAttr("__getitem__", "payload").toJava(byte[].class);
        File root = Files.createTempDirectory(context.getCacheDir().toPath(), "rust-snapshot-").toFile();
        try {
            File destination = new File(root, "snapshot");
            JSONObject result = new JSONObject(NativeEngine.unpackSnapshotStream(
                new ByteArrayInputStream(archive), destination.getPath(), archive.length));
            assertEquals(archive.length, result.getLong("bytes"));
            assertEquals(2, result.getInt("files"));
            StringBuilder hash = new StringBuilder();
            for (byte value : MessageDigest.getInstance("SHA-256").digest(archive)) {
                hash.append(String.format("%02x", value & 0xff));
            }
            assertEquals(hash.toString(), result.getString("sha256"));
            assertEquals("index", new String(Files.readAllBytes(
                new File(destination, "packages/1/1.db").toPath()), StandardCharsets.UTF_8));
            assertTrue(new File(destination, "manifest.json").isFile());
            File refused = new File(root, "refused");
            assertThrows(IllegalStateException.class, () -> NativeEngine.unpackSnapshotStream(
                new ByteArrayInputStream(archive), refused.getPath(), archive.length - 1));
            assertFalse(refused.exists());
        } finally {
            try (Stream<Path> paths = Files.walk(root.toPath())) {
                for (Path path : paths.sorted(Comparator.reverseOrder()).toArray(Path[]::new)) {
                    Files.delete(path);
                }
            }
        }
    }

    @Test public void testSnapshotIntegrityAndUnsafeArchives() throws Exception {
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        File root = EngineAssets.INSTANCE.prepare(context);
        if (!Python.isStarted()) Python.start(new AndroidPlatform(context));
        Python python = Python.getInstance();
        python.getModule("android_bridge").callAttr("diagnostics", root.getPath());
        python.getModule("builtins").callAttr("exec",
            "import io, tarfile, tempfile\n" +
            "from pathlib import Path\n" +
            "from mobile_snapshot import extract_snapshot, verify_snapshot\n" +
            "with tempfile.TemporaryDirectory() as temporary:\n" +
            "    base = Path(temporary); archive = base / 'source.tar'\n" +
            "    with tarfile.open(archive, 'w') as output:\n" +
            "        for name, data in [('packages/1/1.info', b'{\"version\":\"1.4.0.2\"}'), ('packages/1/1.db', b'index'), ('Watchdog/PatchList.db', b'watchdog')]:\n" +
            "            member = tarfile.TarInfo(name); member.size = len(data); output.addfile(member, io.BytesIO(data))\n" +
            "    result = extract_snapshot(archive, base / 'snapshot')\n" +
            "    assert verify_snapshot(base / 'snapshot') == result\n" +
            "    (base / 'snapshot/packages/1/1.db').write_bytes(b'changed')\n" +
            "    try: verify_snapshot(base / 'snapshot')\n" +
            "    except ValueError: pass\n" +
            "    else: raise AssertionError('changed source accepted')\n" +
            "    for index, name in enumerate(['../escape', 'packages/1/2.db', 'packages/1/1.db']):\n" +
            "        with tarfile.open(archive, 'w') as output:\n" +
            "            member = tarfile.TarInfo(name)\n" +
            "            if index == 2: member.type = tarfile.SYMTYPE; member.linkname = '/etc/passwd'\n" +
            "            output.addfile(member)\n" +
            "        try: extract_snapshot(archive, base / ('refused-' + str(index)))\n" +
            "        except ValueError: pass\n" +
            "        else: raise AssertionError('unsafe archive accepted')\n" +
            "        assert not (base / ('refused-' + str(index))).exists()\n",
            python.getModule("builtins").callAttr("dict"));
    }
}
