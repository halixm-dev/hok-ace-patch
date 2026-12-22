//! Native host for the PC transaction engine. DLL access is supplied by the caller.

use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::{
    build_device_patch,
    catalog_supplement::Supplement,
    languages, package_metadata, pyos,
    run::{RunHost, RunPlan, RunScan},
    scan::{self, PyError},
    transaction::{self, MutationLock},
    unity_package_installer::{OfficialPackageBuilder, stage_official_pc},
};

pub struct Engine<'a, L> {
    pub loader: L,
    pub receipts: &'a Path,
    pub supplement: &'a Path,
    pub follow_btree: bool,
    pub log: &'a mut dyn FnMut(&str) -> Result<(), PyError>,
}

/// Each resolved game has its own receipts under the patcher's work directory.
pub fn receipt_root(receipts: &Path, game: &Path) -> PathBuf {
    receipts.join(super::game_id(&pyos::resolve(game).to_string_lossy()))
}

pub fn pending_recovery(receipts: &Path, game: &Path) -> Result<bool, PyError> {
    transaction::pending_recovery(&receipt_root(receipts, game))
}

pub fn recover_pending(receipts: &Path, game: &Path) -> Result<bool, PyError> {
    let game = pyos::resolve(game);
    let root = receipts.join(super::game_id(&game.to_string_lossy()));
    let _lock = MutationLock::acquire(&root)?;
    assert_game_stopped()?;
    transaction::recover_pending(&game, &root).map(|count| count != 0)
}

pub(super) fn assert_game_stopped() -> Result<(), PyError> {
    #[cfg(windows)]
    {
        let names = super::windows_host::running_processes()
            .map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[]))?;
        let running = super::blocking_processes(names);
        if !running.is_empty() {
            let message = format!("Close the game before patching: {}", running.join(", "));
            return Err(PyError::new("RuntimeError", message.clone()).with_detail(
                crate::scan::PyErrorDetail::Refusal(crate::facade::Refusal::GameRunning {
                    processes: running,
                    message,
                }),
            ));
        }
    }
    Ok(())
}

impl<L: package_metadata::Loader + OfficialPackageBuilder> RunHost for Engine<'_, L> {
    type Replacements = PathBuf;

    fn receipt_root(&mut self, game: &Path) -> Result<PathBuf, PyError> {
        // The transaction engine passes the resolved path.
        Ok(self.receipts.join(super::game_id(&game.to_string_lossy())))
    }

    fn preserve_launcher_list(&self) -> bool {
        true
    }

    fn assert_game_stopped(&mut self) -> Result<(), PyError> {
        assert_game_stopped()
    }

    fn scan(
        &mut self,
        game: &Path,
        assets: &Path,
        work: &Path,
        materialize: bool,
    ) -> Result<RunScan<PathBuf>, PyError> {
        let supplement =
            Supplement::load(self.supplement).map_err(|error| PyError::new("ValueError", error))?;
        let catalog = build_device_patch::load_catalog(assets, &supplement)?.catalog;
        let report = scan::scan_with_slots(
            game,
            assets,
            &catalog,
            &catalog.text_view(),
            work,
            materialize,
            self.follow_btree,
        )?;
        let plans: Vec<_> = report
            .plans
            .into_iter()
            .map(|plan| RunPlan {
                package_id: plan.package.package_id,
                package_dir: plan.package.package_dir,
                index_path: plan.package.index_path,
                shard_paths: plan.package.shard_paths,
                replacements: plan.replacements,
            })
            .collect();
        if materialize {
            let folders: Vec<_> = plans.iter().map(|plan| plan.replacements.clone()).collect();
            let mut log_error = None;
            crate::resource_tokens::expand_staged(
                &folders,
                &mut |line| {
                    if log_error.is_none() {
                        log_error = (self.log)(line).err();
                    }
                },
                languages::for_catalog(assets).resource_terms,
            )?;
            if let Some(error) = log_error {
                return Err(error);
            }
        }
        let skipped = report
            .skipped
            .into_iter()
            .map(|skip| match skip.asset {
                Some(asset) => {
                    json!({"package": skip.package, "asset": asset, "reason": skip.reason})
                }
                None => json!({"package": skip.package, "reason": skip.reason}),
            })
            .collect();
        Ok(RunScan {
            plans,
            fingerprints: report.fingerprints,
            counts: report
                .total
                .into_iter()
                .map(|(key, count)| (key.to_owned(), Value::from(count)))
                .chain(
                    (report.foreign_non_cjk > 0).then(|| {
                        (
                            "foreign_non_cjk".to_owned(),
                            Value::from(report.foreign_non_cjk),
                        )
                    }),
                )
                .collect(),
            skipped: Value::Array(skipped),
            foreign_packages: report.foreign_packages,
        })
    }

    fn stage_unity_package(
        &mut self,
        game: &Path,
        replacements: &PathBuf,
        stage: &Path,
        source_package_dir: &Path,
        source_hashes: &IndexMap<String, String>,
    ) -> Result<Value, PyError> {
        stage_official_pc(
            &mut self.loader,
            game,
            replacements,
            stage,
            source_package_dir,
            source_hashes,
        )
    }

    fn query_package_hash(
        &mut self,
        game: &Path,
        package_dir: &Path,
        work: &Path,
    ) -> Result<Value, PyError> {
        package_metadata::query_package_hash_in(&mut self.loader, game, package_dir, work)
            .map(Value::from)
    }

    fn stage_package_hash_metadata_batch(
        &mut self,
        game: &Path,
        package_hashes: &Map<String, Value>,
        output: &Path,
    ) -> Result<Value, PyError> {
        package_metadata::stage_package_hash_metadata_batch(game, package_hashes, output)
    }
}
