//! Shell provider selection, worker UID access, and Android SharedPreferences migration store.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::run_artifacts;

use super::durable_files;
use super::error::StoreError;
use super::receipts;

const PREFS_RECORD_NAME: &str = "android-preferences.json";
const SHELL_PROVIDER_PREFS: &str = "shell-provider";
const WORKER_STARTER_PREFS: &str = "worker-starter";

/// What starts the patcher's worker with the privileges to reach the game's files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellProvider {
    /// Android 11+ Wireless debugging.
    Wireless,
    /// Shizuku service.
    Shizuku,
    /// Root (`su`) shell.
    Root,
}

impl ShellProvider {
    /// All providers in picker order: Wireless debugging, Shizuku, Root.
    pub const ALL: [Self; 3] = [Self::Wireless, Self::Shizuku, Self::Root];

    /// Persistence key for this provider.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Wireless => "wireless",
            Self::Shizuku => "shizuku",
            Self::Root => "root",
        }
    }

    /// Human-readable English label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Wireless => "Wireless debugging",
            Self::Shizuku => "Shizuku",
            Self::Root => "Root",
        }
    }

    /// Whether this provider is supported on Android API level `sdk`.
    pub const fn available_on(self, sdk: u32) -> bool {
        !matches!(self, Self::Wireless) || sdk >= 30
    }

    /// Resolves a saved provider key for `sdk`, falling back to Wireless (API 30+) or Shizuku.
    pub fn of(saved: Option<&str>, sdk: u32) -> Self {
        if let Some(key) = saved {
            for provider in Self::ALL {
                if provider.key() == key && provider.available_on(sdk) {
                    return provider;
                }
            }
        }
        if Self::Wireless.available_on(sdk) {
            Self::Wireless
        } else {
            Self::Shizuku
        }
    }
}

/// Worker privilege mode, determined by its process UID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerAccess {
    /// ADB / Shizuku shell user (UID 2000).
    Shell,
    /// Root user (UID 0).
    Root,
}

impl WorkerAccess {
    /// UID of Android's `shell` user.
    pub const SHELL_UID: u32 = 2000;
    /// UID of `root`.
    pub const ROOT_UID: u32 = 0;

    /// Maps a running worker's UID to `WorkerAccess`, refusing unsupported UIDs.
    pub fn of_uid(uid: u32) -> Result<Self, StoreError> {
        match uid {
            Self::SHELL_UID => Ok(Self::Shell),
            Self::ROOT_UID => Ok(Self::Root),
            other => Err(StoreError::Validation(format!(
                "The worker runs as uid {other}; only shell (2000) and root (0) are supported"
            ))),
        }
    }
}

/// Parsed subset of an Android `SharedPreferences` `<map>` XML file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SharedPrefsMap {
    /// `<string name="...">...</string>` entries.
    pub strings: BTreeMap<String, String>,
    /// `<boolean name="..." value="true|false" />` entries.
    pub booleans: BTreeMap<String, bool>,
}

fn unescape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        if let Some(semi) = after_amp.find(';') {
            let entity = &after_amp[..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after_amp[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

fn extract_attr(attrs: &str, name: &str) -> Option<String> {
    let mut i = 0;
    let bytes = attrs.as_bytes();
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let key = &attrs[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || (bytes[i] != b'"' && bytes[i] != b'\'') {
            continue;
        }
        let quote = bytes[i];
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let val = &attrs[val_start..i];
        if i < bytes.len() {
            i += 1;
        }
        if key == name {
            return Some(unescape_xml(val));
        }
    }
    None
}

fn split_tag_body(tag_body: &str) -> (&str, &str) {
    let tag_inner = tag_body.strip_suffix('/').unwrap_or(tag_body).trim();
    match tag_inner.find(|c: char| c.is_ascii_whitespace()) {
        Some(pos) => (&tag_inner[..pos], &tag_inner[pos..]),
        None => (tag_inner, ""),
    }
}

fn parse_string_element(
    cursor: &mut &str,
    attrs: &str,
    self_closing: bool,
    map: &mut SharedPrefsMap,
) -> Result<(), StoreError> {
    let key = extract_attr(attrs, "name")
        .ok_or_else(|| StoreError::Validation("SharedPreferences <string> missing name".into()))?;
    if self_closing {
        map.strings.insert(key, String::new());
    } else if let Some(end_tag) = cursor.find("</string>") {
        let rest = *cursor;
        let raw_text = &rest[..end_tag];
        map.strings.insert(key, unescape_xml(raw_text));
        *cursor = &rest[end_tag + "</string>".len()..];
    } else {
        return Err(StoreError::Validation(
            "Unterminated <string> element in SharedPreferences".into(),
        ));
    }
    Ok(())
}

fn parse_boolean_element(
    attrs: &str,
    self_closing: bool,
    cursor: &mut &str,
    map: &mut SharedPrefsMap,
) -> Result<(), StoreError> {
    let key = extract_attr(attrs, "name")
        .ok_or_else(|| StoreError::Validation("SharedPreferences <boolean> missing name".into()))?;
    let val_str = extract_attr(attrs, "value").ok_or_else(|| {
        StoreError::Validation("SharedPreferences <boolean> missing value".into())
    })?;
    let parsed = match val_str.as_str() {
        "true" => true,
        "false" => false,
        _ => {
            return Err(StoreError::Validation(format!(
                "Invalid SharedPreferences boolean value: {val_str}"
            )));
        }
    };
    map.booleans.insert(key, parsed);
    if !self_closing && let Some(end_tag) = cursor.find("</boolean>") {
        let rest = *cursor;
        *cursor = &rest[end_tag + "</boolean>".len()..];
    }
    Ok(())
}

fn parse_shared_prefs_xml(xml: &str) -> Result<SharedPrefsMap, StoreError> {
    let mut map = SharedPrefsMap::default();
    let mut cursor = xml;
    while let Some(lt) = cursor.find('<') {
        cursor = &cursor[lt + 1..];
        if cursor.starts_with('?') {
            if let Some(end) = cursor.find("?>") {
                cursor = &cursor[end + 2..];
                continue;
            }
            return Err(StoreError::Validation(
                "Unterminated XML declaration".into(),
            ));
        }
        if cursor.starts_with("!--") {
            if let Some(end) = cursor.find("-->") {
                cursor = &cursor[end + 3..];
                continue;
            }
            return Err(StoreError::Validation("Unterminated XML comment".into()));
        }
        let Some(gt) = cursor.find('>') else {
            return Err(StoreError::Validation("Unterminated XML tag".into()));
        };
        let tag_body = cursor[..gt].trim();
        cursor = &cursor[gt + 1..];

        if tag_body.starts_with('/') {
            continue;
        }
        let self_closing = tag_body.ends_with('/');
        let (tag_name, attrs) = split_tag_body(tag_body);

        match tag_name {
            "string" => parse_string_element(&mut cursor, attrs, self_closing, &mut map)?,
            "boolean" => parse_boolean_element(attrs, self_closing, &mut cursor, &mut map)?,
            _ => {}
        }
    }
    Ok(map)
}

/// Reads `<shared_prefs_dir>/<name>.xml.bak` if present, otherwise `<shared_prefs_dir>/<name>.xml`,
/// without modifying or deleting any XML file. Returns `Ok(None)` if neither exists.
pub fn read_shared_prefs_map(
    shared_prefs_dir: &Path,
    name: &str,
) -> Result<Option<SharedPrefsMap>, StoreError> {
    let xml_path = shared_prefs_dir.join(format!("{name}.xml"));
    match durable_files::read_committed(&xml_path) {
        Ok(bytes) => {
            let text = std::str::from_utf8(&bytes).map_err(|err| {
                StoreError::Validation(format!("Invalid UTF-8 in {name}.xml: {err}"))
            })?;
            Ok(Some(parse_shared_prefs_xml(text)?))
        }
        Err(StoreError::NotFound(_)) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Rust-owned preferences record persisted at `<files_dir>/android-preferences.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidPreferences {
    /// Schema version (always `1`).
    pub schema: u64,
    /// Whether initial migration from SharedPreferences has been recorded.
    pub migrated_from_shared_prefs: bool,
    /// Saved shell provider key, if any.
    pub provider: Option<String>,
    /// Per-ROM/Shizuku-build flags (`own:...` -> bool) for `ShizukuWorkerStarter`.
    pub worker_starter: BTreeMap<String, bool>,
}

impl AndroidPreferences {
    fn from_json(value: &Value) -> Result<Self, StoreError> {
        let obj = value.as_object().ok_or_else(|| {
            StoreError::Validation("android-preferences.json must be an object".into())
        })?;
        let schema = obj
            .get("schema")
            .and_then(Value::as_u64)
            .filter(|&s| s == 1)
            .ok_or_else(|| StoreError::Validation("Unsupported preferences schema".into()))?;
        let migrated_from_shared_prefs = obj
            .get("migrated_from_shared_prefs")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                StoreError::Validation("Missing migrated_from_shared_prefs flag".into())
            })?;
        let provider = match obj.get("provider") {
            Some(Value::Null) | None => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                return Err(StoreError::Validation(
                    "preferences.provider must be string or null".into(),
                ));
            }
        };
        let starter_obj = obj
            .get("worker_starter")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Validation("Missing worker_starter map".into()))?;
        let mut worker_starter = BTreeMap::new();
        for (k, v) in starter_obj {
            let b = v.as_bool().ok_or_else(|| {
                StoreError::Validation("worker_starter values must be booleans".into())
            })?;
            worker_starter.insert(k.clone(), b);
        }
        Ok(Self {
            schema,
            migrated_from_shared_prefs,
            provider,
            worker_starter,
        })
    }

    fn to_json(&self) -> Value {
        let mut starter = Map::new();
        for (k, &v) in &self.worker_starter {
            starter.insert(k.clone(), Value::Bool(v));
        }
        let mut map = Map::new();
        map.insert("schema".into(), self.schema.into());
        map.insert(
            "migrated_from_shared_prefs".into(),
            Value::Bool(self.migrated_from_shared_prefs),
        );
        map.insert(
            "provider".into(),
            self.provider
                .as_ref()
                .map_or(Value::Null, |p| Value::String(p.clone())),
        );
        map.insert("worker_starter".into(), Value::Object(starter));
        Value::Object(map)
    }
}

/// Durable store for Android UI/worker preferences with one-time migration from `SharedPreferences`.
#[derive(Debug, Clone)]
pub struct AndroidPreferencesStore {
    files_dir: PathBuf,
    shared_prefs_dir: PathBuf,
}

impl AndroidPreferencesStore {
    /// Creates a store rooted at `files_dir` and reading legacy XML from `shared_prefs_dir`.
    pub fn new(files_dir: PathBuf, shared_prefs_dir: PathBuf) -> Self {
        Self {
            files_dir,
            shared_prefs_dir,
        }
    }

    fn record_path(&self) -> PathBuf {
        self.files_dir.join(PREFS_RECORD_NAME)
    }

    fn save(&self, prefs: &AndroidPreferences) -> Result<(), StoreError> {
        durable_files::create_directories(&self.files_dir)?;
        let bytes = receipts::canonical_bytes(&prefs.to_json())?;
        durable_files::write_atomic(&self.record_path(), &bytes)
    }

    /// Loads `<files_dir>/android-preferences.json`, or migrates once from legacy
    /// `shell-provider.xml` and `worker-starter.xml` without modifying those XML files.
    pub fn load_or_migrate(&self) -> Result<AndroidPreferences, StoreError> {
        let path = self.record_path();
        match durable_files::read_committed(&path) {
            Ok(bytes) => {
                let value = run_artifacts::parse_strict_json(&bytes)?;
                return AndroidPreferences::from_json(&value);
            }
            Err(StoreError::NotFound(_)) => {}
            Err(err) => return Err(err),
        }

        let provider = read_shared_prefs_map(&self.shared_prefs_dir, SHELL_PROVIDER_PREFS)?
            .and_then(|map| map.strings.get("provider").cloned());

        let mut worker_starter = BTreeMap::new();
        if let Some(starter_map) =
            read_shared_prefs_map(&self.shared_prefs_dir, WORKER_STARTER_PREFS)?
        {
            for (k, v) in starter_map.booleans {
                if k.starts_with("own:") {
                    worker_starter.insert(k, v);
                }
            }
        }

        let prefs = AndroidPreferences {
            schema: 1,
            migrated_from_shared_prefs: true,
            provider,
            worker_starter,
        };
        self.save(&prefs)?;
        Ok(prefs)
    }

    /// Persists the chosen `ShellProvider`.
    pub fn set_provider(&self, provider: ShellProvider) -> Result<AndroidPreferences, StoreError> {
        let mut prefs = self.load_or_migrate()?;
        prefs.provider = Some(provider.key().to_owned());
        self.save(&prefs)?;
        Ok(prefs)
    }

    /// Returns whether `phone_key` is recorded to use the app's own worker starter.
    pub fn worker_starter_uses_own(&self, phone_key: &str) -> Result<bool, StoreError> {
        let prefs = self.load_or_migrate()?;
        Ok(prefs
            .worker_starter
            .get(phone_key)
            .copied()
            .unwrap_or(false))
    }

    /// Persists whether `phone_key` should use the app's own worker starter.
    pub fn set_worker_starter(
        &self,
        phone_key: &str,
        own: bool,
    ) -> Result<AndroidPreferences, StoreError> {
        let mut prefs = self.load_or_migrate()?;
        prefs.worker_starter.insert(phone_key.to_owned(), own);
        self.save(&prefs)?;
        Ok(prefs)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::android_stores::durable_files::delete_tree;

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn each_provider_reads_back_from_the_key_it_is_saved_under() {
        for provider in ShellProvider::ALL {
            assert_eq!(provider, ShellProvider::of(Some(provider.key()), 30));
        }
        let keys: HashSet<&str> = ShellProvider::ALL.iter().map(|p| p.key()).collect();
        assert_eq!(keys.len(), ShellProvider::ALL.len());
    }

    #[test]
    fn android_11_defaults_to_wireless_debugging() {
        assert_eq!(ShellProvider::Wireless, ShellProvider::of(None, 30));
        assert_eq!(ShellProvider::Wireless, ShellProvider::of(Some("adb"), 30));
    }

    #[test]
    fn android_10_offers_shizuku_and_root_and_defaults_to_shizuku() {
        assert!(!ShellProvider::Wireless.available_on(29));
        assert!(ShellProvider::Shizuku.available_on(29));
        assert!(ShellProvider::Root.available_on(29));
        assert_eq!(ShellProvider::Shizuku, ShellProvider::of(None, 29));
        assert_eq!(
            ShellProvider::Shizuku,
            ShellProvider::of(Some("wireless"), 29)
        );
        assert_eq!(ShellProvider::Root, ShellProvider::of(Some("root"), 29));
    }

    #[test]
    fn the_picker_lists_wireless_debugging_then_shizuku_then_root() {
        assert_eq!(
            ShellProvider::ALL,
            [
                ShellProvider::Wireless,
                ShellProvider::Shizuku,
                ShellProvider::Root
            ]
        );
    }

    #[test]
    fn the_worker_takes_the_shell_path_as_uid_2000_and_the_root_path_as_uid_0() {
        assert_eq!(
            WorkerAccess::Shell,
            WorkerAccess::of_uid(2000).expect("uid 2000")
        );
        assert_eq!(WorkerAccess::Root, WorkerAccess::of_uid(0).expect("uid 0"));
        assert!(WorkerAccess::of_uid(10234).is_err());
        assert!(WorkerAccess::of_uid(1000).is_err());
    }

    #[test]
    fn shared_prefs_migration_reads_once_and_leaves_xml_untouched() {
        let root = temp_dir("prefs-migrate");
        let files_dir = root.join("files");
        let shared_dir = root.join("shared_prefs");
        fs::create_dir_all(&files_dir).expect("mkdir files");
        fs::create_dir_all(&shared_dir).expect("mkdir shared_prefs");

        let provider_xml = r#"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="provider">shizuku</string>
</map>
"#;
        let starter_xml = r#"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <boolean name="own:brand/dev:13:100" value="true" />
    <boolean name="other:ignored" value="true" />
</map>
"#;
        let provider_path = shared_dir.join("shell-provider.xml");
        let starter_path = shared_dir.join("worker-starter.xml");
        fs::write(&provider_path, provider_xml).expect("write provider xml");
        fs::write(&starter_path, starter_xml).expect("write starter xml");

        let store = AndroidPreferencesStore::new(files_dir.clone(), shared_dir.clone());
        let migrated = store.load_or_migrate().expect("migrate");
        assert_eq!(migrated.schema, 1);
        assert!(migrated.migrated_from_shared_prefs);
        assert_eq!(migrated.provider.as_deref(), Some("shizuku"));
        assert!(
            store
                .worker_starter_uses_own("own:brand/dev:13:100")
                .expect("own")
        );
        assert!(
            !store
                .worker_starter_uses_own("other:ignored")
                .expect("ignored")
        );

        // Legacy XML files must remain untouched on disk.
        assert_eq!(fs::read_to_string(&provider_path).expect("p"), provider_xml);
        assert_eq!(fs::read_to_string(&starter_path).expect("s"), starter_xml);

        // Subsequent mutations update android-preferences.json without touching XML.
        let updated = store.set_provider(ShellProvider::Root).expect("set");
        assert_eq!(updated.provider.as_deref(), Some("root"));
        let reloaded = store.load_or_migrate().expect("reload");
        assert_eq!(reloaded.provider.as_deref(), Some("root"));

        let _ = delete_tree(&root);
    }
}
