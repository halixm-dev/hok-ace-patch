//! Python entry points for `app/apk_tools.py` on the Rust core (`hokace_core::apk_tools`).
//!
//! `apk_sign_v2`, `apk_signed_with` and `apk_identity` give Python's bytes and values;
//! `apk_rewrite` copies each entry's compressed bytes (ADR-023). Each releases the GIL while it
//! reads or writes, and `progress` takes it back for each call.

use std::collections::HashMap;
use std::path::PathBuf;

use hokace_core::apk_tools;
use pyo3::prelude::*;

use crate::errors::python_error;

#[pyfunction]
#[pyo3(signature = (source, target, replacements, progress=None))]
pub(crate) fn apk_rewrite(
    py: Python<'_>,
    source: PathBuf,
    target: PathBuf,
    replacements: HashMap<String, Vec<u8>>,
    progress: Option<Py<PyAny>>,
) -> PyResult<()> {
    let mut callback_error: Option<PyErr> = None;
    let result = py.detach(|| {
        apk_tools::rewrite_apk(&source, &target, &replacements, &mut |done, total| {
            if let (Some(progress), None) = (&progress, &callback_error) {
                Python::attach(|py| {
                    if let Err(error) = progress.call1(py, (done, total)) {
                        callback_error = Some(error);
                    }
                });
            }
        })
    });
    if let Some(error) = callback_error {
        return Err(error);
    }
    result.map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn apk_sign_v2(
    py: Python<'_>,
    source: PathBuf,
    target: PathBuf,
    key_der: Vec<u8>,
    cert_der: Vec<u8>,
) -> PyResult<()> {
    py.detach(|| apk_tools::sign_v2(&source, &target, &key_der, &cert_der))
        .map_err(|error| python_error(py, error))
}

/// `sign_v2(..., rsa_signer=..., public_key_der=...)`: RSA through the platform's adapter (the
/// Android app's stable-key Java signer). The first exception the signer raises is raised.
#[pyfunction]
pub(crate) fn apk_sign_v2_with(
    py: Python<'_>,
    source: PathBuf,
    target: PathBuf,
    cert_der: Vec<u8>,
    public_key_der: Vec<u8>,
    rsa_signer: Py<PyAny>,
) -> PyResult<()> {
    let mut callback_error: Option<PyErr> = None;
    let result = py.detach(|| {
        apk_tools::sign_v2_with(&source, &target, &cert_der, &public_key_der, &mut |data| {
            Python::attach(|py| {
                match rsa_signer
                    .call1(py, (pyo3::types::PyBytes::new(py, data),))
                    .and_then(|signature| signature.extract::<Vec<u8>>(py))
                {
                    Ok(signature) => Ok(signature),
                    Err(error) => {
                        callback_error.get_or_insert(error);
                        Err(hokace_core::scan::PyError::new(
                            "RuntimeError",
                            "rsa_signer failed",
                        ))
                    }
                }
            })
        })
    });
    if let Some(error) = callback_error {
        return Err(error);
    }
    result.map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn apk_signed_with(py: Python<'_>, apk: PathBuf, cert_der: Vec<u8>) -> PyResult<bool> {
    py.detach(|| apk_tools::signed_with(&apk, &cert_der))
        .map_err(|error| python_error(py, error))
}

/// `apk_identity(apk)` as JSON text (`json.loads` gives Python's dict).
#[pyfunction]
pub(crate) fn apk_identity(py: Python<'_>, apk: PathBuf) -> PyResult<String> {
    py.detach(|| apk_tools::apk_identity(&apk))
        .map(|value| value.to_string())
        .map_err(|error| python_error(py, error))
}
