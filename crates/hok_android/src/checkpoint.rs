//! Android checkpoint input measurement, storage and completed results.

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

use hokace_core::{
    facade::Refusal,
    mobile_snapshot::{build_checkpoint, mixed::cache::Cache},
    patch_summary, pyos,
    scan::{PyError, PyErrorDetail},
};
use jni::{
    JNIEnv,
    objects::{JClass, JObject, JObjectArray, JString},
    sys::{jboolean, jstring},
};
use serde_json::{Value, json};

use crate::{engine_refusal, reply, string};

pub(crate) static MIXED_CACHE: LazyLock<Cache> = LazyLock::new(Cache::default);

struct CheckpointPaths {
    engine: PathBuf,
    session: PathBuf,
    apk: PathBuf,
    keep: Option<PathBuf>,
}

impl CheckpointPaths {
    fn read(env: &mut JNIEnv<'_>, paths: &JObjectArray<'_>) -> Result<Self, Refusal> {
        let [engine, session, apk, keep] = read_strings(
            env,
            paths,
            "Expected engine, session, APK and kept-record paths",
        )?;
        Ok(Self {
            engine: engine.into(),
            session: session.into(),
            apk: apk.into(),
            keep: (!keep.is_empty()).then(|| keep.into()),
        })
    }

    fn inputs<'a>(&'a self, run_id: &'a str, identity: &'a Value) -> build_checkpoint::Inputs<'a> {
        build_checkpoint::Inputs {
            engine: &self.engine,
            session: &self.session,
            apk: &self.apk,
            keep: self.keep.as_deref(),
            run_id,
            identity,
        }
    }
}

fn read_strings<const COUNT: usize>(
    env: &mut JNIEnv<'_>,
    array: &JObjectArray<'_>,
    invalid: &str,
) -> Result<[String; COUNT], Refusal> {
    if env
        .get_array_length(array)
        .map_err(|error| engine_refusal(error.to_string()))? as usize
        != COUNT
    {
        return Err(Refusal::InvalidInput {
            message: invalid.to_owned(),
        });
    }
    let mut values: [String; COUNT] = std::array::from_fn(|_| String::new());
    for (index, value) in values.iter_mut().enumerate() {
        let entry = env
            .get_object_array_element(array, index as i32)
            .map_err(|error| engine_refusal(error.to_string()))?;
        *value = string(env, &JString::from(entry))?;
    }
    Ok(values)
}

fn parse(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Result<Value, Refusal> {
    serde_json::from_str(&string(env, value)?).map_err(|error| Refusal::InvalidInput {
        message: error.to_string(),
    })
}

pub(crate) fn damaged_delta(error: PyError, _cause: PyError) -> PyError {
    let message = error.message.clone();
    error.with_detail(PyErrorDetail::Refusal(Refusal::DamagedDelta { message }))
}

pub(crate) fn publish_mixed(
    env: &mut JNIEnv<'_>,
    metrics: &JObject<'_>,
    measured: Option<build_checkpoint::MixedMeasurement>,
) -> Result<(), Refusal> {
    if let Some((stats, restores, copied_bytes)) = measured
        && !env
            .exception_check()
            .map_err(|error| engine_refusal(error.to_string()))?
    {
        let report = env
            .new_string(
                json!({
                    "mixed": stats.json(), "restores": restores, "copied_bytes": copied_bytes,
                })
                .to_string(),
            )
            .map_err(|error| engine_refusal(error.to_string()))?;
        env.call_method(
            metrics,
            "accept",
            "(Ljava/lang/Object;)V",
            &[(&report).into()],
        )
        .map_err(|error| engine_refusal(error.to_string()))?;
    }
    Ok(())
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_buildCheckpoint(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    paths: JObjectArray<'_>,
    fields: JObjectArray<'_>,
    remove: jboolean,
    clock: JObject<'_>,
    metrics: JObject<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let paths = CheckpointPaths::read(env, &paths)?;
        let [run_id, apk_sha256, language, identity] = read_strings(
            env,
            &fields,
            "Expected run ID, APK digest, language and identity",
        )?;
        let identity = serde_json::from_str(&identity).map_err(|error| Refusal::InvalidInput {
            message: error.to_string(),
        })?;
        let request = build_checkpoint::Request {
            inputs: paths.inputs(&run_id, &identity),
            apk_sha256: &apk_sha256,
            language: &language,
            remove: remove != 0,
        };
        let mut measured = None;
        let result = build_checkpoint::build_native(
            &request,
            &MIXED_CACHE,
            || {
                let value = env
                    .call_method(&clock, "get", "()Ljava/lang/Object;", &[])
                    .and_then(|result| result.l())
                    .map_err(|error| PyError::new("RuntimeError", error.to_string()))?;
                if value.is_null()
                    || !env
                        .is_instance_of(&value, "java/lang/String")
                        .map_err(|error| PyError::new("RuntimeError", error.to_string()))?
                {
                    return Err(PyError::new(
                        "RuntimeError",
                        "The local clock must return a timestamp",
                    ));
                }
                string(env, &JString::from(value))
                    .map_err(|refusal| PyError::new("RuntimeError", refusal.message()))
            },
            damaged_delta,
            &mut measured,
        );
        publish_mixed(env, &metrics, measured)?;
        result
            .map(|checkpoint| checkpoint.to_string())
            .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_keepDelta(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    result: JString<'_>,
    keep: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let result = string(env, &result)?;
        let keep = string(env, &keep)?;
        build_checkpoint::keep_delta(Path::new(&result), Path::new(&keep))
            .map(|record| record.to_string())
            .map_err(Refusal::from)
    })
}

// SAFETY: these unique JNI symbols have the corresponding static signatures in NativeEngine.java.
#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_checkpointIdentity(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    paths: JObjectArray<'_>,
    evidence: JObjectArray<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let paths = CheckpointPaths::read(env, &paths)?;
        let [
            target,
            request,
            current_files,
            readiness,
            prepared_apks,
            producer,
        ] = read_strings(env, &evidence, "Expected six checkpoint evidence records")?;
        build_checkpoint::measure_identity(
            &paths.engine,
            &paths.session,
            &paths.apk,
            paths.keep.as_deref(),
            &build_checkpoint::IdentityEvidence {
                target: &target,
                request: &request,
                current_files: &current_files,
                readiness: &readiness,
                prepared_apks: &prepared_apks,
                producer: &producer,
            },
            damaged_delta,
        )
        .map(|result| result.to_string())
        .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_estimateSnapshotBuild(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    paths: JObjectArray<'_>,
    language: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let paths = CheckpointPaths::read(env, &paths)?;
        let language = string(env, &language)?;
        build_checkpoint::estimate_snapshot_build(
            &paths.engine,
            &paths.session,
            &paths.apk,
            &language,
            paths.keep.as_deref(),
        )
        .map(|result| result.to_string())
        .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_removalBytes(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    session: JString<'_>,
    keep: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let session = string(env, &session)?;
        let keep = string(env, &keep)?;
        build_checkpoint::removal_bytes(Path::new(&session), Some(Path::new(&keep)))
            .map(|bytes| bytes.to_string())
            .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_inspectBuildCheckpoint(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    paths: JObjectArray<'_>,
    run_id: JString<'_>,
    attempt: JString<'_>,
    identity: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let paths = CheckpointPaths::read(env, &paths)?;
        let run_id = string(env, &run_id)?;
        let identity = parse(env, &identity)?;
        let attempt = string(env, &attempt)?;
        build_checkpoint::inspect(&paths.inputs(&run_id, &identity), &attempt, damaged_delta)
            .map(|result| result.to_string())
            .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_copyCompletedCheckpoint(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    paths: JObjectArray<'_>,
    run_id: JString<'_>,
    identity: JString<'_>,
    prior: JString<'_>,
    completion_sha256: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let paths = CheckpointPaths::read(env, &paths)?;
        let run_id = string(env, &run_id)?;
        let identity = parse(env, &identity)?;
        let prior = string(env, &prior)?;
        let completion_sha256 = string(env, &completion_sha256)?;
        build_checkpoint::copy_completed(
            &paths.inputs(&run_id, &identity),
            Path::new(&prior),
            &completion_sha256,
            damaged_delta,
        )
        .map(|result| result.to_string())
        .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_finalizationPlan(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    result: JString<'_>,
    remove: jboolean,
) -> jstring {
    reply(&mut env, |env| {
        let result = string(env, &result)?;
        build_checkpoint::finalization_plan(Path::new(&result), remove != 0)
            .map(|plan| pyos::dumps(&plan, pyos::Layout::InlineSorted))
            .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_resultCounts(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    summary: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        patch_summary::result_counts(&parse(env, &summary)?)
            .map(|counts| counts.to_string())
            .map_err(Refusal::from)
    })
}
