//! Locked ADB transport for the Windows file transaction.

use std::{collections::BTreeSet, path::Path};

use serde_json::{Map, Value, json};

use crate::{
    device_transaction::{FileTransport, MAX_FILES, path},
    patch_session::{Env, PACKAGE, SystemEnv, is_uuid},
    run_artifacts::{file_identity, relative_path, validate_manifest},
    scan::PyError,
};

const ROOT: &str = "files/QtsVFSCache";
pub const RESERVE_BYTES: u64 = 512 * 1024 * 1024;

/// A bound ADB client. Commands must use its selected serial and propagate failures.
pub trait Adb {
    fn serial(&self) -> &str;
    fn android_user(&self) -> u32;
    fn shell(&mut self, command: &str) -> Result<String, PyError>;
    fn push(&mut self, source: &Path, destination: &str) -> Result<(), PyError>;
}

impl<A: Adb + ?Sized> Adb for &mut A {
    fn serial(&self) -> &str {
        (**self).serial()
    }
    fn android_user(&self) -> u32 {
        (**self).android_user()
    }
    fn shell(&mut self, command: &str) -> Result<String, PyError> {
        (**self).shell(command)
    }
    fn push(&mut self, source: &Path, destination: &str) -> Result<(), PyError> {
        (**self).push(source, destination)
    }
}

pub struct ShellTransport<A> {
    pub adb: A,
    pub reserve_bytes: u64,
}

fn state(message: &str) -> PyError {
    PyError::new("SessionError", format!("error_run_state: {message}"))
}

fn session_id(session: &str) -> Result<(), PyError> {
    if !is_uuid(&json!(session)) {
        let compact = session.replace("urn:", "").replace("uuid:", "");
        let compact = compact.trim_matches(['{', '}']).replace('-', "");
        if compact.len() != 32 {
            return Err(PyError::new(
                "ValueError",
                "badly formed hexadecimal UUID string",
            ));
        }
        return Err(state("Invalid transaction session"));
    }
    Ok(())
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\"'\"'"))
}

fn guards(name: &str) -> Result<String, PyError> {
    path(name)?;
    let mut prefixes = Vec::new();
    let mut prefix = String::new();
    for part in ROOT.split('/').chain(name.split('/')) {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(part);
        prefixes.push(format!("[ ! -L {prefix} ]"));
    }
    Ok(prefixes.join(" && ") + " || exit 1; ")
}

fn matches(path: &str, identity: &Value) -> Result<String, PyError> {
    if identity.is_null() {
        return Ok(format!("[ ! -e {path} ] && [ ! -L {path} ]"));
    }
    validate_manifest(&json!({"file": identity}))?;
    Ok(format!(
        "[ -f {path} ] && [ ! -L {path} ] && [ $(stat -c %s {path}) = {} ] && [ $(sha256sum {path} | cut -d ' ' -f 1) = {} ]",
        identity["size"],
        identity["sha256"].as_str().expect("validated digest"),
    ))
}

fn temporary(session: &str, name: &str) -> Result<String, PyError> {
    path(name)?;
    let (parent, base) = name.rsplit_once('/').expect("validated name");
    Ok(format!("{ROOT}/{parent}/.hok-{session}-{base}.tmp"))
}

fn directory(name: &str) -> Result<(), PyError> {
    relative_path(&json!(name))?;
    if !matches!(name, "packages" | "Watchdog") {
        path(&format!("{name}/placeholder"))?;
    }
    Ok(())
}

pub fn parse_inventory(session: &str, output: &str) -> Result<Value, PyError> {
    let mut files = Map::new();
    let mut directories = BTreeSet::new();
    let temporary = format!(".hok-{session}-");
    for line in output.lines() {
        if let Some(name) = line.strip_prefix("D ") {
            directory(name)?;
            if !directories.insert(name) {
                return Err(state("Duplicate directory"));
            }
        } else {
            let fields: Vec<_> = line.split(' ').collect();
            let ["F", hash, size, name] = fields.as_slice() else {
                return Err(state("Unreadable live manifest"));
            };
            if size.is_empty() || !size.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(state("Unreadable live manifest"));
            }
            let base = name.rsplit('/').next().unwrap_or_default();
            if base.starts_with(&temporary) && base.ends_with(".tmp") {
                continue;
            }
            path(name)?;
            if files.contains_key(*name) {
                return Err(state("Duplicate file"));
            }
            files.insert(
                (*name).into(),
                json!({"sha256": hash, "size": size.parse::<u64>().unwrap_or(u64::MAX)}),
            );
        }
    }
    validate_manifest(&Value::Object(files.clone()))?;
    if files.is_empty() || files.len() > MAX_FILES || directories.len() > MAX_FILES {
        return Err(state("Incomplete live manifest"));
    }
    Ok(json!({"files": files, "directories": directories}))
}

impl<A: Adb> ShellTransport<A> {
    pub fn new(adb: A) -> Self {
        Self {
            adb,
            reserve_bytes: RESERVE_BYTES,
        }
    }

    fn locked(
        &mut self,
        session: &str,
        operation: &str,
        payload: Value,
        body: &str,
    ) -> Result<String, PyError> {
        session_id(session)?;
        let lock = format!("{ROOT}/.hok-ace-patcher.lock");
        let script = format!(
            "[ ! -L files ] && [ ! -L {ROOT} ] && [ ! -L {lock} ] || exit 1; \
             {{ [ ! -e {lock} ] || [ -f {lock} ]; }} || exit 1; \
             exec 9>> {lock} || exit 1; /system/bin/flock -x 9 9>&9 || exit 1; \
             exec /system/bin/sh -c {} 9>&9",
            quote(body),
        );
        let mut marker = json!({"operation": operation, "session": session});
        marker
            .as_object_mut()
            .expect("marker object")
            .extend(payload.as_object().expect("payload object").clone());
        self.adb.shell(&format!(
            "# hok-file-transaction {marker}\nrun-as {PACKAGE} sh -c {}",
            quote(&script)
        ))
    }
}

impl<A: Adb> FileTransport for ShellTransport<A> {
    fn bind_target(&mut self, target: &Value) -> Result<(), PyError> {
        if target["serial"] != self.adb.serial()
            || target["android_user"] != 0
            || self.adb.android_user() != 0
            || target["package"] != PACKAGE
        {
            return Err(PyError::new(
                "SessionError",
                "error_run_target: File transport target differs",
            ));
        }
        Ok(())
    }

    fn inventory(&mut self, session: &str) -> Result<Value, PyError> {
        let body = format!(
            r#"cd {ROOT} || exit 1; for r in packages Watchdog; do [ ! -L $r ] || exit 1; [ ! -e $r ] || [ -d $r ] || exit 1; done; [ -d packages ] || exit 1; set -- packages; [ ! -d Watchdog ] || set -- packages Watchdog; paths=$(find "$@" -print) || exit 1; printf '%s\n' "$paths" | while IFS= read -r p; do [ ! -L "$p" ] || exit 1; if [ -d "$p" ]; then printf 'D %s\n' "$p" || exit 1; elif [ -f "$p" ]; then links=$(stat -c %h "$p") && [ "$links" = 1 ] || exit 1; h=$(sha256sum "$p") && n=$(stat -c %s "$p") || exit 1; printf 'F %s %s %s\n' "${{h%% *}}" "$n" "$p" || exit 1; else exit 1; fi; done"#
        );
        parse_inventory(
            session,
            &self.locked(session, "inventory", json!({}), &body)?,
        )
    }

    fn write(
        &mut self,
        session: &str,
        name: &str,
        source: &Path,
        before: &Value,
        after: &Value,
    ) -> Result<(), PyError> {
        if file_identity(source)? != *after {
            return Err(state("Write source changed"));
        }
        validate_manifest(&json!({"file": after}))?;
        session_id(session)?;
        let guard = guards(name)?;
        let temp = temporary(session, name)?;
        let target = format!("{ROOT}/{name}");
        let parent = target.rsplit_once('/').expect("validated name").0;
        let base = format!("/data/local/tmp/hokace/{session}");
        let upload = format!("{base}/{}.upload", SystemEnv.uuid4());
        let upload_guards = [
            "/data",
            "/data/local",
            "/data/local/tmp",
            "/data/local/tmp/hokace",
            &base,
        ]
        .map(|p| format!("[ ! -L {p} ] && {{ [ ! -e {p} ] || [ -d {p} ]; }}"))
        .join(" && ");
        let before_match = matches(&target, before)?;
        let upload_match = matches(&upload, after)?;
        let temp_match = matches(&temp, after)?;
        let target_match = matches(&target, after)?;
        let kib = (u128::from(after["size"].as_u64().expect("validated size"))
            + u128::from(self.reserve_bytes))
        .div_ceil(1024);
        let marker = json!({"operation": "upload_prepare", "session": session, "upload": upload});
        self.adb.shell(&format!(
            "# hok-file-upload {marker}\n{upload_guards} && [ ! -e {upload} ] && [ ! -L {upload} ] && \
             mkdir -p {base} && chmod 755 /data/local/tmp/hokace {base}"
        ))?;
        self.adb.push(source, &upload)?;
        self.adb.shell(&format!(
            "[ ! -L {upload} ] && [ -f {upload} ] && chmod 644 {upload}"
        ))?;
        let body = format!(
            "{guard}{upload_guards} || exit 1; {upload_match} || exit 1; [ ! -L {temp} ] || exit 1; \
             {before_match} || exit 1; avail=$(df -k {ROOT} | tail -1 | awk '{{print $4}}'); \
             [ \"$avail\" -ge {kib} ] || exit 1; [ ! -e {temp} ] || [ -f {temp} ] || exit 1; \
             mkdir -p {parent} && cp {upload} {temp} && {temp_match} && sync {temp} && \
             {before_match} && mv -f {temp} {target} && sync {parent} && {target_match} || exit 1"
        );
        self.locked(
            session,
            "write",
            json!({"name": name, "before": before, "after": after, "upload": upload}),
            &body,
        )?;
        self.adb.shell(&format!("rm -f {upload}"))?;
        Ok(())
    }

    fn remove(&mut self, session: &str, name: &str, before: &Value) -> Result<(), PyError> {
        let guard = guards(name)?;
        let target = format!("{ROOT}/{name}");
        let parent = target.rsplit_once('/').expect("validated name").0;
        let condition = matches(&target, before)?;
        self.locked(
            session,
            "remove",
            json!({"name": name, "before": before}),
            &format!("{guard}{condition} && rm -f {target} && sync {parent} || exit 1"),
        )?;
        Ok(())
    }

    fn clear_temp(&mut self, session: &str, name: &str) -> Result<(), PyError> {
        let temp = temporary(session, name)?;
        let guard = guards(name)?;
        self.locked(session, "clear_temp", json!({"name": name}),
            &format!("{guard}[ ! -L {temp} ] && {{ [ ! -e {temp} ] || [ -f {temp} ]; }} && rm -f {temp} || exit 1"))?;
        Ok(())
    }

    fn directories(&mut self, session: &str, names: &[Value]) -> Result<(), PyError> {
        for name in names {
            let name = relative_path(name)?;
            directory(name)?;
            let guard = if name == "packages" {
                format!("[ ! -L {ROOT}/packages ] || exit 1; ")
            } else {
                guards(&format!("{name}/placeholder"))?
            };
            self.locked(
                session,
                "directory",
                json!({"name": name}),
                &format!("{guard}mkdir -p {ROOT}/{name} && sync {ROOT}/{name} || exit 1"),
            )?;
        }
        Ok(())
    }
}
