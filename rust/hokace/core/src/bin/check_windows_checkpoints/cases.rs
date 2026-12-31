use std::fs;

use hokace_core::{
    apk_preparation::{RecoveryApks, retire_preparation},
    device_transaction::{DeviceTransaction, FinalizationApks},
    game_data_pull::LAYER,
    patch_session::{ApkJournal, Env, Resume, SystemEnv},
    patcher_core::{finish_saved_install, saved_step},
    run_artifacts::{file_identity, read_record, tree_manifest, verify_receipt},
    scan::{PyError, PyErrorDetail},
    windows_checkpoints::{owned_attempt, prune_sessions, reuse_completed},
};
use serde_json::{Value, json};

use super::{
    Result,
    fixture::{Fixture, Host, map, publish, shell},
};

/// What `adb install` prints when the phone refuses, and the error the player reads.
const REFUSALS: [(&str, &str); 2] = [
    (
        "Performing Streamed Install\nadb: failed to install normal.apk: Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]",
        "error_install_blocked",
    ),
    (
        "Performing Streamed Install\nadb: failed to install normal.apk: Failure [INSTALL_FAILED_VERIFICATION_FAILURE]",
        "error_play_protect_blocked",
    ),
];

fn completion(fixture: &Fixture, outcome: &str) -> Result<Value> {
    let record = read_record(&fixture.session.join("completion-receipt.json"))?;
    assert_eq!(record["outcome"], outcome);
    assert_eq!(record["result"], fixture.summary);
    Ok(record)
}

fn installed_normal(fixture: &mut Fixture) -> Result<Value> {
    let stats = fixture.adb.runner.stats()?;
    assert_eq!(stats["debuggable"], false);
    assert_eq!(stats["transfers"], 0);
    Ok(stats)
}

fn retain(fixture: &Fixture) -> Result<()> {
    let identity = fixture.identity()?;
    let (summary, root) = fixture.checkpoint()?.verify_build(&identity)?;
    assert_eq!(summary, fixture.summary);
    assert_eq!(Some(root), fixture.checkpoint()?.build_root());
    Ok(())
}

fn verify_snapshot(fixture: &mut Fixture) -> Result<()> {
    let live = fixture.live()?;
    fixture
        .checkpoint()?
        .verify_snapshot(&fixture.apks, &live)?;
    assert_eq!(fixture.adb.runner.stats()?["transfers"], 0);
    Ok(())
}

fn reuse(fixture: &mut Fixture, identity: &Value, free: u64) -> Result<bool> {
    Ok(reuse_completed(
        &mut fixture.owner,
        &fixture.session,
        identity,
        &fixture.apks,
        free,
    )?)
}

fn finish(fixture: &mut Fixture) -> Result<Value> {
    Ok(finish_saved_install(
        &mut fixture.adb,
        &mut fixture.owner,
        |_| Ok(()),
    )?)
}

fn no_receipt(fixture: &Fixture) {
    assert!(!fixture.session.join("completion-receipt.json").exists());
}

fn restore_planned_normal(fixture: &mut Fixture) -> Result<Value> {
    let journal = ApkJournal::new(&mut fixture.owner, false)?;
    let plan = read_record(&journal.directory.join("access-plan.json"))?;
    RecoveryApks.ensure_normal(
        &mut fixture.owner,
        &mut shell(&mut fixture.adb),
        plan["normal"].as_str().expect("saved normal operation"),
    )?;
    Ok(plan)
}

pub(super) fn exercise(case: &str, f: &mut Fixture) -> Result<()> {
    let mut host = Host::default();
    match case {
        "snapshot_reopen_has_zero_transfer_and_one_build"
        | "summary_only_restarts_build_in_fresh_owned_attempt"
        | "changed_engine_keeps_snapshot_but_rebuilds_stage" => {
            // The reference uses an injected producer. Check the same read-back
            // decision, then supply synthetic output at the owned attempt boundary.
            let mut prior = None;
            if case.starts_with("summary_only") {
                let attempt = owned_attempt(&mut f.owner, &f.session, "build")?;
                let summary = attempt.join("committed/device_patch_summary.json");
                fs::create_dir(summary.parent().unwrap())?;
                publish(&summary, &f.summary)?;
                f.lifecycle("building")?;
                prior = Some(attempt.join("committed"));
            } else if case.starts_with("changed_engine") {
                prior = Some(f.stage("en", &[])?);
                f.producer["components"]["native"]["libcodec.so"]["sha256"] = json!("a".repeat(64));
                f.builds = 0;
            }
            f.reopen()?;
            verify_snapshot(f)?;
            assert!(f.checkpoint()?.verify_build(&f.identity()?).is_err());
            if case == "changed_engine_keeps_snapshot_but_rebuilds_stage" {
                // The changed producer must also prove the regenerated access APK
                // matches the pinned bytes from the original preparation.
                host.apk_progress = Some(0);
                // The worker returns to the verified snapshot before replacing a stale build.
                f.lifecycle("snapshot")?;
            }
            let root = f.stage("en", &[])?;
            assert_eq!(f.builds, 1);
            if let Some(prior) = prior {
                assert_ne!(prior, root);
                assert!(prior.join("device_patch_summary.json").is_file());
            }
            f.continue_work(&mut host)?;
            if let Some(count) = host.apk_progress {
                assert!(count > 0, "the changed producer never verified a fresh APK");
            }
            assert_eq!(host.builds, 0);
            assert_eq!(f.record()["lifecycle"], "finalized");
            let mut expected = tree_manifest(&f.session.join("recovery/packages"), &[])?;
            expected
                .as_object_mut()
                .unwrap()
                .extend(map(&tree_manifest(&root.join("payload"), &[])?).clone());
            assert_eq!(tree_manifest(&f.root.join("phone"), &[])?, expected);
            installed_normal(f)?;
        }
        "completed_fresh_start_skips_restore_build_but_audits_and_restores_normal" => {
            let (prior, _) = f.fresh_repeat()?;
            let baseline = f.adb.runner.stats()?;
            f.builds = 0;
            f.continue_work(&mut host)?;
            assert_eq!(host.builds, 0);
            assert_eq!(f.builds, 0);
            assert_ne!(f.session, prior);
            let final_stats = installed_normal(f)?;
            assert_eq!(
                final_stats["installs"].as_u64().unwrap(),
                baseline["installs"].as_u64().unwrap() + 2
            );
            assert_eq!(final_stats["writes"], baseline["writes"]);
            assert!(
                !f.session.join(LAYER).exists(),
                "pristine input was reconstructed"
            );
            let build = f.checkpoint()?.build_root().expect("adopted cache build");
            let metrics = read_record(
                &build
                    .parent()
                    .unwrap()
                    .join("completion-reuse-metrics.json"),
            )?;
            assert_eq!(metrics["pristine_reconstruction_calls"], 0);
            assert_eq!(metrics["translation_build_calls"], 0);
            completion(f, "verified_complete")?;
        }
        "completed_mutations_decline_without_modifying_old_cache" => {
            let (old, apk_directory) = f.fresh_repeat()?;
            let identity = f.identity()?;
            let marker = old.join("completion-receipt.json");
            let baseline = fs::read(&marker)?;
            let unmodified = read_record(&marker)?;
            for (key, value) in [
                ("outcome", json!("stopped_consistent")),
                ("outcome", json!("recovered_unconfirmed")),
                ("installed_key", json!("0".repeat(64))),
                ("schema", json!(99)),
            ] {
                let mut changed = unmodified.clone();
                changed[key] = value;
                publish(&marker, &changed)?;
                assert!(!reuse(f, &identity, u64::MAX)?, "{key}");
                fs::write(&marker, &baseline)?;
            }
            for (key, value) in [
                ("language", json!("id")),
                ("options", json!({"fit_only":true})),
            ] {
                let mut changed = identity.clone();
                changed["request"][key] = value;
                assert!(!reuse(f, &changed, u64::MAX)?, "{key}");
            }
            let source = apk_directory.join("source.apk");
            let original = fs::read(&source)?;
            fs::write(&source, vec![b'X'; original.len()])?;
            assert!(!reuse(f, &identity, u64::MAX)?);
            fs::write(source, original)?;
            assert_eq!(fs::read(marker)?, baseline);
            assert!(f.checkpoint()?.build_root().is_none());
        }
        "completed_copy_low_space_and_cut_keep_prior_receipt" => {
            let (old, _) = f.fresh_repeat()?;
            let identity = f.identity()?;
            let marker = old.join("completion-receipt.json");
            let baseline = fs::read(&marker)?;
            assert!(!reuse(f, &identity, 0)?);
            assert!(f.checkpoint()?.build_root().is_none());
            // The public Rust API exposes the space budget, but no durable-copy
            // failpoint. Block the owned destination parent before it can commit.
            fs::write(
                f.session.join("build-attempts"),
                b"blocked owned destination",
            )?;
            assert!(reuse(f, &identity, u64::MAX).is_err());
            let build = f
                .checkpoint()?
                .build_root()
                .expect("attempt was already pinned");
            assert!(!build.join("build-receipt.json").exists());
            assert_eq!(fs::read(marker)?, baseline);
        }
        "completed_deletion_declaration_is_a_miss_before_allocation" => {
            let (old, _) = f.fresh_repeat()?;
            let binding = read_record(&old.join("transaction-meta/result-binding.json"))?;
            let root = old.join(binding["root"].as_str().unwrap());
            publish(
                &root.join("deletions.json"),
                &json!({"schema":1,"paths":["1/previous-created.db"]}),
            )?;
            assert!(!reuse(f, &f.identity()?, u64::MAX)?);
            assert!(f.checkpoint()?.build_root().is_none());
        }
        "stop_while_completion_hashing_cannot_publish_success"
        | "stop_queued_during_candidate_receipt_publication_cannot_publish_success" => {
            let root = f.stage("en", &[])?;
            f.apply(&root)?;
            let cut = if case.starts_with("stop_while") { 1 } else { 2 };
            let mut calls = 0;
            let marker = f.session.join("completion-receipt.json");
            finish_saved_install(&mut f.adb, &mut f.owner, |owner| {
                calls += 1;
                if calls == cut {
                    if cut == 2 {
                        assert_eq!(read_record(&marker)?["outcome"], "verified_complete");
                    } else {
                        assert!(!marker.exists());
                    }
                    owner.stop()?;
                }
                Ok(())
            })?;
            assert_eq!(calls, 2);
            assert_eq!(f.record()["lifecycle"], "cancelled");
            completion(f, "stopped_consistent")?;
            installed_normal(f)?;
        }
        "staged_reopen_build_and_transfer_counts_stay_zero" => {
            f.stage("en", &[])?;
            f.reopen()?;
            retain(f)?;
            f.continue_work(&mut host)?;
            assert_eq!(host.builds, 0);
            completion(f, "verified_complete")?;
            installed_normal(f)?;
        }
        "live_game_change_rejects_snapshot_before_apply" => {
            f.stage("en", &[])?;
            fs::write(f.root.join("phone/1/1.info"), br#"{"version":"changed"}"#)?;
            let live = f.live()?;
            assert!(f.checkpoint()?.verify_snapshot(&f.apks, &live).is_err());
            assert!(f.continue_work(&mut host).is_err());
            assert!(host.fresh_snapshot_requested);
            let stats = f.adb.runner.stats()?;
            assert_eq!(stats["writes"], 0);
            assert_eq!(stats["live_bytes"], 0);
            assert_eq!(f.builds, 1);
            assert!(!f.session.join("file-transaction.json").exists());
        }
        "restored_but_unstaged_file_is_in_committed_output" => {
            let pristine = f.session.join(LAYER).join("15/15_0.db");
            fs::write(&pristine, b"restored pristine dropped by new catalog")?;
            let root = f.stage("id", &["15/15_0.db".into()])?;
            let receipt = verify_receipt(&root, None, None, Some("staged"))?;
            let identity = file_identity(&pristine)?;
            assert_eq!(receipt["artifacts"]["payload/15/15_0.db"], identity);
            assert_eq!(
                read_record(&root.join("expected-layer.json"))?["files"]["packages/15/15_0.db"],
                identity
            );
        }
        "incomplete_apply_rolls_back_then_reuses_stage" => {
            let root = f.stage("en", &[])?;
            f.adb.runner.partial(Some(10))?;
            assert!(f.apply(&root).is_err());
            f.adb.runner.partial(None)?;
            f.reopen()?;
            f.continue_work(&mut host)?;
            assert_eq!(host.builds, 0);
            let tx = read_record(&f.session.join("file-transaction.json"))?;
            assert_eq!(tx["cycle"], 1);
            assert_eq!(f.record()["retry"]["files_apply"]["attempts"], 2);
            completion(f, "verified_complete")?;
            installed_normal(f)?;
        }
        "final_install_only_no_build_transfer_or_payload_writes"
        | "realistic_run_as_requires_access_before_normal_callback" => {
            let root = f.stage("en", &[])?;
            f.apply(&root)?;
            let before = f.adb.runner.stats()?;
            let audit = f.adb.runner.audit()?.as_array().unwrap().len();
            f.reopen()?;
            assert_eq!(saved_step(&mut f.adb, &mut f.owner)?, Resume::FinishInstall);
            // Deliberately omit the producer during final-only recovery.
            hokace_core::patcher_core::continue_run(
                &mut f.adb,
                &mut f.owner,
                &f.bundle,
                None,
                &mut host,
            )?;
            assert_eq!(host.builds, 0);
            assert_eq!(installed_normal(f)?["writes"], before["writes"]);
            let events = f.adb.runner.audit()?;
            let events = &events.as_array().unwrap()[audit..];
            let audit = events
                .iter()
                .position(|op| op == "inventory")
                .expect("live audit");
            let install = events
                .iter()
                .position(|op| op == "install:normal")
                .expect("normal install");
            assert!(audit < install, "{events:?}");
            assert!(f.owner.root.join("pristine/delta.bin").is_file());
            assert_eq!(f.record()["lifecycle"], "finalized");
            completion(f, "verified_complete")?;
        }
        "blocked_final_install_names_the_cause_and_continues" => {
            let root = f.stage("en", &[])?;
            f.apply(&root)?;
            // A refusal may already be on record when the run starts, as after a failure cleanup.
            for ((reply, key), prior) in REFUSALS
                .into_iter()
                .zip([0, 1])
                .chain(REFUSALS.into_iter().zip([1, 0]))
            {
                f.reopen()?;
                f.owner.rearm_idempotent()?;
                f.adb.runner.refuse_installs(Some(reply));
                let refused = |error: PyError| {
                    assert!(
                        matches!(
                            error.detail.as_deref(),
                            Some(PyErrorDetail::PatchKey { key: found, .. }) if found == key
                        ),
                        "expected {key} after {prior} refusals, got {error:?}"
                    );
                };
                let before = f.adb.runner.stats()?["installs"].as_u64().unwrap();
                for _ in 0..prior {
                    let mut transport = shell(&mut f.adb);
                    refused(
                        RecoveryApks
                            .ensure_normal(&mut f.owner, &mut transport, "failure_cleanup")
                            .unwrap_err(),
                    );
                }
                refused(f.continue_work(&mut host).unwrap_err());
                assert_eq!(f.adb.runner.stats()?["installs"], before + 2);
                assert_eq!(f.record()["lifecycle"], "attention");
                no_receipt(f);
            }
            // The player accepts the next request.
            f.adb.runner.refuse_installs(None);
            f.reopen()?;
            f.owner.rearm_idempotent()?;
            f.continue_work(&mut host)?;
            assert_eq!(host.builds, 0);
            assert_eq!(f.record()["lifecycle"], "finalized");
            completion(f, "verified_complete")?;
            installed_normal(f)?;
        }
        "corrupt_result_cannot_be_published_as_verified_counts" => {
            let root = f.stage("en", &[])?;
            f.apply(&root)?;
            publish(
                &root.join("device_patch_summary.json"),
                &json!({"packages":[],"counts":{"tables":999}}),
            )?;
            f.reopen()?;
            assert!(f.continue_work(&mut host).is_err());
            no_receipt(f);
        }
        "stop_during_normal_install_blocks_first_finalization" => {
            let root = f.stage("en", &[])?;
            f.apply(&root)?;
            let keep = f.owner.root.join("pristine");
            let mut tx = DeviceTransaction::new(&mut f.owner, shell(&mut f.adb))?;
            let error = tx
                .finalize_with_transport(&keep, |owner, transport| {
                    RecoveryApks.ensure_normal(owner, transport, "fixture_normal")?;
                    owner.stop().map(|_| ())
                })
                .unwrap_err();
            assert_eq!(error.class, "SessionError");
            assert_eq!(tx.record.as_ref().unwrap()["phase"], "payload_verified");
            drop(tx);
            no_receipt(f);
            assert!(!keep.join("delta.bin").exists());
            installed_normal(f)?;
        }
        "stop_after_finalization_intent_is_not_verified_complete" => {
            let root = f.stage("en", &[])?;
            f.apply(&root)?;
            let journal = f.session.join("file-transaction.json");
            let mut tx = read_record(&journal)?;
            tx["phase"] = json!("finalizing");
            publish(&journal, &tx)?;
            f.owner.stop()?;
            finish(f)?;
            assert_eq!(f.record()["lifecycle"], "cancelled");
            completion(f, "stopped_consistent")?;
            installed_normal(f)?;
        }
        "checkpoint_invalidation_never_resets_attempt_budget" => {
            for attempt in 1..=2 {
                assert_eq!(
                    f.owner.begin_attempt("fixture_build", false, false)?,
                    attempt
                );
                f.owner.complete_attempt("fixture_build", true)?;
                f.owner.invalidate_checkpoint("fixture_build", true)?;
            }
            assert_eq!(
                f.owner
                    .begin_attempt("fixture_build", false, false)
                    .unwrap_err()
                    .class,
                "SessionError"
            );
        }
        "cleanup_pins_every_unresolved_reference"
        | "cleanup_keeps_newest_resolved_cache_plus_pending" => {
            let before = tree_manifest(&f.session, &[])?;
            let normal = ApkJournal::new(&mut f.owner, false)?.apk("normal")?;
            if case.starts_with("cleanup_keeps") {
                let mut dirs = Vec::new();
                for moment in ["2026-01-01T00:00:00+00:00", "2026-02-01T00:00:00+00:00"] {
                    let name = SystemEnv.uuid4();
                    let dir = f.owner.root.join("sessions").join(&name);
                    fs::create_dir(&dir)?;
                    publish(
                        &dir.join("session-retention.json"),
                        &json!({
                            "schema":1,"run_id":SystemEnv.uuid4(),"target":f.owner.target,
                            "lifecycle":"cancelled","references":[name],"resolved_at":moment
                        }),
                    )?;
                    fs::write(dir.join("tiny-cache"), b"optional stopped cache")?;
                    dirs.push(dir);
                }
                assert_eq!(prune_sessions(&f.owner, &f.session)?, vec![dirs[0].clone()]);
                assert!(!dirs[0].exists());
                assert!(dirs[1].exists());
            } else {
                assert!(prune_sessions(&f.owner, &f.session)?.is_empty());
            }
            assert_eq!(tree_manifest(&f.session, &[])?, before);
            assert!(normal.is_file());
        }
        "incomplete_normal_preparation_uses_new_child"
        | "changed_preparation_source_refuses_before_retiring_material" => {
            let old = f.preparation_gap(false, false)?;
            let path = old.apk("normal")?;
            fs::write(&path, b"incomplete untrusted signing output")?;
            assert_eq!(
                saved_step(&mut f.adb, &mut f.owner)?,
                Resume::RestartPreparation
            );
            if case.starts_with("changed") {
                f.adb.runner.set_installed(None)?;
                assert!(retire_preparation(&mut f.adb, &mut f.owner).is_err());
                assert_eq!(
                    f.record()["children"]["apk_session"],
                    old.directory.file_name().unwrap().to_str().unwrap()
                );
                assert_eq!(f.adb.runner.stats()?["installs"], 1);
            } else {
                retire_preparation(&mut f.adb, &mut f.owner)?;
                assert!(f.record()["children"].get("apk_session").is_none());
                assert!(
                    map(&f.record()["children"])
                        .values()
                        .any(|id| id == old.directory.file_name().unwrap().to_str().unwrap())
                );
            }
            assert_eq!(fs::read(path)?, b"incomplete untrusted signing output");
            assert_eq!(f.adb.runner.stats()?["uninstalls"], 0);
        }
        "signed_output_before_official_setup_requires_new_consent_route"
        | "stop_before_official_setup_keeps_original_and_cancels" => {
            f.prepare_official_normal()?;
            let original = f.adb.installed_identity()?;
            assert_eq!(saved_step(&mut f.adb, &mut f.owner)?, Resume::ConvertSource);
            if case.starts_with("stop") {
                f.owner.stop()?;
                assert!(f.continue_work(&mut host).is_err());
                assert_eq!(f.record()["lifecycle"], "cancelled");
                assert_eq!(host.consent_requests, 0);
            } else {
                assert!(f.continue_work(&mut host).is_err());
                assert_eq!(host.consent_requests, 1);
                assert!(map(&f.record()["consents"]).is_empty());
            }
            assert_eq!(f.adb.runner.stats()?["uninstalls"], 0);
            assert_eq!(f.adb.installed_identity()?, original);
        }
        "stop_with_unknown_installed_bytes_never_resolves" => {
            f.owner.stop()?;
            f.adb.runner.set_installed(None)?;
            assert!(f.continue_work(&mut host).is_err());
            assert_eq!(f.record()["lifecycle"], "attention");
            assert_eq!(f.record()["stop_requested"], true);
            assert_eq!(f.record()["continuation"], false);
        }
        "safety_access_scope_survives_exhausted_ordinary_cycles" => {
            let first = restore_planned_normal(f)?;
            let mut journal = ApkJournal::new(&mut f.owner, false)?;
            f.ensure_access(&mut journal)?;
            let second = restore_planned_normal(f)?;
            assert_eq!(first["scope"], second["scope"]);
            assert_eq!(first["cycle"], 1);
            assert_eq!(second["cycle"], 2);
            f.owner.stop()?;
            RecoveryApks.ensure_access(&mut f.owner, &mut shell(&mut f.adb), "stop_repair")?;
            let safety = restore_planned_normal(f)?;
            assert_ne!(safety["scope"], second["scope"]);
            assert_eq!(safety["cycle"], 1);
            installed_normal(f)?;
            assert_eq!(f.record()["stop_requested"], true);
            let safety_key = format!("access_cycles_{}", safety["scope"].as_str().unwrap());
            assert_eq!(f.record()["retry"][safety_key]["attempts"], 1);
        }
        "remove_reopen_reuses_stage_and_retires_delta" => {
            let restored = f.remove_snapshot()?;
            let root = f.stage("en", &restored)?;
            assert!(
                verify_receipt(&root, None, None, Some("staged"))?["references"]["delta"].is_null()
            );
            f.reopen()?;
            f.continue_work(&mut host)?;
            assert_eq!(host.builds, 0);
            assert!(!f.owner.root.join("pristine/delta.bin").exists());
            f.assert_pristine_phone()?;
            installed_normal(f)?;
        }
        _ => return Err(format!("Unknown checkpoint case {case}").into()),
    }
    Ok(())
}
