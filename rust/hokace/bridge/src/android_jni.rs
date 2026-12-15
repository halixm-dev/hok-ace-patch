//! Android JNI bridge and `ndk-context` initialization (trap T10, T11).
//!
//! Keeps `hokace-core` free of JNI/FRB and isolates all `unsafe` FFI/JNI setup here while
//! `crate::api` remains `#![forbid(unsafe_code)]`.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jint, JNI_VERSION_1_6};
use jni::{JNIEnv, JavaVM};

const BRIDGE_CLASS: &str = "dev/halixm/hokacepatcher/RustWorkerBridge";

static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();
static APP_CONTEXT: OnceLock<GlobalRef> = OnceLock::new();
static TIMEOUT_REQUESTED: AtomicBool = AtomicBool::new(false);
static CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);
static WORKER_LOST: AtomicBool = AtomicBool::new(false);

/// Returns `true` if `PatchWorkerService.onTimeout` signaled a checkpoint save.
pub fn is_timeout_requested() -> bool {
    TIMEOUT_REQUESTED.load(Ordering::Acquire)
}

pub fn clear_timeout_requested() {
    TIMEOUT_REQUESTED.store(false, Ordering::Release);
}

/// Returns `true` if the foreground notification's cancel action was tapped.
pub fn is_cancel_requested() -> bool {
    CANCEL_REQUESTED.load(Ordering::Acquire)
}

pub fn clear_cancel_requested() {
    CANCEL_REQUESTED.store(false, Ordering::Release);
}

/// Returns `true` if the privileged worker binder disconnected mid-run.
pub fn is_worker_lost() -> bool {
    WORKER_LOST.load(Ordering::Acquire)
}

pub fn clear_worker_lost() {
    WORKER_LOST.store(false, Ordering::Release);
}

/// Returns `true` once `ndk-context` has been initialized with the Android `JavaVM` and `Context`.
pub fn is_context_initialized() -> bool {
    APP_CONTEXT.get().is_some()
}

fn with_env<F, T>(f: F) -> Result<T, String>
where
    F: FnOnce(&mut JNIEnv<'_>) -> Result<T, String>,
{
    let vm = JAVA_VM
        .get()
        .ok_or_else(|| "Android JavaVM is not initialized".to_string())?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|err| format!("Failed to attach JVM thread: {err}"))?;
    f(&mut env)
}

/// Opens and awaits the Kotlin privileged worker for `provider_key` (`shizuku`, `wireless`, `root`).
pub fn open_worker(provider_key: &str) -> Result<bool, String> {
    with_env(|env| {
        let key = env
            .new_string(provider_key)
            .map_err(|err| format!("JNI string error: {err}"))?;
        let val = env
            .call_static_method(
                BRIDGE_CLASS,
                "openWorker",
                "(Ljava/lang/String;)Z",
                &[JValue::Object(&key)],
            )
            .map_err(|err| format!("RustWorkerBridge.openWorker failed: {err}"))?;
        val.z()
            .map_err(|err| format!("Unexpected return type from openWorker: {err}"))
    })
}

/// Closes the active Kotlin privileged worker connection.
pub fn close_worker() -> Result<(), String> {
    with_env(|env| {
        env.call_static_method(BRIDGE_CLASS, "closeWorker", "()V", &[])
            .map_err(|err| format!("RustWorkerBridge.closeWorker failed: {err}"))?;
        Ok(())
    })
}

/// Calls `IPrivilegedDeviceService.diagnostics()` via `RustWorkerBridge`.
pub fn worker_diagnostics() -> Result<String, String> {
    with_env(|env| {
        let val = env
            .call_static_method(BRIDGE_CLASS, "diagnostics", "()Ljava/lang/String;", &[])
            .map_err(|err| format!("RustWorkerBridge.diagnostics failed: {err}"))?;
        let obj = val
            .l()
            .map_err(|err| format!("Unexpected return type from diagnostics: {err}"))?;
        let jstr = JString::from(obj);
        env.get_string(&jstr)
            .map(|s| s.into())
            .map_err(|err| format!("Failed to read diagnostics string: {err}"))
    })
}

/// Pushes a progress notification update to `PatchWorkerService` via `RustWorkerBridge`.
pub fn update_notification(
    title: &str,
    text: &str,
    cancel_label: Option<&str>,
    stopping: bool,
) -> Result<(), String> {
    with_env(|env| {
        let j_title = env
            .new_string(title)
            .map_err(|err| format!("JNI string error: {err}"))?;
        let j_text = env
            .new_string(text)
            .map_err(|err| format!("JNI string error: {err}"))?;
        let j_cancel = match cancel_label {
            Some(label) => JObject::from(
                env.new_string(label)
                    .map_err(|err| format!("JNI string error: {err}"))?,
            ),
            None => JObject::null(),
        };
        env.call_static_method(
            BRIDGE_CLASS,
            "updateNotification",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
            &[
                JValue::Object(&j_title),
                JValue::Object(&j_text),
                JValue::Object(&j_cancel),
                JValue::Bool(if stopping { 1 } else { 0 }),
            ],
        )
        .map_err(|err| format!("RustWorkerBridge.updateNotification failed: {err}"))?;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn JNI_OnLoad(vm: JavaVM, _reserved: *mut c_void) -> jint {
    let _ = JAVA_VM.set(vm);
    JNI_VERSION_1_6
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_halixm_hokacepatcher_RustWorkerBridge_nativeInitContext(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
    context: JObject<'_>,
) {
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
