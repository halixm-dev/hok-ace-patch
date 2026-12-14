//! JNI adapter for APK preparation with the Android host's stable signer.

use std::path::Path;

use hokace_core::{apk_preparation::android, facade::Refusal, scan::PyError};
use jni::{
    JNIEnv,
    objects::{JByteArray, JClass, JObject, JString, JValue},
    sys::jstring,
};

use crate::{engine_refusal, reply, string};

// SAFETY: this unique JNI symbol matches the static method in NativeEngine.java.
#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_manifestDebuggable(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    manifest: JByteArray<'_>,
) -> jstring {
    reply(&mut env, |env| {
        let manifest = env
            .convert_byte_array(&manifest)
            .map_err(|error| engine_refusal(error.to_string()))?;
        hokace_core::axml::is_debuggable(&manifest)
            .map(|value| value.to_string())
            .map_err(|error| engine_refusal(error.to_string()))
    })
}

struct PlatformSigner<'env, 'local> {
    env: &'env mut JNIEnv<'local>,
    certificate: JByteArray<'local>,
    public_key: JByteArray<'local>,
    callback: JObject<'local>,
}

fn callback_error(error: jni::errors::Error) -> PyError {
    PyError::new("RuntimeError", error.to_string())
}

impl android::Signer for PlatformSigner<'_, '_> {
    fn certificate_der(&mut self) -> Result<Vec<u8>, PyError> {
        self.env
            .convert_byte_array(&self.certificate)
            .map_err(callback_error)
    }

    fn public_key_der(&mut self) -> Result<Vec<u8>, PyError> {
        self.env
            .convert_byte_array(&self.public_key)
            .map_err(callback_error)
    }

    fn sign(&mut self, data: &[u8]) -> Result<Vec<u8>, PyError> {
        let data = self
            .env
            .byte_array_from_slice(data)
            .map_err(callback_error)?;
        // A thrown callback exception stays pending while Rust cleans up the private APKs.
        let result = self
            .env
            .call_method(
                &self.callback,
                "apply",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
                &[JValue::Object(data.as_ref())],
            )
            .and_then(|value| value.l())
            .map_err(callback_error)?;
        if result.is_null()
            || !self
                .env
                .is_instance_of(&result, "[B")
                .map_err(callback_error)?
        {
            return Err(PyError::new(
                "RuntimeError",
                "The APK signer must return bytes",
            ));
        }
        self.env
            .convert_byte_array(JByteArray::from(result))
            .map_err(callback_error)
    }
}

// SAFETY: the exported symbol matches the static method in NativeEngine.java.
#[expect(unsafe_code, reason = "JNI requires a fixed exported symbol")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_halixm_hokacepatcher_NativeEngine_prepareGameApks<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    engine: JString<'local>,
    source: JString<'local>,
    destination: JString<'local>,
    certificate: JByteArray<'local>,
    public_key: JByteArray<'local>,
    callback: JObject<'local>,
) -> jstring {
    reply(&mut env, |env| {
        let engine = string(env, &engine)?;
        let source = string(env, &source)?;
        let destination = string(env, &destination)?;
        let mut signer = PlatformSigner {
            env,
            certificate,
            public_key,
            callback,
        };
        android::prepare(
            Path::new(&engine),
            Path::new(&source),
            Path::new(&destination),
            &mut signer,
        )
        .map(|report| report.to_string())
        .map_err(Refusal::from)
    })
}
