package dev.halixm.hokacepatcher;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import android.content.Context;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import com.chaquo.python.Python;
import java.io.File;
import java.nio.file.Files;
import java.util.Iterator;
import org.json.JSONObject;
import org.junit.Assume;
import org.junit.Test;
import org.junit.runner.RunWith;

/** Compare fresh JNI staging with desktop reference hashes using app-private synthetic inputs. */
@RunWith(AndroidJUnit4.class)
public final class NativeCheckpointProbeTest {
    private static File fixtureRoot() throws Exception {
        Assume.assumeTrue(BuildConfig.NATIVE_ENGINE_HOST);
        String name = InstrumentationRegistry.getArguments().getString("nativeCheckpointFixture", "");
        Assume.assumeTrue(name.matches("rust-checkpoint-[0-9a-f]{32}"));
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        File directory = new File(context.getCacheDir().getCanonicalFile(), name);
        assertEquals(directory.getAbsolutePath(), directory.getCanonicalPath());
        return directory;
    }

    @Test public void testDirectRustStaging() throws Exception {
        File directory = fixtureRoot();
        assertFalse("This probe must start without Python", Python.isStarted());
        for (String action : new String[]{"en", "id", "remove"}) {
            File root = new File(directory, action);
            JSONObject request = read(new File(root, "request.json"));
            File session = new File(root, "session");
            File keep = new File(root, "keep");
            String[] paths = {new File(root, "engine").getPath(), session.getPath(),
                new File(root, "normal.apk").getPath(), keep.isDirectory() ? keep.getPath() : ""};
            String[] fields = {request.getString("run_id"), request.getString("apk_sha256"),
                request.getString("language"), request.getJSONObject("identity").toString()};
            boolean remove = request.getBoolean("remove");
            String[] wrong = fields.clone();
            wrong[1] = wrong[1].substring(1);
            IllegalStateException refusal = assertThrows(IllegalStateException.class,
                () -> NativeEngine.buildCheckpoint(paths, wrong, remove, () -> "unused", metric -> {}));
            assertTrue(refusal.getMessage().contains("Pinned normal APK differs"));
            assertFalse(new File(session, "build-attempts").exists());
            JSONObject result = new JSONObject(NativeEngine.buildCheckpoint(
                paths, fields, remove, () -> "2026-11-30T12:00:00", metric -> {}));
            String attempt = result.getString("attempt");
            JSONObject reopened = new JSONObject(NativeEngine.inspectBuildCheckpoint(paths, fields[0], attempt, fields[3]));
            assertEquals(result.getString("result_root"), reopened.getString("result_root"));
            assertEquals(ArtifactReceipts.INSTANCE.canonical(result.getJSONObject("receipt")),
                ArtifactReceipts.INSTANCE.canonical(reopened.getJSONObject("receipt")));
            assertTrue(result.getBoolean("reusable"));
            JSONObject expected = request.getJSONObject("staged");
            assertTrue(expected.length() > 0);
            JSONObject staged = read(new File(result.getString("hashes_path")));
            assertEquals(ArtifactReceipts.INSTANCE.canonical(expected), ArtifactReceipts.INSTANCE.canonical(staged));
            for (Iterator<String> files = expected.keys(); files.hasNext();) {
                String file = files.next();
                assertEquals(expected.getString(file),
                    ApkIdentity.Companion.digest(new File(result.getString("output_root"), file)));
            }
            assertTrue(keep.isDirectory() || keep.mkdir());
            JSONObject promoted = new JSONObject(NativeEngine.keepDelta(result.getString("result_root"), keep.getPath()));
            File retainedDelta = new File(keep, "delta.bin");
            assertEquals(!remove, retainedDelta.isFile());
            assertEquals(!remove, promoted.getInt("files") > 0);
        }
        assertFalse("Direct JNI staging started Python", Python.isStarted());
    }

    @Test public void testDirectRustRedownload() throws Exception {
        File root = new File(fixtureRoot(), "redownload");
        File session = new File(root, "session");
        File keep = new File(root, "keep");
        File folder = new File(session, "redownload-plans/review");
        assertFalse("This probe must start without Python", Python.isStarted());
        JSONObject plan = new JSONObject(NativeEngine.redownloadPlan(
            new File(root, "engine").getPath(), session.getPath(), keep.getPath(), folder.getPath(), metric -> {}));
        assertEquals(ArtifactReceipts.INSTANCE.canonical(read(new File(root, "expected-plan.json"))),
            ArtifactReceipts.INSTANCE.canonical(plan));
        JSONObject evidence = new JSONObject(NativeEngine.redownloadEvidence(keep.getPath()));
        assertEquals(ArtifactReceipts.INSTANCE.canonical(plan.get("delta")),
            ArtifactReceipts.INSTANCE.canonical(evidence.get("delta")));
        assertEquals(ArtifactReceipts.INSTANCE.canonical(plan.get("records")),
            ArtifactReceipts.INSTANCE.canonical(evidence.get("records")));
        JSONObject kept = new JSONObject(NativeEngine.keepRedownload(session.getPath(), keep.getPath(), folder.getPath()));
        assertEquals(ArtifactReceipts.INSTANCE.canonical(read(new File(root, "expected-record.json"))),
            ArtifactReceipts.INSTANCE.canonical(kept));
        assertFalse("Direct JNI Re-download started Python", Python.isStarted());
    }

    private static JSONObject read(File file) throws Exception {
        return ArtifactReceipts.INSTANCE.parse(Files.readAllBytes(file.toPath()));
    }
}
