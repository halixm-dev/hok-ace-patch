//! Direct JVM entry points for the Android host.

use std::{path::Path, ptr};

use hokace_core::facade::Refusal;
use jni::{
    JNIEnv,
    objects::{JClass, JString, JThrowable},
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
        hokace_core::android_engine::preflight_typed(Path::new(&root))
            .map(|report| report.to_string())
    })
}

fn engine_refusal(message: impl Into<String>) -> Refusal {
    Refusal::Engine {
        message: message.into(),
    }
}

fn throw_refusal(env: &mut JNIEnv<'_>, refusal: &Refusal) {
    if !matches!(env.exception_check(), Ok(false)) {
        return;
    }
    let thrown = (|| -> jni::errors::Result<()> {
        let code = env.new_string(refusal.code())?;
        let message = env.new_string(refusal.message())?;
        let error = env.new_object(
            "dev/halixm/hokacepatcher/NativeEngine$Refusal",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[(&code).into(), (&message).into()],
        )?;
        env.throw(JThrowable::from(error))
    })();
    if thrown.is_err() && matches!(env.exception_check(), Ok(false)) {
        let _ = env.throw_new("java/lang/IllegalStateException", refusal.message());
    }
}

fn reply<'local>(
    env: &mut JNIEnv<'local>,
    operation: impl FnOnce(&mut JNIEnv<'local>) -> Result<String, Refusal>,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| operation(env)))
        .map_err(|_| engine_refusal("The Rust engine operation stopped unexpectedly"))
        .and_then(|result| result)
        .and_then(|json| {
            env.new_string(json)
                .map_err(|error| engine_refusal(error.to_string()))
        });
    match result {
        Ok(report) => report.into_raw(),
        Err(refusal) => {
            throw_refusal(env, &refusal);
            ptr::null_mut()
        }
    }
}

fn string(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Result<String, Refusal> {
    env.get_string(value)
        .map(Into::into)
        .map_err(|error| engine_refusal(error.to_string()))
}
