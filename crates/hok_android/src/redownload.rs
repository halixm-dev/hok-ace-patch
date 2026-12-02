//! Android Re-download planning and retained evidence.

use std::path::Path;

use hokace_core::mobile_snapshot::redownload;
use jni::{
    JNIEnv,
    objects::{JClass, JObject, JString},
    sys::jstring,
};

use crate::{
    checkpoint::{MIXED_CACHE, damaged_delta, publish_mixed},
    reply, string,
};

// SAFETY: the JNI exports have matching static signatures in NativeEngine.java.
#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_redownloadPlan(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    engine: JString<'_>,
    session: JString<'_>,
    keep: JString<'_>,
    folder: JString<'_>,
    metrics: JObject<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let engine = string(env, &engine)?;
        let session = string(env, &session)?;
        let keep = string(env, &keep)?;
        let folder = string(env, &folder)?;
        let keep = Path::new(&keep);
        let mut measured = None;
        let result = redownload::plan(
            Path::new(&engine),
            Path::new(&session),
            keep,
            Some(Path::new(&folder)),
            &MIXED_CACHE,
            &mut measured,
            damaged_delta,
        )
        .and_then(|(plan, manifest)| redownload::review(&plan, &manifest, keep, damaged_delta));
        publish_mixed(env, &metrics, measured)?;
        result
            .map(|record| record.to_string())
            .map_err(|error| error.message)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_redownloadEvidence(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    keep: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let keep = string(env, &keep)?;
        redownload::evidence(Path::new(&keep), damaged_delta)
            .map(|record| record.to_string())
            .map_err(|error| error.message)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_keepRedownload(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    session: JString<'_>,
    keep: JString<'_>,
    folder: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let session = string(env, &session)?;
        let keep = string(env, &keep)?;
        let folder = string(env, &folder)?;
        redownload::remember(
            Path::new(&session),
            Path::new(&keep),
            Some(Path::new(&folder)),
        )
        .map(|record| record.to_string())
        .map_err(|error| error.message)
    })
}
