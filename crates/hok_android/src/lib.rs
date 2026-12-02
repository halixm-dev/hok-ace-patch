//! Direct JVM entry points for the Android host.

use std::{path::Path, ptr};

use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::jstring,
};

mod apk_preparation;
mod checkpoint;
mod redownload;
mod snapshot;

// SAFETY: this unique JNI symbol has the exact static method signature in NativeEngine.java.
#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_preflight(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    root: JString<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let root = string(env, &root)?;
        hokace_core::android_engine::preflight(Path::new(&root))
            .map(|report| report.to_string())
            .map_err(|error| error.message)
    })
}

fn reply<'local>(
    env: &mut JNIEnv<'local>,
    operation: impl FnOnce(&mut JNIEnv<'local>) -> Result<String, String>,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| operation(env)))
        .map_err(|_| "The Rust engine operation stopped unexpectedly".to_owned())
        .and_then(|result| result)
        .and_then(|json| env.new_string(json).map_err(|error| error.to_string()));
    match result {
        Ok(report) => report.into_raw(),
        Err(message) => {
            if matches!(env.exception_check(), Ok(false)) {
                let _ = env.throw_new("java/lang/IllegalStateException", message);
            }
            ptr::null_mut()
        }
    }
}

fn string(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Result<String, String> {
    env.get_string(value)
        .map(Into::into)
        .map_err(|error| error.to_string())
}
