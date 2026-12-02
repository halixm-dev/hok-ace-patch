//! Check, Install and Restore orchestration for the PC edition.

use serde_json::{Value, json};

use crate::pyos::{py_str, truthy};

const INSTALLED: &str = "installed";
const PRISTINE: &str = "not_installed";
const REPLACED: &str = "replaced_by_update";
const PARTIAL: &str = "partly_installed";
const FOREIGN: &str = "foreign";

pub enum Failure<E> {
    Host(E),
    Repair(&'static str),
    Install(Value),
}

pub trait Host {
    type Error;

    fn call(&mut self, operation: &str, argument: Value) -> Result<Value, Self::Error>;
}

impl<E> From<E> for Failure<E> {
    fn from(error: E) -> Self {
        Self::Host(error)
    }
}

fn message(result: &Value) -> Value {
    result.get("message").cloned().unwrap_or(json!(""))
}

fn counts(result: &Value) -> Value {
    result.get("counts").cloned().unwrap_or(json!({}))
}

pub fn check<H: Host>(host: &mut H, quick: bool) -> Result<Value, Failure<H::Error>> {
    host.call("empty_replacements", Value::Null)?;
    let state = host.call("read_state", Value::Null)?;
    let receipts = host.call("receipts", Value::Null)?;
    if truthy(&host.call("pending", Value::Null)?) {
        return Ok(json!({"action": "status", "state": PARTIAL, "recoverable": true}));
    }
    let current = host.call("classify", json!([state, receipts]))?;
    let recoverable = if current == PARTIAL && !truthy(&state["files"]) {
        let written = host.call("files_written", receipts)?;
        truthy(&written) && !truthy(&host.call("matching", written)?[1])
    } else {
        false
    };
    let mut answer = json!({"action": "status", "state": current, "language": state["language"],
        "version": state["version"], "recoverable": recoverable, "counts": {}, "message": "",
        "skipped_atlases": []});
    if current == PARTIAL || current == FOREIGN || (quick && current == INSTALLED) {
        return Ok(answer);
    }
    let stage = if quick {
        json!({"catalog": host.call("bundled_catalog", Value::Null)?})
    } else {
        host.call(
            "stage",
            if current == INSTALLED {
                state
            } else {
                Value::Null
            },
        )?
    };
    let status = host.call("engine", json!(["status", stage["catalog"]]))?;
    if (current == PRISTINE || current == REPLACED)
        && truthy(&host.call("looks_translated", counts(&status))?)
    {
        answer["state"] = json!(FOREIGN);
    }
    if !quick {
        answer["counts"] = counts(&status);
        answer["message"] = message(&status);
        answer["skipped_atlases"] = stage["skipped"].clone();
    }
    Ok(answer)
}

pub fn install<H: Host>(host: &mut H, language: &str) -> Result<Value, Failure<H::Error>> {
    host.call("recover", Value::Null)?;
    let mut state = host.call("read_state", Value::Null)?;
    let receipts = host.call("receipts", Value::Null)?;
    let written = host.call("files_written", receipts.clone())?;
    let current = host.call("classify", json!([state, receipts]))?;
    if current == FOREIGN {
        return Err(Failure::Repair("pc_foreign_install"));
    }
    if current == PARTIAL && truthy(&state["files"]) {
        return Err(Failure::Repair("pc_receipts_mismatch"));
    }
    let stage = if current == PRISTINE || current == REPLACED {
        let stage = host.call("stage", Value::Null)?;
        host.call("empty_replacements", Value::Null)?;
        let status = host.call("engine", json!(["status", stage["catalog"]]))?;
        if truthy(&host.call("looks_translated", counts(&status))?) {
            return Err(Failure::Repair("pc_foreign_install"));
        }
        if current == REPLACED {
            host.call("log", json!("PC edition: the launcher replaced the previous patch; installing against the updated files"))?;
        }
        stage
    } else {
        if !truthy(&written) || truthy(&host.call("matching", written)?[1]) {
            return Err(Failure::Repair("pc_receipts_mismatch"));
        }
        let version = host.call("version", Value::Null)?;
        if state["language"] != language || state["version"] != version {
            host.call("log", json!("PC edition: restoring the previous patch before installing the selected translation"))?;
            let catalog = host.call("restore_catalog", Value::Null)?;
            host.call("engine", json!(["restore", catalog]))?;
            host.call("clear_state", Value::Null)?;
            state = Value::Null;
        }
        host.call("stage", state)?
    };
    host.call("empty_replacements", Value::Null)?;
    let result = host.call("engine", json!(["install", stage["catalog"]]))?;
    let receipts = host.call("receipts", Value::Null)?;
    let written = host.call("files_written", receipts)?;
    let files = host.call("verify_written", written)?;
    if !truthy(&files) {
        return Err(Failure::Install(message(&result)));
    }
    let version = host.call("version", Value::Null)?;
    host.call(
        "save_state",
        json!({"schema": 1, "version": version, "language": language,
        "files": files, "patched": stage["patched"]}),
    )?;
    Ok(
        json!({"action": "install", "state": INSTALLED, "language": language,
        "counts": counts(&result), "message": message(&result), "skipped_atlases": stage["skipped"]}),
    )
}

pub fn restore<H: Host>(host: &mut H) -> Result<Value, Failure<H::Error>> {
    let recovered = truthy(&host.call("recover", Value::Null)?);
    let receipts = host.call("receipts", Value::Null)?;
    let written = host.call("files_written", receipts)?;
    let matching = host.call("matching", written)?;
    let same = truthy(&matching[0]);
    if truthy(&matching[1]) {
        return Err(Failure::Repair("pc_receipts_mismatch"));
    }
    let result = if same {
        let state = host.call("read_state", Value::Null)?;
        let current = host.call("classify", json!([state, []]))?;
        if current == PARTIAL || current == REPLACED {
            return Err(Failure::Repair("pc_receipts_mismatch"));
        }
        let catalog = host.call("restore_catalog", Value::Null)?;
        host.call("engine", json!(["restore", catalog]))?
    } else if recovered {
        json!({})
    } else {
        return Err(Failure::Repair("pc_no_receipt"));
    };
    host.call("clear_state", Value::Null)?;
    host.call(
        "log",
        json!(format!("PC edition: {}", py_str(&message(&result)))),
    )?;
    Ok(
        json!({"action": "restore", "state": PRISTINE, "language": null, "message": message(&result)}),
    )
}
