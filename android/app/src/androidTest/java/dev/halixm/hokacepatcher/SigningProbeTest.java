package dev.halixm.hokacepatcher;

import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import com.chaquo.python.PyObject;
import com.chaquo.python.Python;
import com.chaquo.python.android.AndroidPlatform;
import org.junit.Test;
import org.junit.Assume;
import org.junit.runner.RunWith;
import org.json.JSONObject;
import java.io.File;
import java.io.FileInputStream;
import java.security.MessageDigest;
import java.util.UUID;
import java.util.zip.ZipFile;
import static org.junit.Assert.*;

/** Compare the Java RSA adapter with desktop v2 output; never installs a game APK. */
@RunWith(AndroidJUnit4.class)
public final class SigningProbeTest {
    @Test public void testDirectRustApkPreparation() throws Exception {
        Assume.assumeTrue(BuildConfig.NATIVE_ENGINE_HOST);
        String name = InstrumentationRegistry.getArguments().getString("nativeApkFixture", "");
        Assume.assumeTrue(name.matches("rust-apk-[0-9a-f]{32}"));
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        File directory = new File(context.getCacheDir().getCanonicalFile(), name);
        assertEquals(directory.getAbsolutePath(), directory.getCanonicalPath());
        assertFalse(Python.isStarted());
        File root = EngineAssets.INSTANCE.prepare(context);
        File source = new File(directory, "source.apk");
        String original = sha256(source);
        GameSigner signer = new GameSigner(root);
        File refused = new File(directory, "refused");
        IllegalArgumentException failure = new IllegalArgumentException("Signing cancelled");
        int[] calls = {0};
        IllegalArgumentException observed = assertThrows(IllegalArgumentException.class,
            () -> NativeEngine.prepareGameApks(root.getPath(), source.getPath(), refused.getPath(),
                signer.getCertificateDer(), signer.getPublicKeyDer(), data -> {
                    if (++calls[0] == 2) throw failure;
                    return signer.sign(data);
                }));
        assertSame(failure, observed);
        assertEquals(2, calls[0]);
        assertFalse(refused.exists());

        File output = new File(directory, "output");
        JSONObject result = new JSONObject(NativeEngine.prepareGameApks(root.getPath(), source.getPath(),
            output.getPath(), signer.getCertificateDer(), signer.getPublicKeyDer(), signer::sign));
        assertEquals(original, sha256(source));
        for (String role : new String[]{"normal", "access"}) {
            File apk = new File(output, role + ".apk");
            assertEquals(result.getJSONObject(role).getString("sha256"), sha256(apk));
            try (ZipFile expected = new ZipFile(new File(directory, role + ".apk"));
                 ZipFile actual = new ZipFile(apk)) {
                assertEquals(expected.size(), actual.size());
                try (var manifest = actual.getInputStream(actual.getEntry("AndroidManifest.xml"))) {
                    assertEquals(Boolean.toString(role.equals("access")),
                        NativeEngine.manifestDebuggable(manifest.readAllBytes()));
                }
                for (var entries = expected.entries(); entries.hasMoreElements();) {
                    var entry = entries.nextElement();
                    var written = actual.getEntry(entry.getName());
                    assertNotNull(written);
                    try (var expectedBytes = expected.getInputStream(entry);
                         var actualBytes = actual.getInputStream(written)) {
                        assertArrayEquals(entry.getName(), expectedBytes.readAllBytes(), actualBytes.readAllBytes());
                    }
                }
            }
        }
        assertTrue(result.isNull("label_warning"));
        assertFalse("Direct APK preparation started Python", Python.isStarted());
    }

    private static String sha256(File file) throws Exception {
        MessageDigest hash = MessageDigest.getInstance("SHA-256");
        try (FileInputStream input = new FileInputStream(file)) {
            byte[] buffer = new byte[1024 * 1024];
            int count;
            while ((count = input.read(buffer)) >= 0) hash.update(buffer, 0, count);
        }
        StringBuilder result = new StringBuilder();
        for (byte value : hash.digest()) result.append(String.format("%02x", value & 255));
        return result.toString();
    }

    @Test public void testFixtureSigningParity() throws Exception {
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        String session = InstrumentationRegistry.getArguments().getString("session");
        assertNotNull(session);
        assertTrue(session.matches("[a-zA-Z0-9-]{1,64}"));
        File scratch = new File(context.getFilesDir(), "scratch/" + session);
        File root = EngineAssets.INSTANCE.prepare(context);
        if (!Python.isStarted()) Python.start(new AndroidPlatform(context));
        GameSigner signer = new GameSigner(root);
        String outputName = InstrumentationRegistry.getArguments().getString("signedOutput", "java-signed.apk");
        assertTrue(outputName.matches("java-signed(?:-[a-z0-9]+)?[.]apk"));
        File input = new File(scratch, "unsigned.apk"), output = new File(scratch, outputName);
        JSONObject result = new JSONObject(Python.getInstance().getModule("android_bridge").callAttr(
            "sign_with_java", root.getPath(), input.getPath(), output.getPath(), signer).toString());
        assertEquals(sha256(new File(scratch, "baseline.apk")), sha256(output));
        assertEquals(result.getString("sha256"), sha256(output));
        PackageInfo archive = context.getPackageManager().getPackageArchiveInfo(output.getPath(),
            PackageManager.GET_SIGNING_CERTIFICATES);
        assertNotNull("Android could not parse signed APK", archive);
        assertEquals("io.github.hokace.fixture", archive.packageName);
        assertEquals(1, archive.signingInfo.getApkContentsSigners().length);
        assertArrayEquals(signer.getCertificateDer(), archive.signingInfo.getApkContentsSigners()[0].toByteArray());
        android.util.Log.i("HokAceProbe", "PASS: Java RSA/desktop v2 byte parity " + result);

        Python python = Python.getInstance();
        PyObject environment = python.getModule("os").get("environ");
        String setting = "HOK_APK_PREPARATION";
        PyObject previous = environment.callAttr("get", setting);
        File nativeOutput = new File(scratch, "rust-signed-" + UUID.randomUUID() + ".apk");
        environment.callAttr("__setitem__", setting, "native");
        try {
            JSONObject nativeResult = new JSONObject(python.getModule("android_bridge").callAttr(
                "sign_with_java", root.getPath(), input.getPath(), nativeOutput.getPath(), signer).toString());
            assertEquals(output.length(), nativeResult.getLong("bytes"));
            assertEquals(result.getString("sha256"), nativeResult.getString("sha256"));
            assertEquals(sha256(output), sha256(nativeOutput));
        } finally {
            if (previous == null) environment.callAttr("pop", setting, null);
            else environment.callAttr("__setitem__", setting, previous);
            if (nativeOutput.exists()) assertTrue(nativeOutput.delete());
        }
    }

    @Test public void testGameApkSigningParity() throws Exception {
        Assume.assumeTrue("true".equals(InstrumentationRegistry.getArguments().getString("probeLargeApk")));
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        String session = InstrumentationRegistry.getArguments().getString("session");
        String expected = InstrumentationRegistry.getArguments().getString("expectedApkSha256");
        assertNotNull(session); assertNotNull(expected);
        assertTrue(session.matches("[a-zA-Z0-9-]{1,64}"));
        assertTrue(expected.matches("[0-9a-f]{64}"));
        File scratch = new File(context.getFilesDir(), "scratch/" + session);
        File input = new File(scratch, "normal.apk"), output = new File(scratch, "java-game-signed.apk");
        assertTrue(context.getFilesDir().getUsableSpace() > input.length() + 256L * 1024 * 1024);
        assertEquals(expected, sha256(input));
        File root = EngineAssets.INSTANCE.prepare(context);
        if (!Python.isStarted()) Python.start(new AndroidPlatform(context));
        GameSigner signer = new GameSigner(root);
        JSONObject result = new JSONObject(Python.getInstance().getModule("android_bridge").callAttr(
            "sign_with_java", root.getPath(), input.getPath(), output.getPath(), signer).toString());
        assertEquals(input.length(), output.length());
        assertEquals(expected, sha256(output));
        assertEquals(expected, result.getString("sha256"));
        android.util.Log.i("HokAceProbe", "PASS: full game APK Java/desktop v2 byte parity " + result);
    }
}
