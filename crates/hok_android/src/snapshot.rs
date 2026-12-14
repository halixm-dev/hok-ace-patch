//! Snapshot operations called by the coordinator while it owns the session.

use std::{
    io::{self, Read},
    path::Path,
};

use hokace_core::{
    facade::Refusal,
    mobile_snapshot::{build_checkpoint, checkpoint_snapshot, extract_snapshot_stream},
};
use jni::{
    JNIEnv,
    objects::{JByteArray, JClass, JObject, JString, JValue},
    sys::{jboolean, jlong, jstring},
};
use serde_json::{Value, json};

use crate::{engine_refusal, reply, string};

const BUFFER_SIZE: i32 = 64 * 1024;

struct Stream<'env, 'local> {
    env: &'env mut JNIEnv<'local>,
    input: JObject<'local>,
    buffer: JByteArray<'local>,
}

impl Read for Stream<'_, '_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let limit = output.len().min(BUFFER_SIZE as usize);
        if limit == 0 {
            return Ok(0);
        }
        let count = self
            .env
            .call_method(
                &self.input,
                "read",
                "([BII)I",
                &[
                    JValue::Object(self.buffer.as_ref()),
                    JValue::Int(0),
                    JValue::Int(limit as i32),
                ],
            )
            .and_then(|result| result.i())
            .map_err(io::Error::other)?;
        match count {
            -1 => Ok(0),
            count if (1..=limit as i32).contains(&count) => {
                let count = count as usize;
                self.env
                    .get_byte_array_region(
                        &self.buffer,
                        0,
                        bytemuck::cast_slice_mut(&mut output[..count]),
                    )
                    .map_err(io::Error::other)?;
                Ok(count)
            }
            _ => Err(io::Error::other("Invalid Java snapshot stream read size")),
        }
    }
}

// SAFETY: each unique JNI export uses the corresponding static JNI signature in NativeEngine.java.
#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_unpackSnapshotStream<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    input: JObject<'local>,
    destination: JString<'local>,
    budget: jlong,
) -> jstring {
    reply(&mut env, |env| {
        let destination = string(env, &destination)?;
        let budget = u64::try_from(budget).unwrap_or(0);
        let buffer = env
            .new_byte_array(BUFFER_SIZE)
            .map_err(|error| engine_refusal(error.to_string()))?;
        let stream = Stream { env, input, buffer };
        let result = extract_snapshot_stream(stream, Path::new(&destination), budget)
            .map_err(Refusal::from)?;
        Ok(json!({
            "bytes": result["bytes"],
            "sha256": result["sha256"],
            "files": result["manifest"]["files"].as_object().map_or(0, |files| files.len()),
        })
        .to_string())
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_beginSnapshotAttempt(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    session: JString<'_>,
    run_id: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let session = string(env, &session)?;
        let run_id = string(env, &run_id)?;
        build_checkpoint::begin_snapshot_attempt(Path::new(&session), &run_id)
            .map(|result| result.to_string())
            .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_snapshotCheckpoint(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    session: JString<'_>,
    run_id: JString<'_>,
    identity: JString<'_>,
    publish: jboolean,
) -> jstring {
    reply(&mut env, |env| {
        let session = string(env, &session)?;
        let run_id = string(env, &run_id)?;
        let identity: Value = serde_json::from_str(&string(env, &identity)?)
            .map_err(|error| Refusal::InvalidInput {
                message: error.to_string(),
            })?;
        checkpoint_snapshot(
            &Path::new(&session).join("snapshot"),
            &identity,
            &run_id,
            publish != 0,
        )
        .map(|(receipt, _)| receipt.to_string())
        .map_err(Refusal::from)
    })
}

#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_resetCheckpointAttempt(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    session: JString<'_>,
    run_id: JString<'_>,
    attempt: JString<'_>,
    stage: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let session = string(env, &session)?;
        let run_id = string(env, &run_id)?;
        let attempt = string(env, &attempt)?;
        let stage = string(env, &stage)?;
        build_checkpoint::reset_attempt(Path::new(&session), &run_id, &attempt, &stage)
            .map(|()| "{}".to_owned())
            .map_err(Refusal::from)
    })
}
