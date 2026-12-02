//! Python UI callbacks for the native Windows mobile workflow.

use std::path::{Path, PathBuf};

use hokace_core::{
    adb_device::patch_error,
    game_data_pull::PullHost,
    patch_session::{OwnedControl, OwnedRun},
    patcher_core::{self, PreparationHost, ProcessRequest, WorkflowHost},
    scan::{PyError, PyErrorDetail},
    translation_payload::BuildHost,
};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};
use serde_json::{Value, json};

struct Host<'a> {
    callback: &'a Py<PyAny>,
    register_control: Option<&'a Py<PyAny>>,
}

#[pyclass(frozen)]
struct WindowsMobileControl(OwnedControl);

#[pymethods]
impl WindowsMobileControl {
    fn apply(&self, py: Python<'_>, stop: bool, close: bool) -> PyResult<bool> {
        // The worker may need the GIL for its final control poll while this saver waits.
        py.detach(|| self.0.apply(stop, close)).map_err(|error| {
            if error.class == "SessionError"
                && let Some((key, detail)) = error.message.split_once(": ")
                && let Ok(exception) = py
                    .import("patch_session")
                    .and_then(|module| module.call_method1("SessionError", (key, detail)))
            {
                return PyErr::from_value(exception);
            }
            crate::errors::python_error(py, error)
        })
    }
}

impl Host<'_> {
    fn call(&self, op: &str, payload: Value) -> Result<Value, PyError> {
        Python::attach(|py| {
            let result = self
                .callback
                .call1(py, (op, payload.to_string()))
                .and_then(|value| value.extract::<String>(py))
                .map_err(|error| callback_error(py, error))?;
            serde_json::from_str(&result)
                .map_err(|error| PyError::new("UiCallbackError", error.to_string()))
        })
    }

    fn notify(&self, op: &str, value: Value) {
        let _ = self.call(op, value);
    }

    fn space(&self, path: &Path) -> Result<Option<u64>, PyError> {
        Ok(self.call("space", json!(path.to_string_lossy()))?.as_u64())
    }
}

fn callback_error(py: Python<'_>, error: PyErr) -> PyError {
    let fallback = || PyError::new("UiCallbackError", error.to_string());
    let exception = error.value(py);
    let Ok(keys) = exception
        .getattr("keys")
        .and_then(|value| value.extract::<Vec<String>>())
    else {
        return fallback();
    };
    let [key] = keys.as_slice() else {
        return fallback();
    };
    let Ok(values) = exception
        .getattr("values")
        .and_then(|value| value.cast_into::<PyDict>().map_err(Into::into))
    else {
        return fallback();
    };
    let values = values
        .iter()
        .map(|(name, value)| Ok((name.extract::<String>()?, value.str()?.to_str()?.to_owned())))
        .collect::<PyResult<Vec<_>>>();
    let Ok(values) = values else {
        return fallback();
    };
    let Ok(message) = exception
        .str()
        .and_then(|value| Ok(value.to_str()?.to_owned()))
    else {
        return fallback();
    };
    PyError {
        class: "PatchError",
        message,
        detail: Some(Box::new(PyErrorDetail::PatchKey {
            key: key.clone(),
            values,
        })),
    }
}

impl PreparationHost for Host<'_> {
    fn check_work_dir(&mut self, directory: &Path) -> Result<(), PyError> {
        self.call("check_work_dir", json!(directory.to_string_lossy()))?;
        Ok(())
    }
    fn approve_conversion(&mut self, plan: &Value) -> Result<bool, PyError> {
        Ok(self.call("approve", plan.clone())? == true)
    }
    fn available_space(&mut self, path: &Path) -> Option<u64> {
        self.space(path).ok().flatten()
    }
    fn wait_for_downloads(&mut self) -> Result<(), PyError> {
        self.call("downloads", Value::Null)?;
        self.control_boundary()
    }
    fn log(&mut self, line: String) {
        self.notify("log", json!(line));
    }
    fn progress(&mut self, done: usize, total: usize) -> Result<(), PyError> {
        self.call("apk", json!([done, total]))?;
        self.control_boundary()
    }
}

impl PullHost for Host<'_> {
    fn status(&mut self, detail: &str) {
        self.notify("pull_start", json!(detail));
    }
    fn progress(&mut self, bytes: u64, rate: f64) {
        self.notify("pull_progress", json!([bytes, rate]));
    }
    fn log(&mut self, line: &str) {
        self.notify("log", json!(line));
    }
    fn available_space(&mut self, path: &Path) -> Result<u64, PyError> {
        Ok(self.space(path)?.unwrap_or(0))
    }
    fn done(&mut self, version: &str) {
        self.notify("pull_done", json!(version));
    }
}

impl BuildHost for Host<'_> {
    fn control_boundary(&mut self) -> Result<(), PyError> {
        let control = self.call("control", Value::Null)?;
        let key = if control["stop"] == true {
            "error_cancelled"
        } else if control["close"] == true {
            "error_close_preserved"
        } else {
            return Ok(());
        };
        Err(patch_error(key, &[]))
    }
    fn start(&mut self, detail: &str) {
        self.notify("build_start", json!(detail));
    }
    fn progress(&mut self, line: &str) -> Result<(), PyError> {
        self.call("log", json!(line))?;
        self.control_boundary()
    }
    fn log(&mut self, line: &str) {
        self.notify("log", json!(line));
    }
    fn done(&mut self, detail: &str) {
        self.notify("build_done", json!(detail));
    }
}

impl WorkflowHost for Host<'_> {
    fn register_control(&mut self, owner: &mut OwnedRun) -> Result<(), PyError> {
        if let Some(register) = self.register_control {
            let control = owner.share_control()?;
            Python::attach(|py| {
                let handle = Py::new(py, WindowsMobileControl(control))
                    .map_err(|error| callback_error(py, error))?;
                register
                    .call1(py, (handle,))
                    .map_err(|error| callback_error(py, error))?;
                Ok(())
            })?;
        }
        Ok(())
    }

    fn persist_control(&mut self, owner: &mut OwnedRun) -> Result<(), PyError> {
        let control = self.call("control", Value::Null)?;
        owner.apply_control(control["stop"] == true, control["close"] == true)?;
        Ok(())
    }

    fn event(&mut self, state: &str, next_action: &str, run_id: &str) {
        self.notify("run_event", json!([state, next_action, run_id]));
    }
}

#[pyfunction]
#[pyo3(signature = (request, callback, register_control=None))]
pub(crate) fn windows_mobile_run(
    py: Python<'_>,
    request: &str,
    callback: Py<PyAny>,
    register_control: Option<Py<PyAny>>,
) -> PyResult<String> {
    let request: Value =
        serde_json::from_str(request).map_err(|error| PyValueError::new_err(error.to_string()))?;
    let path = |key: &str| {
        request[key]
            .as_str()
            .map(PathBuf::from)
            .ok_or_else(|| PyValueError::new_err(format!("Missing {key}")))
    };
    let (work, resources, state, adb_path) = (
        path("work")?,
        path("resources")?,
        path("state")?,
        path("adb")?,
    );
    let result = py.detach(|| {
        let mut host = Host {
            callback: &callback,
            register_control: register_control.as_ref(),
        };
        let mut boundary = || {
            Host {
                callback: &callback,
                register_control: None,
            }
            .control_boundary()
        };
        patcher_core::run_process(
            ProcessRequest {
                state: &state,
                adb: &adb_path,
                work: &work,
                resources: &resources,
                producer: request
                    .get("producer")
                    .filter(|producer| !producer.is_null()),
                language: request["language"].as_str().unwrap_or("en"),
                remove: request["remove"] == true,
                recovery_only: request["recovery_only"] == true,
                explicit_retry: request["retry"] == true,
            },
            &mut host,
            &mut boundary,
            |work| {
                let phone = Host {
                    callback: &callback,
                    register_control: None,
                }
                .call("select", json!(work.to_string_lossy()))?;
                let serial = phone[0]
                    .as_str()
                    .ok_or_else(|| PyError::new("ValueError", "Missing phone serial"))?;
                let user = phone[1]
                    .as_u64()
                    .and_then(|user| u32::try_from(user).ok())
                    .ok_or_else(|| PyError::new("ValueError", "Missing Android user"))?;
                Ok((serial.into(), user))
            },
        )
    });
    Ok(match result {
        Ok(receipt) => json!({"ok":receipt}),
        Err(error) => {
            let (key, values) = match error.detail.as_deref() {
                Some(PyErrorDetail::PatchKey { key, values }) => (
                    Some(key),
                    values
                        .iter()
                        .cloned()
                        .collect::<std::collections::BTreeMap<_, _>>(),
                ),
                _ => (None, Default::default()),
            };
            json!({"error":{"class":error.class,"message":error.message,"key":key,"values":values}})
        }
    }
    .to_string())
}
