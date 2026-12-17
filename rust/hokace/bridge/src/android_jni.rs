//! Android JNI bridge and `ndk-context` initialization (trap T10, T11).
//!
//! Keeps `hokace-core` free of JNI/FRB and isolates all `unsafe` FFI/JNI setup here while
//! `crate::api` remains `#![forbid(unsafe_code)]`.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use hokace_core::android_host::{WorkerError, WorkerSignal};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue, JValueOwned};
use jni::sys::{JNI_VERSION_1_6, jint, jstring};
use jni::{JNIEnv, JavaVM};

/// `RustWorkerBridge`, kept from `nativeInitContext`: looking an app class up by name fails on a
/// thread that Rust started, because that thread only sees the system class loader.
static BRIDGE: OnceLock<GlobalRef> = OnceLock::new();

static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();
static APP_CONTEXT: OnceLock<GlobalRef> = OnceLock::new();
static TIMEOUT_REQUESTED: AtomicBool = AtomicBool::new(false);
static CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);
static WORKER_LOST: AtomicBool = AtomicBool::new(false);

/// The next signal Kotlin sent to the running action. Each one is returned once.
pub fn take_signal() -> Option<WorkerSignal> {
    [
        (&WORKER_LOST, WorkerSignal::WorkerLost),
        (&TIMEOUT_REQUESTED, WorkerSignal::TimedOut),
        (&CANCEL_REQUESTED, WorkerSignal::Stop),
    ]
    .into_iter()
    .find_map(|(flag, signal)| flag.swap(false, Ordering::AcqRel).then_some(signal))
}

/// Forget what was sent to an action that ended.
pub fn clear_signals() {
    while take_signal().is_some() {}
}

/// Returns `true` once `ndk-context` has been initialized with the Android `JavaVM` and `Context`.
pub fn is_context_initialized() -> bool {
    APP_CONTEXT.get().is_some()
}

/// One argument of a static `RustWorkerBridge` method.
#[derive(Debug, Clone, Copy)]
pub enum Arg<'a> {
    Text(&'a str),
    /// A null `String`.
    NoText,
    Int(i32),
    Long(i64),
    Flag(bool),
}

/// What a static `RustWorkerBridge` method returns.
pub trait Reply: Sized + Send {
    const SIGNATURE: &'static str;
    fn read(env: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self>;
}

impl Reply for () {
    const SIGNATURE: &'static str = "V";
    fn read(_: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        value.v()
    }
}

impl Reply for bool {
    const SIGNATURE: &'static str = "Z";
    fn read(_: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        value.z()
    }
}

impl Reply for i64 {
    const SIGNATURE: &'static str = "J";
    fn read(_: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        value.j()
    }
}

impl Reply for String {
    const SIGNATURE: &'static str = "Ljava/lang/String;";
    fn read(env: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        let text = JString::from(value.l()?);
        Ok(env.get_string(&text)?.into())
    }
}

fn call<T: Reply>(
    env: &mut JNIEnv<'_>,
    class: &GlobalRef,
    method: &str,
    args: &[Arg<'_>],
) -> jni::errors::Result<T> {
    let mut signature = String::from("(");
    let mut texts = Vec::with_capacity(args.len());
    for arg in args {
        signature.push_str(match arg {
            Arg::Text(_) | Arg::NoText => "Ljava/lang/String;",
            Arg::Int(_) => "I",
            Arg::Long(_) => "J",
            Arg::Flag(_) => "Z",
        });
        texts.push(match arg {
            Arg::Text(text) => JObject::from(env.new_string(text)?),
            _ => JObject::null(),
        });
    }
    signature.push(')');
    signature.push_str(T::SIGNATURE);
    let values: Vec<_> = args
        .iter()
        .zip(&texts)
        .map(|(arg, text)| match arg {
            Arg::Text(_) | Arg::NoText => JValue::Object(text),
            Arg::Int(value) => JValue::Int(*value),
            Arg::Long(value) => JValue::Long(*value),
            Arg::Flag(value) => JValue::Bool(u8::from(*value)),
        })
        .collect();
    let value = env.call_static_method(class, method, &signature, &values)?;
    T::read(env, value)
}

/// Clear the pending Java exception, which would break every later call on this thread, and describe
/// it through `RustWorkerBridge.describeFailure`.
fn failure(
    env: &mut JNIEnv<'_>,
    class: &GlobalRef,
    method: &str,
    error: &jni::errors::Error,
) -> WorkerError {
    let described = (|| -> jni::errors::Result<Option<String>> {
        if !env.exception_check()? {
            return Ok(None);
        }
        let thrown = env.exception_occurred()?;
        env.exception_clear()?;
        let value = env.call_static_method(
            class,
            "describeFailure",
            "(Ljava/lang/Throwable;)Ljava/lang/String;",
            &[JValue::Object(&thrown)],
        )?;
        String::read(env, value).map(Some)
    })();
    let _ = env.exception_clear();
    match described {
        Ok(Some(report)) => WorkerError::from_report(&report),
        _ => WorkerError::Refusal(format!("RustWorkerBridge.{method} failed: {error}")),
    }
}

/// Call the static `RustWorkerBridge` method `method` from any thread.
pub fn invoke<T: Reply>(method: &str, args: &[Arg<'_>]) -> Result<T, WorkerError> {
    let (Some(vm), Some(class)) = (JAVA_VM.get(), BRIDGE.get()) else {
        return Err(WorkerError::Refusal(
            "The Android bridge is not initialized".to_owned(),
        ));
    };
    let mut env = vm
        .attach_current_thread()
        .map_err(|error| WorkerError::Refusal(format!("Failed to attach JVM thread: {error}")))?;
    // Java frees local references only when a call returns to it; a Rust thread never does.
    env.with_local_frame(16, |env| -> jni::errors::Result<_> {
        Ok(call(env, class, method, args).map_err(|error| failure(env, class, method, &error)))
    })
    .unwrap_or_else(|error| {
        Err(WorkerError::Refusal(format!(
            "RustWorkerBridge.{method} failed: {error}"
        )))
    })
}

/// Opens and awaits the Kotlin privileged worker for `provider_key` (`shizuku`, `wireless`, `root`).
pub fn open_worker(provider_key: &str) -> Result<bool, WorkerError> {
    invoke("openWorker", &[Arg::Text(provider_key)])
}

/// Closes the active Kotlin privileged worker connection.
pub fn close_worker() -> Result<(), WorkerError> {
    invoke("closeWorker", &[])
}

/// Pushes a progress notification update to `PatchWorkerService` via `RustWorkerBridge`.
pub fn update_notification(
    title: &str,
    text: &str,
    cancel_label: Option<&str>,
    stopping: bool,
) -> Result<(), WorkerError> {
    invoke(
        "updateNotification",
        &[
            Arg::Text(title),
            Arg::Text(text),
            cancel_label.map_or(Arg::NoText, Arg::Text),
            Arg::Flag(stopping),
        ],
    )
}

/// Streams one progress/log line from a running Rust worker action to `RustWorkerBridge`.
pub fn report_progress(line: &str) -> Result<(), WorkerError> {
    invoke("onWorkerProgress", &[Arg::Text(line)])
}

#[unsafe(no_mangle)]
pub extern "system" fn JNI_OnLoad(vm: JavaVM, _reserved: *mut c_void) -> jint {
    let _ = JAVA_VM.set(vm);
    JNI_VERSION_1_6
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_halixm_hokacepatcher_RustWorkerBridge_nativeInitContext(
    env: JNIEnv<'_>,
    class: JClass<'_>,
    context: JObject<'_>,
) {
    if BRIDGE.get().is_none()
        && let Ok(class) = env.new_global_ref(class)
    {
        let _ = BRIDGE.set(class);
    }
    if APP_CONTEXT.get().is_some() {
        return;
    }
    let vm = match env.get_java_vm() {
        Ok(vm) => vm,
        Err(_) => return,
    };
    let vm_ptr = vm.get_java_vm_pointer() as *mut c_void;
    let _ = JAVA_VM.set(vm);

    if let Ok(global) = env.new_global_ref(context) {
        let raw_ctx = global.as_obj().as_raw() as *mut c_void;
        if APP_CONTEXT.set(global).is_ok() {
            // SAFETY: `vm_ptr` is the process `JavaVM*` and `raw_ctx` is a leaked process-lifetime
            // `GlobalRef` to the Android application `Context` stored in `APP_CONTEXT`.
            unsafe {
                ndk_context::initialize_android_context(vm_ptr, raw_ctx);
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_halixm_hokacepatcher_RustWorkerBridge_nativeOnTimeout(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
) {
    TIMEOUT_REQUESTED.store(true, Ordering::Release);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_halixm_hokacepatcher_RustWorkerBridge_nativeOnCancel(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
) {
    CANCEL_REQUESTED.store(true, Ordering::Release);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_halixm_hokacepatcher_RustWorkerBridge_nativeOnWorkerLost(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
) {
    WORKER_LOST.store(true, Ordering::Release);
}

/// Run one saved worker request to its end and return the record it saved. See
/// [`crate::android_worker::run`]. A refusal is thrown as an `IllegalStateException`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_halixm_hokacepatcher_RustWorkerBridge_nativeRunWorker<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    request: JString<'local>,
    provider: JString<'local>,
) -> jstring {
    let text = |env: &mut JNIEnv<'local>, value: &JString<'local>| {
        env.get_string(value)
            .map(String::from)
            .map_err(|error| format!("Invalid worker request: {error}"))
    };
    let result = text(&mut env, &request).and_then(|request| {
        let provider = text(&mut env, &provider)?;
        // Unwinding into Java would abort the app before its records are closed.
        catch_unwind(AssertUnwindSafe(|| {
            crate::android_worker::run(&request, &provider)
        }))
        .unwrap_or_else(|_| Err("The worker stopped unexpectedly".to_owned()))
    });
    match result.and_then(|record| env.new_string(record).map_err(|error| error.to_string())) {
        Ok(record) => record.into_raw(),
        Err(message) => {
            let _ = env.throw_new("java/lang/IllegalStateException", message);
            null_mut()
        }
    }
}

/// Advance or query the process `AutomaticFlow` state machine. See [`crate::android_flow::handle`].
/// A refusal is thrown as an `IllegalStateException`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_halixm_hokacepatcher_RustWorkerBridge_nativeFlow<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    command: JString<'local>,
) -> jstring {
    let result = env
        .get_string(&command)
        .map(String::from)
        .map_err(|error| format!("Invalid flow command: {error}"))
        .and_then(|command| {
            catch_unwind(AssertUnwindSafe(|| crate::android_flow::handle(&command)))
                .unwrap_or_else(|_| Err("The flow stopped unexpectedly".to_owned()))
        });
    match result.and_then(|reply| env.new_string(reply).map_err(|error| error.to_string())) {
        Ok(reply) => reply.into_raw(),
        Err(message) => {
            let _ = env.throw_new("java/lang/IllegalStateException", message);
            null_mut()
        }
    }
}
