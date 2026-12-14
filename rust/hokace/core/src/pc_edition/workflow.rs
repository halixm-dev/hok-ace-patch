//! Check, Install and Restore orchestration for the PC edition.

use serde_json::{Value, json};

use crate::pyos::{py_str, truthy};

const INSTALLED: &str = "installed";
const PRISTINE: &str = "not_installed";
const REPLACED: &str = "replaced_by_update";
const PARTIAL: &str = "partly_installed";
const FOREIGN: &str = "foreign";

#[derive(Debug)]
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
    let mixed = current == PARTIAL && truthy(&host.call("update_mix", Value::Null)?);
    let current = if mixed { json!(REPLACED) } else { current };
    let recoverable = if current == PARTIAL && !truthy(&state["files"]) {
        let written = host.call("files_written", receipts)?;
        truthy(&written) && !truthy(&host.call("matching", written)?[1])
    } else {
        false
    };
    let mut answer = json!({"action": "status", "state": current, "language": state["language"],
        "version": state["version"], "recoverable": recoverable, "counts": {}, "message": "",
        "skipped_atlases": []});
    if mixed || current == PARTIAL || current == FOREIGN || (quick && current == INSTALLED) {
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
    host.call("restore_after_update", Value::Null)?;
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
    if truthy(&host.call("restore_after_update", Value::Null)?) {
        return Ok(
            json!({"action": "restore", "state": PRISTINE, "language": null, "message": ""}),
        );
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeHost {
        state: Value,
        receipts: Value,
        current: &'static str,
        update_mix: bool,
        restored_after_update: bool,
        calls: Vec<String>,
    }

    impl Host for FakeHost {
        type Error = &'static str;

        fn call(&mut self, operation: &str, _argument: Value) -> Result<Value, Self::Error> {
            self.calls.push(operation.to_owned());
            Ok(match operation {
                "empty_replacements" | "clear_state" | "save_state" | "log" => Value::Null,
                "read_state" => self.state.clone(),
                "receipts" => self.receipts.clone(),
                "pending" | "recover" => json!(false),
                "classify" => json!(self.current),
                "update_mix" => json!(self.update_mix),
                "restore_after_update" => {
                    if self.update_mix {
                        self.restored_after_update = true;
                        self.current = REPLACED;
                        self.state = Value::Null;
                        json!(true)
                    } else {
                        json!(false)
                    }
                }
                "files_written" => json!({"1/1.db": "digest"}),
                "matching" => json!([["1/1.db"], []]),
                "stage" => json!({"catalog": "staged", "patched": {}, "skipped": []}),
                "bundled_catalog" | "restore_catalog" => json!("catalog"),
                "engine" => json!({"counts": {"already_english": 0, "translated": 1}, "message": "ok"}),
                "looks_translated" => json!(false),
                "version" => json!("1.0"),
                "verify_written" => json!({"1/1.db": "digest"}),
                _ => panic!("unexpected operation {operation}"),
            })
        }
    }

    #[test]
    fn check_reports_partial_update_as_replaced_without_scanning() {
        let mut host = FakeHost {
            state: json!({"language": "en", "version": "1.0", "files": {"1/1.db": "digest"}}),
            receipts: json!([{"files": [{"relative": "1/1.db", "after": "digest"}]}]),
            current: PARTIAL,
            update_mix: true,
            restored_after_update: false,
            calls: Vec::new(),
        };
        let answer = check(&mut host, false).unwrap();
        assert_eq!(answer["state"], REPLACED);
        assert!(!host.calls.iter().any(|call| call == "engine"));
    }

    #[test]
    fn install_restores_partial_update_before_reinstalling() {
        let mut host = FakeHost {
            state: json!({"language": "en", "version": "1.0", "files": {"1/1.db": "digest"}}),
            receipts: json!([{"files": [{"relative": "1/1.db", "after": "digest"}]}]),
            current: PARTIAL,
            update_mix: true,
            restored_after_update: false,
            calls: Vec::new(),
        };
        let answer = install(&mut host, "en").unwrap();
        assert!(host.restored_after_update);
        assert_eq!(answer["state"], INSTALLED);
        assert!(host.calls.iter().any(|call| call == "restore_after_update"));
    }

    #[test]
    fn restore_recovers_partial_update_and_returns_not_installed() {
        let mut host = FakeHost {
            state: json!({"language": "en", "version": "1.0", "files": {"1/1.db": "digest"}}),
            receipts: json!([{"files": [{"relative": "1/1.db", "after": "digest"}]}]),
            current: PARTIAL,
            update_mix: true,
            restored_after_update: false,
            calls: Vec::new(),
        };
        let answer = restore(&mut host).unwrap();
        assert!(host.restored_after_update);
        assert_eq!(answer["state"], PRISTINE);
        assert!(!host.calls.iter().any(|call| call == "engine"));
    }
}
