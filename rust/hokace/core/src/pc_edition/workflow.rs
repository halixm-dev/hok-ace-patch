//! Check, Install and Restore orchestration for the PC edition.

use serde_json::{Value, json};

use crate::pyos::{py_str, truthy};

const INSTALLED: &str = "installed";
const PRISTINE: &str = "not_installed";
const REPLACED: &str = "replaced_by_update";
const PARTIAL: &str = "partly_installed";
const FOREIGN: &str = "foreign";
const REDOWNLOAD_WAITING: &str = "redownload_waiting";

fn merge_packages(a: &Value, b: &Value) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    for source in [a, b] {
        if let Some(items) = source.as_array() {
            for item in items {
                if let Some(name) = item.as_str()
                    && crate::pyos::is_ascii_decimal(name)
                {
                    seen.insert(name.to_owned());
                }
            }
        }
    }
    let mut out: Vec<String> = seen.into_iter().collect();
    out.sort_by_key(|name| crate::pristine_delta::decimal_key(name));
    out
}

fn foreign_details<H: Host>(
    host: &mut H,
    status: &Value,
) -> Result<(Vec<String>, u64, bool, Value), Failure<H::Error>> {
    let mismatched = host.call("mismatched_packages", Value::Null)?;
    let from_status = status.get("foreign_packages").unwrap_or(&Value::Null);
    let pkgs = merge_packages(from_status, &mismatched);
    let bytes = host
        .call("package_dirs_bytes", json!(pkgs))?
        .as_u64()
        .unwrap_or(0);
    let title_changed = truthy(&host.call("title_changed", Value::Null)?);
    let launcher_exe = host.call("launcher_exe_path", Value::Null)?;
    Ok((pkgs, bytes, title_changed, launcher_exe))
}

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
    let missing = host.call("missing_packages", Value::Null)?;
    if missing.as_array().is_some_and(|items| !items.is_empty()) {
        let launcher_exe = host.call("launcher_exe_path", Value::Null)?;
        return Ok(json!({
            "action": "status",
            "state": REDOWNLOAD_WAITING,
            "language": null,
            "version": null,
            "recoverable": false,
            "missing_packages": missing,
            "launcher_exe_path": launcher_exe,
            "counts": {},
            "message": "",
            "skipped_atlases": [],
        }));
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
    if current == INSTALLED {
        answer["foreign_base"] = json!(truthy(&state["foreign_base"]));
    }
    if current == FOREIGN {
        let probe_catalog = host.call("bundled_catalog", Value::Null)?;
        host.call("empty_replacements", Value::Null)?;
        let status = host.call("engine", json!(["status", probe_catalog]))?;
        let (pkgs, bytes, title_changed, launcher_exe) = foreign_details(host, &status)?;
        answer["foreign_packages"] = json!(pkgs);
        answer["foreign_packages_bytes"] = json!(bytes);
        answer["foreign_title_changed"] = json!(title_changed);
        answer["launcher_exe_path"] = launcher_exe;
        if !quick {
            answer["counts"] = counts(&status);
            answer["message"] = message(&status);
        }
        answer["foreign_backup_available"] =
            json!(truthy(&host.call("foreign_backup_available", Value::Null)?));
        answer["foreign_base"] = json!(true);
    }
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
        let (pkgs, bytes, title_changed, launcher_exe) = foreign_details(host, &status)?;
        answer["state"] = json!(FOREIGN);
        answer["foreign_packages"] = json!(pkgs);
        answer["foreign_packages_bytes"] = json!(bytes);
        answer["foreign_title_changed"] = json!(title_changed);
        answer["launcher_exe_path"] = launcher_exe;
        answer["foreign_backup_available"] =
            json!(truthy(&host.call("foreign_backup_available", Value::Null)?));
        answer["foreign_base"] = json!(true);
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
    let missing = host.call("missing_packages", Value::Null)?;
    if missing.as_array().is_some_and(|items| !items.is_empty()) {
        let launcher_exe = host.call("launcher_exe_path", Value::Null)?;
        return Ok(json!({
            "action": "install",
            "state": REDOWNLOAD_WAITING,
            "language": language,
            "missing_packages": missing,
            "launcher_exe_path": launcher_exe,
            "counts": {},
            "message": "",
            "skipped_atlases": [],
        }));
    }
    host.call("restore_after_update", Value::Null)?;
    let mut state = host.call("read_state", Value::Null)?;
    let receipts = host.call("receipts", Value::Null)?;
    let written = host.call("files_written", receipts.clone())?;
    let current = host.call("classify", json!([state, receipts]))?;
    let mut restored_count = 0u64;
    let mut foreign_base = false;
    if current == FOREIGN {
        foreign_base = true;
    }
    if current == PARTIAL && truthy(&state["files"]) {
        return Err(Failure::Repair("pc_receipts_mismatch"));
    }
    let stage = if foreign_base || current == PRISTINE || current == REPLACED {
        let mut stage = if foreign_base {
            Value::Null
        } else {
            host.call("stage", Value::Null)?
        };
        let mut is_replaced = current == REPLACED;
        let mut foreign_status = Value::Null;
        if !foreign_base {
        host.call("empty_replacements", Value::Null)?;
        let status = host.call("engine", json!(["status", stage["catalog"]]))?;
        if truthy(&host.call("looks_translated", counts(&status))?) {
            foreign_status = status;
            foreign_base = true;
        }
        }
        if foreign_base {
            restored_count = host
                .call("restore_foreign_backup", Value::Null)?
                .as_u64()
                .unwrap_or(0);
            if restored_count > 0 {
                host.call(
                    "log",
                    json!(format!(
                        "Restored {restored_count} original file(s) from a prior patch backup"
                    )),
                )?;
                let receipts = host.call("receipts", Value::Null)?;
                let after = host.call("classify", json!([state, receipts]))?;
                is_replaced = after == REPLACED;
                if after == FOREIGN {
                    foreign_base = true;
                } else {
                    let probe_catalog = host.call("bundled_catalog", Value::Null)?;
                    host.call("empty_replacements", Value::Null)?;
                    let status = host.call("engine", json!(["status", probe_catalog]))?;
                    foreign_base = truthy(&host.call("looks_translated", counts(&status))?);
                    foreign_status = status;
                }
            }
            if foreign_base {
                if foreign_status.is_null() {
                    let probe_catalog = host.call("bundled_catalog", Value::Null)?;
                    host.call("empty_replacements", Value::Null)?;
                    foreign_status = host.call("engine", json!(["status", probe_catalog]))?;
                }
                let (pkgs, bytes, title_changed, launcher_exe) =
                    foreign_details(host, &foreign_status)?;
                let deleted = host.call(
                    "delete_foreign_packages",
                    json!({"packages": pkgs, "delete_title": title_changed}),
                )?;
                let deleted_packages = deleted
                    .get("deleted_packages")
                    .cloned()
                    .unwrap_or_else(|| json!([]));
                let deleted_bytes = deleted
                    .get("deleted_bytes")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                host.call(
                    "log",
                    json!(format!(
                        "Deleted conflicting package(s) {}; open the game launcher to download original files",
                        pkgs.join(", ")
                    )),
                )?;
                let missing_after = host.call("missing_packages", Value::Null)?;
                return Ok(json!({
                    "action": "install",
                    "state": REDOWNLOAD_WAITING,
                    "language": language,
                    "deleted_packages": deleted_packages,
                    "deleted_bytes": deleted_bytes,
                    "missing_packages": missing_after,
                    "foreign_packages": pkgs,
                    "foreign_packages_bytes": bytes,
                    "foreign_title_changed": title_changed,
                    "launcher_exe_path": launcher_exe,
                    "restored_from_foreign_backup": restored_count > 0,
                    "counts": counts(&foreign_status),
                    "message": "",
                    "skipped_atlases": [],
                }));
            } else {
                stage = host.call("stage", Value::Null)?;
            }
        }
        if !foreign_base && is_replaced {
            host.call(
                "log",
                json!(
                    "The launcher replaced the previous patch; installing against the updated files"
                ),
            )?;
        }
        stage
    } else {
        if !truthy(&written) || truthy(&host.call("matching", written)?[1]) {
            return Err(Failure::Repair("pc_receipts_mismatch"));
        }
        let was_foreign_base = truthy(&state["foreign_base"]);
        foreign_base = was_foreign_base;
        let version = host.call("version", Value::Null)?;
        if state["language"] != language || state["version"] != version {
            host.call(
                "log",
                json!("Restoring the previous patch before installing the selected translation"),
            )?;
            let catalog = host.call("restore_catalog", Value::Null)?;
            host.call("engine", json!(["restore", catalog]))?;
            host.call("clear_state", Value::Null)?;
            state = if was_foreign_base {
                json!({"foreign_base": true})
            } else {
                Value::Null
            };
        }
        host.call("stage", state)?
    };
    host.call("empty_replacements", Value::Null)?;
    let result = host.call("engine", json!(["install", stage["catalog"]]))?;
    let receipts = host.call("receipts", Value::Null)?;
    let written = host.call("files_written", receipts)?;
    let files = host.call("verify_written", written)?;
    if !truthy(&files) {
        let result_counts = counts(&result);
        if foreign_base
            && (result.get("state").and_then(Value::as_str) == Some("current")
                || result_counts["already_english"].as_u64().unwrap_or(0) > 0)
        {
            return Ok(json!({
                "action": "install",
                "state": INSTALLED,
                "language": language,
                "foreign_base": true,
                "already_current": true,
                "restored_from_foreign_backup": restored_count > 0,
                "counts": result_counts,
                "message": message(&result),
                "skipped_atlases": stage["skipped"],
            }));
        }
        return Err(Failure::Install(message(&result)));
    }
    let version = host.call("version", Value::Null)?;
    host.call(
        "save_state",
        json!({"schema": 1, "version": version, "language": language,
        "foreign_base": foreign_base, "files": files, "patched": stage["patched"]}),
    )?;
    Ok(
        json!({"action": "install", "state": INSTALLED, "language": language,
        "foreign_base": foreign_base, "restored_from_foreign_backup": restored_count > 0,
        "counts": counts(&result), "message": message(&result), "skipped_atlases": stage["skipped"]}),
    )
}

pub fn restore<H: Host>(host: &mut H) -> Result<Value, Failure<H::Error>> {
    let initial_state = host.call("read_state", Value::Null)?;
    let was_foreign_base = truthy(&initial_state["foreign_base"]);
    let recovered = truthy(&host.call("recover", Value::Null)?);
    if truthy(&host.call("restore_after_update", Value::Null)?) {
        return Ok(
            json!({"action": "restore", "state": PRISTINE, "language": null, "foreign_base": was_foreign_base, "message": ""}),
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
    host.call("log", json!(py_str(&message(&result))))?;
    Ok(
        json!({"action": "restore", "state": PRISTINE, "language": null, "foreign_base": was_foreign_base, "message": message(&result)}),
    )
}

pub fn clean_foreign<H: Host>(host: &mut H) -> Result<Value, Failure<H::Error>> {
    host.call("recover", Value::Null)?;
    let probe_catalog = host.call("bundled_catalog", Value::Null)?;
    host.call("empty_replacements", Value::Null)?;
    let status = host.call("engine", json!(["status", probe_catalog]))?;
    let (pkgs, _, title_changed, _) = foreign_details(host, &status)?;
    let deletion = host.call(
        "delete_foreign_packages",
        json!({"packages": pkgs, "delete_title": title_changed}),
    )?;
    let missing_after = host.call("missing_packages", Value::Null)?;
    let launcher_exe = host.call("launcher_exe_path", Value::Null)?;
    Ok(json!({
        "action": "clean_foreign",
        "state": REDOWNLOAD_WAITING,
        "deleted_packages": deletion.get("deleted_packages").cloned().unwrap_or_else(|| json!([])),
        "deleted_bytes": deletion.get("deleted_bytes").cloned().unwrap_or_else(|| json!(0)),
        "missing_packages": missing_after,
        "launcher_exe_path": launcher_exe,
    }))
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
                "foreign_backup_available" => json!(false),
                "restore_foreign_backup" => json!(0),
                "missing_packages" | "mismatched_packages" => json!([]),
                "package_dirs_bytes" => json!(0),
                "title_changed" => json!(false),
                "launcher_exe_path" => Value::Null,
                "delete_foreign_packages" => {
                    json!({"deleted_packages": [], "deleted_bytes": 0, "deleted_title": false})
                }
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
        assert_eq!(answer["foreign_base"], json!(false));
    }

    struct ForeignHost {
        state: Value,
        current: &'static str,
        looks_translated: bool,
        foreign_backup_available: bool,
        restore_backup_count: u64,
        restore_clears_foreign: bool,
        zero_net_diff: bool,
        missing_packages: Vec<String>,
        mismatched_packages: Vec<String>,
        package_dirs_bytes: u64,
        title_changed: bool,
        launcher_exe_path: Option<String>,
        scan_foreign_packages: Vec<String>,
        deleted_calls: Vec<Value>,
        stage_args: Vec<Value>,
        saved_state: Option<Value>,
        calls: Vec<String>,
    }

    impl ForeignHost {
        fn new(current: &'static str) -> Self {
            Self {
                state: Value::Null,
                current,
                looks_translated: false,
                foreign_backup_available: false,
                restore_backup_count: 0,
                restore_clears_foreign: false,
                zero_net_diff: false,
                missing_packages: Vec::new(),
                mismatched_packages: Vec::new(),
                package_dirs_bytes: 0,
                title_changed: false,
                launcher_exe_path: None,
                scan_foreign_packages: Vec::new(),
                deleted_calls: Vec::new(),
                stage_args: Vec::new(),
                saved_state: None,
                calls: Vec::new(),
            }
        }
    }

    impl Host for ForeignHost {
        type Error = &'static str;

        fn call(&mut self, operation: &str, argument: Value) -> Result<Value, Self::Error> {
            self.calls.push(operation.to_owned());
            Ok(match operation {
                "empty_replacements" | "clear_state" | "log" => Value::Null,
                "save_state" => {
                    self.saved_state = Some(argument);
                    Value::Null
                }
                "read_state" => self.state.clone(),
                "receipts" => json!([]),
                "pending" | "recover" | "update_mix" | "restore_after_update" => json!(false),
                "classify" => json!(self.current),
                "files_written" => {
                    if self.zero_net_diff {
                        json!({})
                    } else {
                        json!({"1/1.db": "digest"})
                    }
                }
                "matching" => json!([["1/1.db"], []]),
                "stage" => {
                    self.stage_args.push(argument);
                    json!({"catalog": "staged", "patched": {}, "skipped": []})
                }
                "bundled_catalog" | "restore_catalog" => json!("catalog"),
                "engine" => {
                    if argument[0] == "status" {
                        json!({
                            "counts": {"already_english": 10, "translated": 0},
                            "foreign_packages": self.scan_foreign_packages,
                            "message": "ok",
                        })
                    } else if argument[0] == "install" && self.zero_net_diff {
                        json!({"state": "current", "counts": {"already_english": 10, "translated": 0}, "message": "already current"})
                    } else {
                        json!({"counts": {"already_english": 0, "translated": 5}, "message": "ok"})
                    }
                }
                "looks_translated" => json!(self.looks_translated),
                "missing_packages" => json!(self.missing_packages),
                "mismatched_packages" => json!(self.mismatched_packages),
                "package_dirs_bytes" => json!(self.package_dirs_bytes),
                "title_changed" => json!(self.title_changed),
                "launcher_exe_path" => match &self.launcher_exe_path {
                    Some(path) => json!(path),
                    None => Value::Null,
                },
                "delete_foreign_packages" => {
                    self.deleted_calls.push(argument.clone());
                    let pkgs: Vec<String> = argument["packages"]
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    let delete_title = argument["delete_title"].as_bool().unwrap_or(false);
                    self.missing_packages = pkgs.clone();
                    if delete_title {
                        self.title_changed = false;
                    }
                    json!({
                        "deleted_packages": pkgs,
                        "deleted_bytes": self.package_dirs_bytes,
                        "deleted_title": delete_title,
                    })
                }
                "foreign_backup_available" => json!(self.foreign_backup_available),
                "restore_foreign_backup" => {
                    if self.restore_backup_count > 0 && self.restore_clears_foreign {
                        self.current = PRISTINE;
                        self.looks_translated = false;
                    }
                    json!(self.restore_backup_count)
                }
                "version" => json!("1.0"),
                "verify_written" => {
                    if self.zero_net_diff {
                        json!({})
                    } else {
                        json!({"1/1.db": "digest"})
                    }
                }
                _ => panic!("unexpected operation {operation}"),
            })
        }
    }

    #[test]
    fn check_reports_foreign_with_backup_availability() {
        let mut host = ForeignHost::new(FOREIGN);
        host.foreign_backup_available = true;
        host.scan_foreign_packages = vec!["1".into(), "2".into()];
        host.package_dirs_bytes = 2048;
        host.title_changed = true;
        host.launcher_exe_path = Some("C:\\Game\\launcher\\Launcher.exe".into());
        let answer = check(&mut host, false).unwrap();
        assert_eq!(answer["state"], FOREIGN);
        assert_eq!(answer["foreign_backup_available"], json!(true));
        assert_eq!(answer["foreign_base"], json!(true));
        assert_eq!(answer["foreign_packages"], json!(["1", "2"]));
        assert_eq!(answer["foreign_packages_bytes"], json!(2048));
        assert_eq!(answer["foreign_title_changed"], json!(true));
        assert_eq!(
            answer["launcher_exe_path"],
            json!("C:\\Game\\launcher\\Launcher.exe")
        );
    }

    #[test]
    fn check_reports_redownload_waiting_when_packages_missing() {
        let mut host = ForeignHost::new(PRISTINE);
        host.missing_packages = vec!["1".into(), "2".into()];
        host.launcher_exe_path = Some("C:\\Game\\launcher\\Launcher.exe".into());
        let answer = check(&mut host, false).unwrap();
        assert_eq!(answer["state"], REDOWNLOAD_WAITING);
        assert_eq!(answer["missing_packages"], json!(["1", "2"]));
        assert_eq!(
            answer["launcher_exe_path"],
            json!("C:\\Game\\launcher\\Launcher.exe")
        );
    }

    #[test]
    fn install_over_foreign_with_backup_restores_pristine_and_clears_foreign_base() {
        let mut host = ForeignHost::new(FOREIGN);
        host.foreign_backup_available = true;
        host.restore_backup_count = 3;
        host.restore_clears_foreign = true;
        let answer = install(&mut host, "id").unwrap();
        assert_eq!(answer["state"], INSTALLED);
        assert_eq!(answer["foreign_base"], json!(false));
        assert_eq!(answer["restored_from_foreign_backup"], json!(true));
        assert_eq!(host.stage_args.last(), Some(&Value::Null));
        assert_eq!(
            host.saved_state.as_ref().unwrap()["foreign_base"],
            json!(false)
        );
    }

    #[test]
    fn install_over_foreign_without_backup_deletes_conflicting_packages_and_waits_for_launcher() {
        let mut host = ForeignHost::new(FOREIGN);
        host.scan_foreign_packages = vec!["1".into(), "2".into()];
        host.package_dirs_bytes = 4096;
        host.title_changed = true;
        host.launcher_exe_path = Some("C:\\Game\\launcher\\Launcher.exe".into());
        let answer = install(&mut host, "id").unwrap();
        assert_eq!(answer["state"], REDOWNLOAD_WAITING);
        assert_eq!(answer["deleted_packages"], json!(["1", "2"]));
        assert_eq!(answer["deleted_bytes"], json!(4096));
        assert_eq!(answer["missing_packages"], json!(["1", "2"]));
        assert_eq!(answer["foreign_packages"], json!(["1", "2"]));
        assert_eq!(answer["foreign_packages_bytes"], json!(4096));
        assert_eq!(answer["foreign_title_changed"], json!(true));
        assert_eq!(
            answer["launcher_exe_path"],
            json!("C:\\Game\\launcher\\Launcher.exe")
        );
        assert_eq!(answer["restored_from_foreign_backup"], json!(false));
        assert_eq!(host.deleted_calls.len(), 1);
        assert_eq!(host.deleted_calls[0]["delete_title"], json!(true));
        assert!(host.saved_state.is_none());
        assert!(host.stage_args.is_empty());
    }

    #[test]
    fn clean_foreign_deletes_conflicting_packages_and_returns_redownload_waiting() {
        let mut host = ForeignHost::new(FOREIGN);
        host.scan_foreign_packages = vec!["1".into(), "2".into()];
        host.package_dirs_bytes = 8192;
        host.title_changed = true;
        host.launcher_exe_path = Some("C:\\Game\\launcher\\Launcher.exe".into());
        let answer = clean_foreign(&mut host).unwrap();
        assert_eq!(answer["state"], REDOWNLOAD_WAITING);
        assert_eq!(answer["deleted_packages"], json!(["1", "2"]));
        assert_eq!(answer["deleted_bytes"], json!(8192));
        assert_eq!(host.deleted_calls[0]["delete_title"], json!(true));
        assert_eq!(answer["missing_packages"], json!(["1", "2"]));
        assert_eq!(host.deleted_calls.len(), 1);
    }

    #[test]
    fn restore_preserves_foreign_base_flag() {
        let mut host = ForeignHost::new(INSTALLED);
        host.state = json!({"language": "id", "version": "1.0", "foreign_base": true, "files": {"1/1.db": "digest"}});
        let answer = restore(&mut host).unwrap();
        assert_eq!(answer["state"], PRISTINE);
        assert_eq!(answer["foreign_base"], json!(true));
    }

    #[test]
    fn restore_partial_update_no_engine_smoke() {
        let mut host = FakeHost {
            state: json!({"language": "en", "version": "1.0", "files": {"1/1.db": "digest"}}),
            receipts: json!([{"files": [{"relative": "1/1.db", "after": "digest"}]}]),
            current: PARTIAL,
            update_mix: true,
            restored_after_update: false,
            calls: Vec::new(),
        };
        let _ = restore(&mut host).unwrap();
        assert!(!host.calls.iter().any(|call| call == "engine"));
    }
}
