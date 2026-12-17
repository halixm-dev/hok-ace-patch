//! [`CoordinatorPlatform`] for a phone: the questions only Android can answer come through
//! [`AndroidSystem`], everything about files is done here.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{
    engine::CoordinatorPlatform,
    engine_assets::{AssetSource, EngineAssets, InstalledPatcher},
    saved_apks::SavedApks,
    worker::InstalledPackageMeta,
};
use crate::android_stores::{
    ApkIdentity, GAME_PACKAGE, MAX_APK_BYTES, PreparedPreparation, RootPrepared, StoreError,
    Target, policy::sha256_file,
};

/// What only a running Android app knows. The bridge crate answers it over JNI.
pub trait AndroidSystem: AssetSource {
    /// `Settings.Secure.ANDROID_ID`. Refuses for any Android user but the primary one.
    fn device_id(&self) -> Result<String, StoreError>;
    fn usable_bytes(&self) -> Result<i64, StoreError>;
    /// `YYYY-MM-DDTHH:MM:SS`.
    fn local_time(&self) -> Result<String, StoreError>;
    /// Package, version, signer and debug flag of one APK file, as JSON.
    fn apk_metadata(&self, path: &Path) -> Result<String, StoreError>;
    fn installed_patcher(&self) -> Result<InstalledPatcher, StoreError>;
}

pub struct AndroidPlatform<'a> {
    files_dir: PathBuf,
    system: &'a dyn AndroidSystem,
}

impl<'a> AndroidPlatform<'a> {
    pub fn new(files_dir: PathBuf, system: &'a dyn AndroidSystem) -> Self {
        Self { files_dir, system }
    }

    fn saved(&self) -> Result<SavedApks, StoreError> {
        SavedApks::new(&self.files_dir)
    }

    fn engine_assets(&self) -> Result<EngineAssets<'_>, StoreError> {
        let assets: &dyn AssetSource = self.system;
        EngineAssets::new(&self.files_dir, assets)
    }
}

impl CoordinatorPlatform for AndroidPlatform<'_> {
    fn engine(&self) -> Result<PathBuf, StoreError> {
        self.engine_assets()?.prepare()
    }

    fn producer_identity(&self) -> Option<Value> {
        let installed = self.system.installed_patcher().ok()?;
        self.engine_assets().ok()?.producer_identity(&installed)
    }

    fn local_target(&self) -> Result<Target, StoreError> {
        Ok(Target {
            device: self.system.device_id()?,
            android_user: 0,
            package: GAME_PACKAGE.to_owned(),
        })
    }

    fn read_apk(&self, path: &Path) -> Result<ApkIdentity, StoreError> {
        let before = fs::metadata(path)?;
        if !before.is_file() || !(1..=MAX_APK_BYTES).contains(&before.len()) {
            return Err(StoreError::Validation("Invalid game APK file".to_owned()));
        }
        let sha256 = sha256_file(path)?;
        let mut identity: Value = serde_json::from_str(&self.system.apk_metadata(path)?)
            .map_err(|_| StoreError::Validation("Invalid game APK metadata".to_owned()))?;
        let after = fs::metadata(path)?;
        if after.len() != before.len() || after.modified()? != before.modified()? {
            return Err(StoreError::Integrity(
                "The game APK changed while verifying".to_owned(),
            ));
        }
        if let Some(fields) = identity.as_object_mut() {
            fields.insert("bytes".to_owned(), before.len().into());
            fields.insert("sha256".to_owned(), sha256.into());
        }
        ApkIdentity::from_json(&identity)
    }

    /// An amount Android cannot tell counts as none, so a budget refuses instead of guessing.
    fn usable_bytes(&self) -> i64 {
        self.system.usable_bytes().unwrap_or(0)
    }

    fn local_time(&self) -> Result<String, StoreError> {
        self.system.local_time()
    }

    fn load_prepared(&self, id: &str) -> Result<PreparedPreparation, StoreError> {
        self.saved()?.load(id, |path| self.read_apk(path))
    }

    fn load_root(&self, id: &str) -> Result<RootPrepared, StoreError> {
        self.saved()?.load_root(id, |path| self.read_apk(path))
    }

    fn release_unneeded(
        &self,
        keep: &ApkIdentity,
        in_use: Option<&Path>,
        report: &mut dyn FnMut(&str),
    ) -> Result<(), StoreError> {
        self.saved()?.release_unneeded(keep, in_use, report)
    }

    fn remove_saved(
        &self,
        installed: &ApkIdentity,
        report: &mut dyn FnMut(&str),
    ) -> Result<bool, StoreError> {
        self.saved()?.remove_saved(installed, report)
    }

    fn share_duplicates(&self, report: &mut dyn FnMut(&str)) -> Result<(), StoreError> {
        self.saved()?
            .share_duplicates(|path| self.read_apk(path), report)
    }
}

/// Read `RustWorkerBridge.installedGameMetadata`.
pub fn parse_installed_meta(json: &str) -> Option<InstalledPackageMeta> {
    let value: Value = serde_json::from_str(json).ok()?;
    Some(InstalledPackageMeta {
        package_name: value["package"].as_str()?.to_owned(),
        version_code: value["version_code"].as_i64()?,
        version_name: value["version_name"].as_str()?.to_owned(),
        certificate_sha256: value["certificate_sha256"].as_str()?.to_owned(),
        debuggable: value["debuggable"].as_bool()?,
    })
}

/// Read `RustWorkerBridge.installedPatcher`.
pub fn parse_installed_patcher(json: &str) -> Option<InstalledPatcher> {
    let value: Value = serde_json::from_str(json).ok()?;
    let texts = |name: &str| -> Option<Vec<String>> {
        value[name]
            .as_array()?
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect()
    };
    Some(InstalledPatcher {
        base_apk: value["base"].as_str()?.into(),
        split_apks: texts("splits")?.into_iter().map(PathBuf::from).collect(),
        native_dir: value["native"].as_str()?.into(),
        abis: texts("abis")?,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::android_stores::{GAME_SIGNER_CERTIFICATE_SHA256, boundary_fixtures::temp_dir};

    /// `rewrite` changes the APK while Android reads it.
    struct Phone {
        rewrite: bool,
    }

    impl AssetSource for Phone {
        fn copy(&self, name: &str, _: &mut dyn Write) -> Result<(), StoreError> {
            Err(StoreError::NotFound(name.to_owned()))
        }
    }

    impl AndroidSystem for Phone {
        fn device_id(&self) -> Result<String, StoreError> {
            Ok("phone".to_owned())
        }
        fn usable_bytes(&self) -> Result<i64, StoreError> {
            Err(StoreError::Io("unknown".to_owned()))
        }
        fn local_time(&self) -> Result<String, StoreError> {
            Ok("2026-12-16T10:00:00".to_owned())
        }
        fn apk_metadata(&self, path: &Path) -> Result<String, StoreError> {
            if self.rewrite {
                fs::write(path, "a longer file")?;
            }
            Ok(format!(
                r#"{{"package":"{GAME_PACKAGE}","version_code":5,"version_name":"2.0",
                "certificate_sha256":"{GAME_SIGNER_CERTIFICATE_SHA256}","debuggable":false}}"#
            ))
        }
        fn installed_patcher(&self) -> Result<InstalledPatcher, StoreError> {
            Err(StoreError::Io("unknown".to_owned()))
        }
    }

    #[test]
    fn an_apk_is_measured_here_and_described_by_android() {
        let files = temp_dir("platform-apk");
        let apk = files.join("game.apk");
        fs::write(&apk, "game").unwrap();
        let phone = Phone { rewrite: false };
        let platform = AndroidPlatform::new(files.clone(), &phone);
        let identity = platform.read_apk(&apk).unwrap();
        assert_eq!((identity.bytes, identity.version_code), (4, 5));
        assert_eq!(identity.sha256, sha256_file(&apk).unwrap());
        identity.require_recovery().unwrap();

        let empty = files.join("empty.apk");
        fs::write(&empty, "").unwrap();
        assert!(platform.read_apk(&empty).is_err());

        let phone = Phone { rewrite: true };
        let platform = AndroidPlatform::new(files, &phone);
        let changed = platform.read_apk(&apk).unwrap_err().to_string();
        assert_eq!(changed, "The game APK changed while verifying");
    }

    #[test]
    fn unknown_answers_are_never_guessed() {
        let phone = Phone { rewrite: false };
        let platform = AndroidPlatform::new(temp_dir("platform-unknown"), &phone);
        assert_eq!(platform.usable_bytes(), 0);
        assert_eq!(platform.producer_identity(), None);
        assert!(platform.engine().is_err());
        assert_eq!(platform.local_target().unwrap().device, "phone");
    }

    #[test]
    fn bridge_records_parse_whole_or_not_at_all() {
        let patcher = r#"{"base":"/a/base.apk","splits":["/a/s.apk"],"native":"/a/lib","abis":["arm64-v8a"]}"#;
        assert_eq!(
            parse_installed_patcher(patcher).unwrap().split_apks.len(),
            1
        );
        assert!(parse_installed_patcher(&patcher.replace("\"/a/s.apk\"", "1")).is_none());
        let meta = r#"{"package":"g","version_code":5,"version_name":"","certificate_sha256":"c","debuggable":true}"#;
        assert!(parse_installed_meta(meta).unwrap().debuggable);
        assert!(parse_installed_meta(&meta.replace("true", "null")).is_none());
    }
}
