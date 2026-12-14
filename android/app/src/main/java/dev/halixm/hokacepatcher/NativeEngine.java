package dev.halixm.hokacepatcher;

import java.io.IOException;
import java.io.InputStream;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Supplier;

/** Direct access to the Rust engine from the Android coordinator. */
public final class NativeEngine {
    static {
        System.loadLibrary("hok_android");
    }

    private NativeEngine() {}

    public static final String REFUSAL_NOTHING_TO_REDOWNLOAD = "nothing_to_redownload";
    public static final String REFUSAL_DAMAGED_DELTA = "damaged_delta";
    public static final String REFUSAL_MISSING_CATALOG = "missing_catalog";
    public static final String REFUSAL_CODEC_FAILURE = "codec_failure";
    public static final String REFUSAL_SESSION_STATE = "session_state";
    public static final String REFUSAL_INVALID_INPUT = "invalid_input";
    public static final String REFUSAL_ENGINE = "engine";

    /** Typed refusal thrown by the Rust engine across JNI; extends IllegalStateException for fallback compatibility. */
    public static final class Refusal extends IllegalStateException {
        public final String code;

        public Refusal(String code, String message) {
            super(message);
            this.code = code;
        }
    }

    public static native String preflight(String root);
    public static native String manifestDebuggable(byte[] manifest);
    public static native String prepareGameApks(String engine, String source, String destination,
        byte[] certificate, byte[] publicKey, Function<byte[], byte[]> signer);
    /** The caller owns the stream and closes it even if extraction refuses before EOF. */
    public static native String unpackSnapshotStream(InputStream input, String destination, long budget)
        throws IOException;
    public static native String beginSnapshotAttempt(String session, String runId);
    public static native String snapshotCheckpoint(String session, String runId, String identity, boolean publish);
    public static native String resetCheckpointAttempt(String session, String runId, String attemptId, String stage);
    /** Paths are engine, session, normal APK, and kept records in that order. */
    public static native String checkpointIdentity(String[] paths, String[] evidence);
    public static native String estimateSnapshotBuild(String[] paths, String language);
    public static native String removalBytes(String session, String keep);
    /** Fields are run ID, pinned APK digest, language and checkpoint identity in that order. */
    public static native String buildCheckpoint(String[] paths, String[] fields, boolean remove,
        Supplier<String> clock, Consumer<String> metrics);
    public static native String redownloadPlan(String engine, String session, String keep, String folder,
        Consumer<String> metrics);
    public static native String redownloadEvidence(String keep);
    public static native String keepRedownload(String session, String keep, String folder);
    public static native String keepDelta(String result, String keep);
    public static native String inspectBuildCheckpoint(String[] paths, String runId, String attemptId, String identity);
    public static native String copyCompletedCheckpoint(
        String[] paths, String runId, String identity, String prior, String completionSha256);
    public static native String finalizationPlan(String result, boolean remove);
    public static native String resultCounts(String summary);
}
