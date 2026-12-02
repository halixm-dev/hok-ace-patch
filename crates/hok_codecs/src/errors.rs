//! A core `PyError` raised as the Python exception it names, with its attributes.

use hokace_core::scan::{PyError, PyErrorDetail};
use pyo3::exceptions::{PyKeyError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyType};

pub(crate) fn python_error(py: Python<'_>, error: PyError) -> PyErr {
    match error.detail.as_deref() {
        Some(PyErrorDetail::Key(key)) => return PyKeyError::new_err(key.clone()),
        Some(PyErrorDetail::UnreachableSlot {
            path,
            key,
            slot_offset,
        }) => {
            let result = (|| -> PyResult<PyErr> {
                let path = py
                    .import("pathlib")?
                    .getattr("Path")?
                    .call1((path,))?
                    .unbind();
                let class = py
                    .import("qts_relocate")?
                    .getattr("UnreachableSlot")?
                    .cast_into::<PyType>()?;
                Ok(PyErr::from_type(class, (path, *key, *slot_offset)))
            })();
            return result.unwrap_or_else(|_| PyRuntimeError::new_err(error.message));
        }
        Some(PyErrorDetail::Json(doc)) => {
            return py
                .import("json")
                .and_then(|json| json.call_method1("loads", (doc,)))
                .err()
                .unwrap_or_else(|| PyValueError::new_err(error.message));
        }
        Some(PyErrorDetail::Utf8(bytes)) => {
            return PyBytes::new(py, bytes)
                .call_method1("decode", ("utf-8",))
                .err()
                .unwrap_or_else(|| PyValueError::new_err(error.message));
        }
        _ => {}
    }
    let module = match error.class {
        "NativeReadError" => "wxq_patch.native_verify",
        "LZ4BlockError" => "lz4.block",
        "Error" => "shutil",
        "BadZipFile" | "LargeZipFile" => "zipfile",
        "DeltaError" => "pristine_delta",
        "error" => "struct",
        _ => "builtins",
    };
    let class = py
        .import(module)
        .and_then(|module| module.getattr(error.class));
    match class.and_then(|class| class.cast_into::<PyType>().map_err(Into::into)) {
        Ok(class) => {
            let exception = PyErr::from_type(class, (error.message,));
            if let Some(PyErrorDetail::Os { errno, winerror }) = error.detail.as_deref() {
                let value = exception.value(py);
                let _ = value.setattr("errno", *errno);
                if let Some(code) = winerror {
                    let _ = value.setattr("winerror", *code);
                }
            }
            exception
        }
        Err(_) => PyRuntimeError::new_err(format!("{}: {}", error.class, error.message)),
    }
}
