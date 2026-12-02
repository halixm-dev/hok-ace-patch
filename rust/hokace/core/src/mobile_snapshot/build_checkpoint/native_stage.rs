//! Standalone checkpoint staging. The platform supplies local time for delta metadata.

use std::{path::Path, time::Instant};

use serde_json::{Value, json};

use super::{Host, Request, build, delta_identity, refusal};
use crate::languages;
use crate::mobile_snapshot::{mixed, removal, scratch, translation, verify_snapshot};
use crate::pristine_delta::{self, Delta, RebuildReport};
use crate::pyos::{self, Layout};
use crate::run_artifacts as artifacts;
use crate::scan::{PyError, PyErrorDetail};

type Caused<E> = fn(PyError, PyError) -> E;
pub type MixedMeasurement = (mixed::cache::Stats, u64, u64);

/// Run the real translation or removal and publish its checkpoint without a staging callback.
pub fn build_native<E: From<PyError>>(
    request: &Request<'_>,
    cache: &mixed::cache::Cache,
    now: impl FnMut() -> Result<String, E>,
    caused: Caused<E>,
    measured: &mut Option<MixedMeasurement>,
) -> Result<Value, E> {
    let started = Instant::now();
    build(
        request,
        &mut NativeHost {
            request,
            cache,
            now,
            caused,
            measured,
            started,
        },
    )
}

struct NativeHost<'a, F, E> {
    request: &'a Request<'a>,
    cache: &'a mixed::cache::Cache,
    now: F,
    caused: Caused<E>,
    measured: &'a mut Option<MixedMeasurement>,
    started: Instant,
}

impl<E: From<PyError>, F: FnMut() -> Result<String, E>> Host for NativeHost<'_, F, E> {
    type Error = E;

    fn damaged_delta(&self, error: PyError, cause: PyError) -> E {
        (self.caused)(error, cause)
    }

    fn stage(&mut self, dir: &Path, snapshot: &Value, delta: &Value) -> Result<Value, E> {
        let request = self.request;
        let inputs = &request.inputs;
        let mut stage = Stage {
            inputs: mixed::cache::Inputs {
                engine: Some(inputs.engine),
                session: dir,
                keep: inputs.keep.unwrap_or(dir),
                manifest: Some(snapshot),
            },
            cache: self.cache,
            now: &mut self.now,
            caused: self.caused,
            measured: self.measured,
        };
        if request.remove {
            let keep = inputs
                .keep
                .ok_or_else(|| refusal("Remove requires this patcher's pristine delta"))?;
            return removal::stage(dir, keep, snapshot, &mut stage);
        }
        stage.translate(request, dir, snapshot, delta)
    }

    fn elapsed(&mut self) -> Result<f64, E> {
        Ok(self.started.elapsed().as_secs_f64())
    }
}

struct Stage<'a, F, E> {
    inputs: mixed::cache::Inputs<'a>,
    cache: &'a mixed::cache::Cache,
    now: &'a mut F,
    caused: Caused<E>,
    measured: &'a mut Option<MixedMeasurement>,
}

impl<E: From<PyError>, F: FnMut() -> Result<String, E>> Stage<'_, F, E> {
    fn confirm_mixed(
        &mut self,
        translated: &[String],
        report: &RebuildReport,
    ) -> Result<mixed::Decision, PyError> {
        let (decision, stats) = self.cache.decide(&self.inputs, report, false)?;
        *self.measured = Some((stats, decision.restores, decision.copied_bytes));
        decision.confirm(translated, report)?;
        Ok(decision)
    }

    fn translate(
        &mut self,
        request: &Request<'_>,
        dir: &Path,
        manifest: &Value,
        delta: &Value,
    ) -> Result<Value, E> {
        translation::own(dir)?;
        let (restored, claim) = if let Some(keep) = request.inputs.keep {
            translation::restore(dir, keep, manifest, self.caused, |translated, report| {
                let decision = self.confirm_mixed(translated, report)?;
                Ok((decision.accepted, decision.taken))
            })?
        } else {
            (
                json!({"mode": "first", "rebuilt": [], "pristine": [], "sha256": {}}),
                None,
            )
        };
        translation::prepare(
            dir,
            request.inputs.apk,
            request.apk_sha256,
            manifest,
            &restored,
        )?;
        let language = languages::get(request.language).map_err(|error| refusal(&error))?;
        let catalog = request.inputs.engine.join(language.catalog);
        if !pyos::is_file(&catalog.join("catalog.json.gz"))? {
            return Err(refusal(&format!(
                "The {} catalog is missing from the engine",
                language.name
            ))
            .into());
        }
        let supplement = request.inputs.engine.join("catalog_supplement");
        let snapshot = request.inputs.session.join("snapshot");
        let summary =
            scratch::build(dir, &catalog, &supplement, Some(&snapshot)).or_else(|error| {
                if let Some(keep) = request.inputs.keep
                    && let Some(refused) = record_unreachable(
                        request,
                        dir,
                        keep,
                        manifest,
                        delta,
                        &error,
                        self.caused,
                    )?
                {
                    return Err((self.caused)(refused, error));
                }
                Err(error.into())
            })?;
        if let Some(keep) = request.inputs.keep {
            let made = (self.now)()?;
            return Ok(translation::finish(
                dir,
                keep,
                summary,
                &restored,
                &claim.unwrap_or(Value::Null),
                request.language,
                &made,
            )?);
        }
        scratch::fresh_checkpoint_delta(dir, &summary, request.language)?;
        Ok(summary)
    }
}

impl<E: From<PyError>, F: FnMut() -> Result<String, E>> removal::Host for Stage<'_, F, E> {
    type Error = E;

    fn damaged_delta(&self, error: PyError, cause: PyError) -> E {
        (self.caused)(error, cause)
    }

    fn finish_mixed(
        &mut self,
        translated: &[String],
        report: &RebuildReport,
        delta: &Delta,
    ) -> Result<removal::Restored, E> {
        let decision = self.confirm_mixed(translated, report)?;
        let manifest = self.inputs.manifest.expect("verified removal manifest");
        Ok(removal::Restored::from_mixed(
            manifest, delta, report, decision,
        )?)
    }

    fn now(&mut self) -> Result<String, E> {
        (self.now)()
    }
}

fn record_unreachable<E: From<PyError>>(
    request: &Request<'_>,
    scratch: &Path,
    keep: &Path,
    manifest: &Value,
    delta: &Value,
    error: &PyError,
    caused: Caused<E>,
) -> Result<Option<PyError>, E> {
    let Some(PyErrorDetail::UnreachableSlot { path, .. }) = error.detail.as_deref() else {
        return Ok(None);
    };
    let Some(parent) = path.parent() else {
        return Ok(None);
    };
    let Some(package) = parent.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    let Some((prefix, shard)) = name
        .strip_suffix(".db")
        .and_then(|stem| stem.split_once('_'))
    else {
        return Ok(None);
    };
    if !pyos::is_ascii_decimal(package)
        || (package.len() > 1 && package.starts_with('0'))
        || prefix != package
        || !pyos::is_ascii_decimal(shard)
        || parent != scratch.join("out").join(package)
        || !pyos::resolve(path).starts_with(pyos::resolve(scratch))
        || manifest["files"]
            .get(format!("packages/{package}/{name}"))
            .is_none()
        || delta_identity(Some(keep), caused)? != *delta
        || artifacts::file_identity(request.inputs.apk)?["sha256"] != request.apk_sha256
        || verify_snapshot(&request.inputs.session.join("snapshot"))? != *manifest
    {
        return Ok(None);
    }
    let inputs = mixed::cache::Inputs {
        engine: Some(request.inputs.engine),
        session: request.inputs.session,
        keep,
        manifest: Some(manifest),
    };
    let Some(evidence) = inputs.evidence(&mut 0) else {
        return Ok(None);
    };
    let record = json!({"schema": 1, "evidence": artifacts::identity_key(&evidence)?,
                        "packages": {(package): error.message}});
    pristine_delta::write_atomic(
        &request.inputs.session.join("package-refused.json"),
        pyos::dumps(&record, Layout::Inline).as_bytes(),
    )?;
    Ok(Some(refusal(&format!(
        "A game package could not be patched safely: package {package}. Review Re-download to replace only the affected package files, then let the game finish downloading before continuing. {}",
        error.message
    ))))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::mobile_snapshot::build_checkpoint::Inputs;
    use crate::patch_session::{Env, SystemEnv};
    use crate::qts_relocate;

    #[test]
    fn relocation_marker_requires_a_pinned_source_and_target() {
        let root =
            pyos::resolve(&std::env::temp_dir()).join(format!("hc-marker-{}", SystemEnv.uuid4()));
        let engine = root.join("engine");
        let keep = root.join("keep");
        let session = root.join("session");
        let scratch = session.join("attempt");
        let snapshot = session.join("snapshot");
        let target = scratch.join("out/1/1_0.db");
        let source = snapshot.join("packages/1/1_0.db");
        let apk = root.join("normal.apk");
        for directory in [
            &engine,
            &keep,
            target.parent().unwrap(),
            source.parent().unwrap(),
        ] {
            fs::create_dir_all(directory).unwrap();
        }
        fs::write(&target, b"unreachable shard").unwrap();
        fs::write(&source, b"pristine shard").unwrap();
        fs::write(&apk, b"pinned APK").unwrap();
        let file = artifacts::file_identity(&source).unwrap();
        let manifest = json!({"schema": 1, "bytes": file["size"], "directories": [],
            "files": {"packages/1/1_0.db": {"bytes": file["size"], "sha256": file["sha256"]}},
            "game_info": {"version": "fixture"}});
        fs::write(snapshot.join("manifest.json"), manifest.to_string()).unwrap();
        let sha256 = pyos::sha256_file(&apk).unwrap();
        let request = Request {
            inputs: Inputs {
                engine: &engine,
                session: &session,
                keep: Some(&keep),
                apk: &apk,
                run_id: "",
                identity: &Value::Null,
            },
            apk_sha256: &sha256,
            language: "en",
            remove: false,
        };
        fn caused(error: PyError, _cause: PyError) -> PyError {
            error
        }
        let delta = delta_identity(Some(&keep), caused).unwrap();
        let marker = session.join("package-refused.json");
        let check = |path: &Path| {
            let error = qts_relocate::unreachable(path, 1, 42);
            record_unreachable(&request, &scratch, &keep, &manifest, &delta, &error, caused)
        };
        assert!(check(&scratch.join("out/2/2_0.db")).unwrap().is_none());
        assert!(check(&source).unwrap().is_none());
        assert!(!marker.exists());
        assert!(
            check(&target)
                .unwrap()
                .unwrap()
                .message
                .contains("safely: package 1.")
        );
        let record = artifacts::read_record(&marker).unwrap();
        let evidence = mixed::cache::Inputs {
            engine: Some(&engine),
            session: &session,
            keep: &keep,
            manifest: Some(&manifest),
        }
        .evidence(&mut 0)
        .unwrap();
        assert_eq!(
            record["evidence"],
            artifacts::identity_key(&evidence).unwrap()
        );
        assert_eq!(
            record["packages"]["1"],
            qts_relocate::unreachable(&target, 1, 42).message
        );
        fs::remove_file(&marker).unwrap();
        fs::write(&apk, b"new APK").unwrap();
        assert!(check(&target).unwrap().is_none());
        assert!(!marker.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
