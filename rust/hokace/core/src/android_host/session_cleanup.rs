//! Release the bulk of resolved sessions, a run's retired snapshots, published build scratch,
//! and earlier app builds' engine folders.
//!
//! Port of `SessionCleanup.kt` and `EngineAssets.staleFolders`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::android_stores::{
    FirstSetupJournal, PatchPhase, RetiredSnapshots, RunStore, SessionJournal, StoreError,
    durable_files,
    policy::{is_valid_sha256, safe_path},
};

use super::storage_budget;

const RECEIPT_NAME: &str = "build-receipt.json";
const PRISTINE_BUILD_COPY: &str = "pristine-build-copy";

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn path_matches_any_target(folder_canonical: &Path, targets: &[PathBuf]) -> bool {
    targets
        .iter()
        .any(|t| t == folder_canonical || t.starts_with(folder_canonical))
}

/// Canonical targets of every symbolic link under `roots`, walking links without following them,
/// and skipping canonical paths in `skip`. Returns `None` if any directory cannot be listed so
/// Collect `(link_path, canonical_target)` pairs under `roots`, ignoring broken symlinks.
/// Returns `None` if any directory cannot be inspected so cleanup refuses instead of guessing.
fn collect_link_entries(roots: &[PathBuf]) -> Option<Vec<(PathBuf, PathBuf)>> {
    let mut found = Vec::new();
    fn inspect(path: &Path, found: &mut Vec<(PathBuf, PathBuf)>) -> Option<()> {
        let meta = fs::symlink_metadata(path).ok()?;
        if meta.file_type().is_symlink() {
            if let Ok(canon) = fs::canonicalize(path) {
                found.push((path.to_path_buf(), canon));
            }
            return Some(());
        }
        if meta.is_dir() {
            for entry in fs::read_dir(path).ok()? {
                let entry = entry.ok()?;
                inspect(&entry.path(), found)?;
            }
        }
        Some(())
    }

    for root in roots {
        if !root.exists() && !is_symlink(root) {
            continue;
        }
        inspect(root, &mut found)?;
    }
    Some(found)
}

fn filter_link_targets(entries: &[(PathBuf, PathBuf)], skip: &HashSet<PathBuf>) -> Vec<PathBuf> {
    if skip.is_empty() {
        return entries.iter().map(|(_, target)| target.clone()).collect();
    }
    entries
        .iter()
        .filter(|(source, _)| !skip.iter().any(|skipped| source.starts_with(skipped)))
        .map(|(_, target)| target.clone())
        .collect()
}

/// Canonical targets of symlinks found anywhere under `roots`, ignoring broken symlinks and
/// directories in `skip`. Returns `None` if any directory cannot be inspected so
/// cleanup refuses instead of guessing ownership.
pub fn link_targets(roots: &[PathBuf], skip: &HashSet<PathBuf>) -> Option<Vec<PathBuf>> {
    let mut found = Vec::new();
    fn inspect(path: &Path, skip: &HashSet<PathBuf>, found: &mut Vec<PathBuf>) -> Option<()> {
        let meta = fs::symlink_metadata(path).ok()?;
        if meta.file_type().is_symlink() {
            if let Ok(canon) = fs::canonicalize(path) {
                found.push(canon);
            }
            return Some(());
        }
        if meta.is_dir() {
            if !skip.is_empty() {
                let canon = fs::canonicalize(path).ok()?;
                if skip.contains(&canon) {
                    return Some(());
                }
            }
            for entry in fs::read_dir(path).ok()? {
                let entry = entry.ok()?;
                inspect(&entry.path(), skip, found)?;
            }
        }
        Some(())
    }

    for root in roots {
        if !root.exists() && !is_symlink(root) {
            continue;
        }
        inspect(root, skip, &mut found)?;
    }
    Some(found)
}

/// Earlier app builds' `engine/<digest>` folders that may be deleted on a measured shortage
/// (`EngineAssets.staleFolders`). Returns `None` when `engine_root` is unreadable or not a dir.
pub fn stale_engine_folders(
    engine_root: &Path,
    current: &str,
    keep: &HashSet<String>,
    link_targets: &[PathBuf],
) -> Result<Option<Vec<PathBuf>>, StoreError> {
    if !is_valid_sha256(current) {
        return Err(StoreError::Validation(
            "Invalid engine identity".to_owned(),
        ));
    }
    if !engine_root.exists() && !is_symlink(engine_root) {
        return Ok(Some(Vec::new()));
    }
    if is_symlink(engine_root) || !engine_root.is_dir() {
        return Ok(None);
    }
    let Ok(entries) = fs::read_dir(engine_root) else {
        return Ok(None);
    };
    let mut stale = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            return Ok(None);
        };
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == current || keep.contains(name) || !is_valid_sha256(name) {
            continue;
        }
        if is_symlink(&path) || !path.is_dir() {
            continue;
        }
        let Ok(canon) = fs::canonicalize(&path) else {
            continue;
        };
        if !path_matches_any_target(&canon, link_targets) {
            stale.push(path);
        }
    }
    stale.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    Ok(Some(stale))
}

/// Manages bounded cleanup of resolved sessions, retired snapshots, published scratch, and
/// stale engine folders under the coordinator lock.
pub struct SessionCleanup {
    files_dir: PathBuf,
    sessions_dir: PathBuf,
    work_root: Option<String>,
    adopting_sessions: HashSet<String>,
}

impl SessionCleanup {
    pub fn new(
        files_dir: PathBuf,
        work_root: Option<String>,
        adopting_sessions: HashSet<String>,
    ) -> Self {
        let sessions_dir = files_dir.join("sessions");
        Self {
            files_dir,
            sessions_dir,
            work_root,
            adopting_sessions,
        }
    }

    fn run_store(&self) -> Result<RunStore, StoreError> {
        match &self.work_root {
            Some(wr) => RunStore::with_work_root(&self.files_dir, wr),
            None => RunStore::new(&self.files_dir),
        }
    }

    fn reference_roots(&self) -> Vec<PathBuf> {
        vec![
            self.sessions_dir.clone(),
            self.files_dir.join("preparations"),
            self.files_dir.join("recovery"),
            self.files_dir.join("pristine"),
            self.files_dir.join("first-setups"),
        ]
    }

    /// Coordinator lock held, on a measured shortage only: release resolved sessions,
    /// `journal`'s retired snapshots and published build scratch, and stale engine folders.
    pub fn reclaim_for_shortage(
        &self,
        journal: Option<&mut SessionJournal>,
        current_engine_id: Option<&str>,
        report: &mut dyn FnMut(&str),
    ) {
        let canon_roots: Vec<PathBuf> = self
            .reference_roots()
            .into_iter()
            .map(|root| fs::canonicalize(&root).unwrap_or(root))
            .collect();
        let cached = collect_link_entries(&canon_roots);
        self.release_resolved_sessions_with_links(false, cached.as_deref(), report);
        if let Some(j) = journal {
            self.release_retired_snapshots_with_links(j, cached.as_deref(), report);
            self.release_published_scratch_with_links(j, cached.as_deref(), report);
        }
        if let Some(engine_id) = current_engine_id {
            self.release_stale_engines_with_links(engine_id, cached.as_deref(), report);
        }
    }

    /// Release `journal`'s retired snapshots once consistent (`SessionCleanup.releaseRetiredSnapshots`).
    pub fn release_retired_snapshots(
        &self,
        journal: &mut SessionJournal,
        report: &mut dyn FnMut(&str),
    ) {
        self.release_retired_snapshots_with_links(journal, None, report);
    }

    fn release_retired_snapshots_with_links(
        &self,
        journal: &mut SessionJournal,
        cached_links: Option<&[(PathBuf, PathBuf)]>,
        report: &mut dyn FnMut(&str),
    ) {
        if journal.run_id().is_none() {
            return;
        }
        let candidates = RetiredSnapshots::releasable(&journal.snapshot());
        if candidates.is_empty() {
            return;
        }
        let Ok(base) = fs::canonicalize(&self.files_dir) else {
            return;
        };
        let canonical_snap = fs::canonicalize(journal.directory().join("snapshot")).ok();
        let mut folders = Vec::new();
        for id in candidates {
            let folder = journal
                .directory()
                .join("snapshot-attempts")
                .join(&id)
                .join("retired");
            if !folder.exists() && !is_symlink(&folder) {
                folders.push((id, folder));
                continue;
            }
            if is_symlink(&folder) {
                continue;
            }
            if safe_path(&base, &folder, true).is_err() {
                continue;
            }
            if let (Some(c_snap), Ok(c_folder)) = (&canonical_snap, fs::canonicalize(&folder))
                && &c_folder == c_snap
            {
                continue;
            }
            folders.push((id, folder));
        }
        if folders.is_empty() {
            return;
        }
        let skip: HashSet<PathBuf> = folders
            .iter()
            .filter_map(|(_, f)| fs::canonicalize(f).ok())
            .collect();
        let targets = match cached_links {
            Some(entries) => filter_link_targets(entries, &skip),
            None => match link_targets(&self.reference_roots(), &skip) {
                Some(targets) => targets,
                None => return,
            },
        };
        let mut freed = 0u64;
        for (id, folder) in folders {
            if let Ok(canon) = fs::canonicalize(&folder)
                && path_matches_any_target(&canon, &targets)
            {
                continue;
            }
            let current_releasable = RetiredSnapshots::releasable(&journal.snapshot());
            if !current_releasable.contains(&id) {
                continue;
            }
            let res: Result<u64, StoreError> = (|| {
                let receipt = folder.join(RECEIPT_NAME);
                if receipt.exists() {
                    fs::remove_file(&receipt)?;
                    durable_files::sync_directory(&folder)?;
                }
                let removed = durable_files::delete_tree(&folder)?;
                if let Some(parent) = folder.parent()
                    && parent.is_dir()
                {
                    durable_files::sync_directory(parent)?;
                }
                let updated = RetiredSnapshots::record_released(&journal.snapshot(), &id);
                let mut updates = Map::new();
                updates.insert("retired_released".to_owned(), updated);
                journal.record(&updates)?;
                Ok(removed)
            })();
            match res {
                Ok(n) => freed += n,
                Err(_) => report("Could not remove a replaced snapshot of this run"),
            }
        }
        if freed > 0 {
            report(&format!(
                "Freed {} of a replaced snapshot of this run",
                storage_budget::free_space_label(freed as i64)
            ));
        }
    }

    /// Release `journal`'s published build scratch (`build-attempts/<id>/scratch` where
    /// `result/build-receipt.json` exists).
    pub fn release_published_scratch(
        &self,
        journal: &SessionJournal,
        report: &mut dyn FnMut(&str),
    ) {
        self.release_published_scratch_with_links(journal, None, report);
    }

    fn release_published_scratch_with_links(
        &self,
        journal: &SessionJournal,
        cached_links: Option<&[(PathBuf, PathBuf)]>,
        report: &mut dyn FnMut(&str),
    ) {
        let Ok(base) = fs::canonicalize(&self.files_dir) else {
            return;
        };
        let attempts_dir = journal.directory().join("build-attempts");
        let Ok(entries) = fs::read_dir(&attempts_dir) else {
            return;
        };
        let mut folders = Vec::new();
        for entry in entries.flatten() {
            let attempt = entry.path();
            if is_symlink(&attempt) || !attempt.join("result").join(RECEIPT_NAME).is_file() {
                continue;
            }
            let scratch = attempt.join("scratch");
            if is_symlink(&scratch) || !scratch.is_dir() {
                continue;
            }
            if safe_path(&base, &scratch, true).is_ok() {
                folders.push(scratch);
            }
        }
        if folders.is_empty() {
            return;
        }
        let skip: HashSet<PathBuf> = folders
            .iter()
            .filter_map(|f| fs::canonicalize(f).ok())
            .collect();
        let targets = match cached_links {
            Some(entries) => filter_link_targets(entries, &skip),
            None => match link_targets(&self.reference_roots(), &skip) {
                Some(targets) => targets,
                None => return,
            },
        };
        let mut freed = 0u64;
        for folder in folders {
            if let Ok(canon) = fs::canonicalize(&folder)
                && path_matches_any_target(&canon, &targets)
            {
                continue;
            }
            match durable_files::delete_tree(&folder) {
                Ok(n) => freed += n,
                Err(_) => report("Could not remove finished build work of this run"),
            }
        }
        if freed > 0 {
            report(&format!(
                "Freed {} of finished build work of this run",
                storage_budget::free_space_label(freed as i64)
            ));
        }
    }

    /// Release earlier app builds' `engine/<digest>` folders not referenced by any pending run,
    /// unresolved/pinned session, pending first setup, or live symlink.
    pub fn release_stale_engines(&self, current_engine_id: &str, report: &mut dyn FnMut(&str)) {
        self.release_stale_engines_with_links(current_engine_id, None, report);
    }

    fn release_stale_engines_with_links(
        &self,
        current_engine_id: &str,
        cached_links: Option<&[(PathBuf, PathBuf)]>,
        report: &mut dyn FnMut(&str),
    ) {
        let keep = (|| -> Result<HashSet<String>, StoreError> {
            fn collect_digests(val: &Value, out: &mut HashSet<String>) {
                match val {
                    Value::Object(map) => {
                        for v in map.values() {
                            collect_digests(v, out);
                        }
                    }
                    Value::Array(arr) => {
                        for v in arr {
                            collect_digests(v, out);
                        }
                    }
                    Value::String(s) if is_valid_sha256(s) => {
                        out.insert(s.clone());
                    }
                    _ => {}
                }
            }

            let mut found = HashSet::new();
            let pending = self.run_store()?.pending()?;
            let mut pinned: HashSet<String> = self.adopting_sessions.clone();
            for run in &pending {
                pinned.insert(run.session_id.clone());
                if let Some(id) = &run.input_identity {
                    collect_digests(id, &mut found);
                }
                if let Some(prep) = &run.preparation {
                    collect_digests(prep, &mut found);
                }
            }
            if self.sessions_dir.is_dir() {
                for journal in SessionJournal::history(&self.sessions_dir)? {
                    if (!journal.phase().is_terminal() || pinned.contains(journal.id()))
                        && let Some(eid) =
                            journal.snapshot().get("engine_id").and_then(Value::as_str)
                    {
                        found.insert(eid.to_owned());
                    }
                }
            }
            for setup in FirstSetupJournal::pending(&self.files_dir)? {
                if let Some(eid) = setup.snapshot().get("engine_id").and_then(Value::as_str) {
                    found.insert(eid.to_owned());
                }
            }
            Ok(found)
        })();
        let Ok(keep) = keep else {
            return;
        };
        let targets = match cached_links {
            Some(entries) => entries.iter().map(|(_, target)| target.clone()).collect(),
            None => match link_targets(&self.reference_roots(), &HashSet::new()) {
                Some(targets) => targets,
                None => return,
            },
        };
        let Ok(base) = fs::canonicalize(&self.files_dir) else {
            return;
        };
        let engine_root = base.join("engine");
        let Ok(Some(stale)) = stale_engine_folders(&engine_root, current_engine_id, &keep, &targets)
        else {
            return;
        };
        let mut freed = 0u64;
        for folder in stale {
            match durable_files::delete_tree(&folder) {
                Ok(n) => freed += n,
                Err(_) => report("Could not remove an earlier engine folder"),
            }
        }
        if freed > 0 {
            report(&format!(
                "Freed {} of engine files from earlier app versions",
                storage_budget::free_space_label(freed as i64)
            ));
        }
    }

    /// Release the bulk of one resolved session directory, invalidating receipts first.
    pub fn release_session(&self, directory: &Path) -> Result<u64, StoreError> {
        let base = fs::canonicalize(&self.files_dir)?;
        let mut receipts = vec![
            directory.join("completion-receipt.json"),
            directory.join("snapshot").join(RECEIPT_NAME),
        ];
        if let Ok(attempts) = fs::read_dir(directory.join("build-attempts")) {
            for entry in attempts.flatten() {
                receipts.push(entry.path().join("result").join(RECEIPT_NAME));
            }
        }
        for receipt in receipts {
            if receipt.exists() {
                safe_path(&base, &receipt, false)?;
                fs::remove_file(&receipt)?;
                if let Some(parent) = receipt.parent() {
                    durable_files::sync_directory(parent)?;
                }
            }
        }
        let mut freed = 0u64;
        let mut first_err: Option<StoreError> = None;
        for name in [
            "snapshot.tar",
            "normal.apk",
            "game",
            "work",
            PRISTINE_BUILD_COPY,
            "build-attempts",
            "snapshot-attempts",
            "redownload-plans",
            "access.apk",
        ] {
            match durable_files::delete_tree(&directory.join(name)) {
                Ok(n) => freed += n,
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }
        for (folder, keep) in [
            ("snapshot", "manifest.json"),
            ("out", "device_patch_summary.json"),
        ] {
            let sub = directory.join(folder);
            if let Ok(entries) = fs::read_dir(&sub) {
                for entry in entries.flatten() {
                    if entry.file_name().to_str() != Some(keep) {
                        match durable_files::delete_tree(&entry.path()) {
                            Ok(n) => freed += n,
                            Err(err) => {
                                if first_err.is_none() {
                                    first_err = Some(err);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(err) = first_err {
            return Err(err);
        }
        Ok(freed)
    }

    /// Release resolved sessions, keeping the newest schema-2 session when `keep_newest` is true.
    pub fn release_resolved_sessions(&self, keep_newest: bool, report: &mut dyn FnMut(&str)) {
        self.release_resolved_sessions_with_links(keep_newest, None, report);
    }

    fn release_resolved_sessions_with_links(
        &self,
        keep_newest: bool,
        cached_links: Option<&[(PathBuf, PathBuf)]>,
        report: &mut dyn FnMut(&str),
    ) {
        let Ok(run_store) = self.run_store() else {
            return;
        };
        let Ok(pending) = run_store.pending() else {
            return;
        };
        let mut pinned: HashSet<String> = self.adopting_sessions.clone();
        for run in &pending {
            pinned.insert(run.session_id.clone());
        }
        let mut references = Vec::new();
        let mut resolved = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.sessions_dir) {
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() || is_symlink(&dir) {
                    continue;
                }
                let dir_name = entry.file_name().to_string_lossy().into_owned();
                let Ok(journal) = SessionJournal::load(&dir) else {
                    references.push(dir);
                    continue;
                };
                if !matches!(journal.phase(), PatchPhase::Complete | PatchPhase::Cancelled)
                    || pinned.contains(&dir_name)
                {
                    references.push(dir);
                    continue;
                }
                match journal.run_id() {
                    None => resolved.push(journal),
                    Some(run_id) => match run_store.load(run_id) {
                        Ok(run) if matches!(run.lifecycle.as_str(), "complete" | "stopped") => {
                            resolved.push(journal);
                        }
                        _ => references.push(dir),
                    },
                }
            }
        }
        references.push(self.files_dir.join("preparations"));
        references.push(self.files_dir.join("recovery"));
        references.push(self.files_dir.join("pristine"));
        let targets = match cached_links {
            Some(entries) => {
                let allowed: Vec<PathBuf> = references
                    .iter()
                    .map(|root| fs::canonicalize(root).unwrap_or_else(|_| root.clone()))
                    .collect();
                entries
                    .iter()
                    .filter(|(source, _)| allowed.iter().any(|root| source.starts_with(root)))
                    .map(|(_, target)| target.clone())
                    .collect()
            }
            None => match link_targets(&references, &HashSet::new()) {
                Some(targets) => targets,
                None => return,
            },
        };
        let newest = resolved
            .iter()
            .filter(|j| j.run_id().is_some())
            .max_by_key(|j| {
                j.snapshot()
                    .get("created_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            })
            .map(|j| j.id().to_owned());

        let mut freed = 0u64;
        for candidate in &resolved {
            if pinned.contains(candidate.id()) {
                continue;
            }
            if keep_newest
                && candidate.run_id().is_some()
                && newest.as_deref() == Some(candidate.id())
            {
                continue;
            }
            if let Ok(canon) = fs::canonicalize(candidate.directory())
                && path_matches_any_target(&canon, &targets)
            {
                continue;
            }
            match self.release_session(candidate.directory()) {
                Ok(n) => freed += n,
                Err(_) => report("Could not remove some files of an earlier run"),
            }
        }
        if freed > 0 {
            report(&format!(
                "Freed {} of files left by earlier runs",
                storage_budget::free_space_label(freed as i64)
            ));
        }
    }
}

/// Helper for `ApkPreparation::require_preparation_space`: budgets 4 simultaneous APK copies
/// with one optional shortage reclaim pass (`StorageWaitReclaimTest`).
pub fn require_preparation_space_with<F, R>(
    available_bytes: F,
    apk_bytes: i64,
    reclaim: Option<R>,
) -> Result<Value, super::storage_budget::StorageBudgetError>
where
    F: FnMut() -> i64,
    R: FnOnce(),
{
    let _ = json!({});
    storage_budget::require_available_with(
        available_bytes,
        "APK preparation",
        &[apk_bytes, apk_bytes, apk_bytes, apk_bytes],
        reclaim,
    )
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::android_host::route::{FreeSpaceScope, free_space_scope};
    use crate::android_stores::{Run, ShellProvider, Target};

    use super::*;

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
    fn a_linked_engine_folder_is_never_stale() {
        let root = temp_dir("engine-linked");
        let (now, old) = ("a".repeat(64), root.join("b".repeat(64)));
        fs::create_dir_all(&old).unwrap();
        let link = root.join("f".repeat(64));
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(&old, &link).is_ok();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&old, &link).is_ok();
        if made {
            let stale = stale_engine_folders(&root, &now, &HashSet::new(), &[]).unwrap();
            assert_eq!(stale, Some(vec![old]));
        } else {
            eprintln!("skipped: symbolic links unavailable");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_unreferenced_earlier_digest_folders_are_stale() {
        let now = "a".repeat(64);
        let old = "b".repeat(64);
        let pending = "c".repeat(64);
        let linked = "d".repeat(64);
        let root = temp_dir("engine-reclaim");
        for name in [&now, &old, &pending, &linked, &"notes".to_owned()] {
            let p = root.join(name).join("payload");
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "x").unwrap();
        }
        fs::write(root.join("e".repeat(64)), "a file, not a folder").unwrap();

        let keep: HashSet<String> = [pending.clone()].into_iter().collect();
        let target = fs::canonicalize(root.join(&linked).join("payload")).unwrap();
        let stale = stale_engine_folders(&root, &now, &keep, &[target])
            .unwrap()
            .unwrap();
        let names: Vec<String> = stale
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![old.clone()]);

        let stale_all = stale_engine_folders(&root, &now, &keep, &[])
            .unwrap()
            .unwrap();
        let names_all: Vec<String> = stale_all
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        let mut expected = vec![linked, old];
        expected.sort();
        assert_eq!(names_all, expected);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_engine_folder_releases_nothing_and_unreadable_root_refuses() {
        let now = "a".repeat(64);
        let root = temp_dir("engine-missing");
        assert_eq!(
            stale_engine_folders(&root.join("absent"), &now, &HashSet::new(), &[])
                .unwrap()
                .unwrap(),
            Vec::<PathBuf>::new()
        );
        let file = root.join("engine");
        fs::write(&file, "not a folder").unwrap();
        assert_eq!(
            stale_engine_folders(&file, &now, &HashSet::new(), &[]).unwrap(),
            None
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preparation_reclaims_once_then_remeasures_the_same_budget() {
        let apk = 2_030_000_000_i64;
        let required = storage_budget::required(&[apk, apk, apk, apk]).unwrap();
        let free = Cell::new(required - 1);
        let mut reclaims = 0;
        let budget = require_preparation_space_with(
            || free.get(),
            apk,
            Some(|| {
                reclaims += 1;
                free.set(required);
            }),
        )
        .expect("passes after reclaim");
        assert_eq!(reclaims, 1);
        assert_eq!(budget["phase"], "APK preparation");
        assert_eq!(budget["required_bytes"], required);
    }

    #[test]
    fn preparation_still_waits_when_reclaim_is_not_enough() {
        let apk = 2_030_000_000_i64;
        let free = Cell::new(0_i64);
        let mut reclaims = 0;
        let err = require_preparation_space_with(
            || free.get(),
            apk,
            Some(|| {
                reclaims += 1;
                free.set(1_000);
            }),
        )
        .unwrap_err();
        assert_eq!(reclaims, 1);
        match err {
            super::super::storage_budget::StorageBudgetError::Shortage(s) => {
                assert_eq!(s.phase, "APK preparation");
                assert_eq!(s.available_bytes, 1_000);
            }
            other => panic!("expected shortage, got {other:?}"),
        }
    }

    #[test]
    fn preparation_with_enough_space_never_reclaims() {
        let apk = 2_030_000_000_i64;
        let mut reclaimed = false;
        require_preparation_space_with(
            || i64::MAX,
            apk,
            Some(|| {
                reclaimed = true;
            }),
        )
        .expect("ok");
        assert!(!reclaimed);
    }

    fn sample_run(waiting: Option<&str>, stop_requested: bool) -> Run {
        Run {
            id: "11111111-1111-4111-8111-111111111111".to_owned(),
            action: "translate".to_owned(),
            language: "en".to_owned(),
            provider: ShellProvider::Wireless,
            target: Target {
                device: "device".to_owned(),
                android_user: 0,
                package: crate::android_stores::GAME_PACKAGE.to_owned(),
            },
            session_id: "22222222-2222-4222-8222-222222222222".to_owned(),
            continuation: true,
            stop_requested,
            lifecycle: "authorized".to_owned(),
            preparation: None,
            attempts: Map::new(),
            authorization_key: "a".repeat(64),
            input_identity: None,
            last_operation: None,
            failure: None,
            waiting: waiting.map(ToOwned::to_owned),
            redownload: None,
            source_downloads: None,
            redownloaded_packages: Vec::new(),
        }
    }

    #[test]
    fn free_space_scope_matches_kotlin_rules() {
        assert_eq!(free_space_scope(&[]), FreeSpaceScope::Everything);
        assert_eq!(
            free_space_scope(&[sample_run(Some("storage"), false)]),
            FreeSpaceScope::ShortageReclaim
        );
        for pending in [
            sample_run(None, false),
            sample_run(Some("provider"), false),
            sample_run(Some("explicit_retry"), false),
            sample_run(Some("storage"), true),
        ] {
            assert_eq!(
                free_space_scope(&[pending, sample_run(Some("storage"), false)]),
                FreeSpaceScope::Refused
            );
        }
    }
}
