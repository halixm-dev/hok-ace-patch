"""The Windows patcher's game APKs: copy the installed one, prepare the normal and access APKs, sign, install.

`ApkPreparation` is an explicit collaborator owned by `patcher_core.Patcher` with declared
dependencies. `patcher_core` re-exports `APP_NAME` and `apk_manifest`.
"""
from __future__ import annotations

import hashlib
import os
import time
import uuid
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from typing import TYPE_CHECKING, Callable

import apk_tools
from adb_device import PACKAGE
from axml_label import set_label
from axml_set_debuggable import is_debuggable, patch as make_debuggable_manifest
from patch_session import ApkJournal, Operation
from run_artifacts import ArtifactError, durable_copy, identity_key, publish_json
from ui_strings import BUNDLE, PatchError, ui_text
from windows_checkpoints import PreparedApks

if TYPE_CHECKING:
    from adb_device import Adb
    from patch_session import OwnedRun
    from patcher_core import Ui

# The name the game is listed under once patched. Writing it is cosmetic, so a manifest this cannot
# be written into is logged and the run continues.
APP_NAME = "Honor of Kings: ACE"
# Seconds between APK build progress events, and between its percentage lines in the log.
PROGRESS_INTERVAL = 0.1
PROGRESS_LOG_INTERVAL = 5


def apk_manifest(apk: Path) -> bytes:
    """The APK's binary AndroidManifest.xml."""
    with zipfile.ZipFile(apk) as archive:
        return archive.read("AndroidManifest.xml")


class ApkPreparation:
    def __init__(
        self,
        ui: Ui,
        *,
        get_remove: Callable[[], bool] = lambda: False,
        log: Callable[[str], None],
        step: Callable[[str, str], None],
        done: Callable[[str, str], None],
        event: Callable[..., None],
        control_boundary: Callable[[], None],
        producer_identity: Callable[[], dict | None],
        access_plan: Callable[[], dict | None],
        recover_first_setup: Callable[[], None],
        finish_setup_update: Callable[[], None],
        get_adb: Callable[[], Adb | None],
        get_run_owner: Callable[[], OwnedRun | None],
        get_apk_journal: Callable[[], ApkJournal | None],
        set_apk_journal: Callable[[ApkJournal | None], None],
        set_normal_apk: Callable[[Path | None], None],
        get_preparation_candidate: Callable[[], ApkJournal | None],
        set_preparation_candidate: Callable[[ApkJournal | None], None],
    ) -> None:
        self.ui = ui
        self._get_remove = get_remove
        self.log = log
        self._step = step
        self._done = done
        self._event = event
        self._control_boundary = control_boundary
        self._producer_identity = producer_identity
        self._access_plan = access_plan
        self._recover_first_setup = recover_first_setup
        self._finish_setup_update = finish_setup_update
        self._get_adb = get_adb
        self._get_run_owner = get_run_owner
        self._get_apk_journal = get_apk_journal
        self._set_apk_journal = set_apk_journal
        self._set_normal_apk = set_normal_apk
        self._get_preparation_candidate = get_preparation_candidate
        self._set_preparation_candidate = set_preparation_candidate
        self.prepared_access: Path | None = None

    def find_installed_apk(self) -> str:
        adb = self._get_adb()
        adb.assert_target()
        output = adb.shell(f"pm path {PACKAGE}", check=False)
        paths = [line[len("package:"):].strip() for line in output.splitlines() if line.startswith("package:")]
        if not paths:
            raise PatchError("error_game_not_installed")
        if len(paths) > 1:
            raise PatchError("error_split_apks")
        return paths[0]

    def manifest_to_install(self, manifest: bytes) -> bytes:
        """The manifest of the APK we install: no debug flag, and the game named in English.

        Only the first is load-bearing (the game dies during startup under a debuggable build) and only
        the second is optional: a manifest the rename cannot read keeps the game's own name rather than
        failing the run, because the translation is what the user is here for. Both are reported, so a
        run that did not rename the app says so.
        """
        if is_debuggable(manifest):
            self.log("The cached APK carries the debug flag; rebuilding it without it.")
            manifest = make_debuggable_manifest(manifest, debuggable=False)
        try:
            named = set_label(manifest, APP_NAME)
        except ValueError as error:
            self.log(f"  leaving the app name as it is: {error}")
            return manifest
        if named != manifest:
            self.log(f"  naming the app {APP_NAME!r}")
        return named

    def prepare_normal_apk(self, remote_path: str) -> None:
        self._step("apk", "copying the APK from the phone (~2 GB)")
        run_owner = self._get_run_owner()
        if run_owner is None:
            raise PatchError("error_run_state", detail="APK preparation requires owned authorization")
        journal = ApkJournal(run_owner, create=True)
        self._set_apk_journal(journal)
        adb = self._get_adb()
        # Every preparation starts from independently observed content. No size/mtime cache.
        source_identity = adb.installed_identity()
        if source_identity is None or source_identity["debuggable"]:
            raise PatchError("error_apk_identity", detail="Recover the saved normal APK before preparation")
        publish_json(journal.directory / "preparation-source.json", {"schema": 1, "run_id": run_owner.run_id,
                 "target": run_owner.target, "source": source_identity})
        source = journal.apk("source")
        if source.exists():
            raise PatchError("error_run_pending", detail=journal.directory)
        candidate = self._get_preparation_candidate()
        self._set_preparation_candidate(None)
        cached_normal = None
        if candidate is not None and candidate.record["apks"].get("source") == source_identity:
            try:
                cached_normal = PreparedApks(run_owner, candidate, self._producer_identity()).verify(
                    "normal", self.manifest_to_install(apk_manifest(candidate.apk("source"))))
            except (ArtifactError, OSError, ValueError):
                pass
        if cached_normal is not None:
            durable_copy(candidate.apk("source"), source)
        else:
            adb.run("pull", remote_path, str(source))
        if (self.local_apk_identity(source) != source_identity
                or adb.installed_identity() != source_identity):
            raise PatchError("error_apk_identity", detail="Source APK changed during preparation")
        cert = (BUNDLE / "key" / "cert.der").read_bytes()
        installed_source_requires_conversion = source_identity["signers"] != [hashlib.sha256(cert).hexdigest()]
        if self._get_remove() and installed_source_requires_conversion:
            raise PatchError("error_official_nothing_to_remove")
        manifest = apk_manifest(source)
        wanted = self.manifest_to_install(manifest)
        normal = journal.apk("normal")
        if cached_normal is not None:
            durable_copy(cached_normal, normal)
        elif not installed_source_requires_conversion and wanted == manifest:
            durable_copy(source, normal)
        else:
            self.build_signed(source, normal, {"AndroidManifest.xml": wanted})
        identity = self.local_apk_identity(normal)
        prepared_normal_is_signed = identity["signers"] == [hashlib.sha256(cert).hexdigest()]
        if (identity["debuggable"] or identity["package"] != source_identity["package"]
                or identity["version"] != source_identity["version"]
                or not prepared_normal_is_signed):
            raise PatchError("error_apk_identity", detail="Prepared normal APK identity mismatch")
        self._set_normal_apk(normal)
        journal.update(apks={"source": source_identity, "normal": identity})
        PreparedApks(run_owner, journal, self._producer_identity()).publish("normal", wanted)
        if not installed_source_requires_conversion:
            self._done("apk", "signature matches")
            return
        self._convert_installed_source(source_identity, identity)

    def _convert_installed_source(self, source_identity: dict, identity: dict) -> None:
        """A signed local normal never proves the phone has converted its signer."""
        journal = self._get_apk_journal()
        run_owner = self._get_run_owner()
        adb = self._get_adb()
        self.verify_prepared("normal")
        if (journal.record["apks"].get("source") != source_identity
                or journal.record["apks"].get("normal") != identity):
            raise PatchError("error_apk_identity", detail="Conversion differs from pinned preparation")

        # The immutable recovery file is verified and pinned BEFORE exact data-loss consent.
        if not self.ui.ask(ui_text("reinstall_required_title"), ui_text("reinstall_required")):
            raise PatchError("error_cancelled")
        consent = str(uuid.uuid4())
        plan = {"source": source_identity, "normal": identity,
                "consequence": "delete_local_game_data_scan_login"}
        approval = {**plan, "id": consent, "approved_at": datetime.now(timezone.utc).isoformat(),
                    "plan_digest": identity_key(plan), "consumed": "approved"}
        run_owner.update(consents={**run_owner.record["consents"], consent: approval})
        setup = {"consent": consent, "source": source_identity, "normal": identity,
                 "consequence": approval["consequence"], "phase": "prepared"}
        journal.update(setup=setup)
        if adb.installed_identity() != source_identity:
            raise PatchError("error_apk_identity", detail="Game changed after setup approval")
        self.verify_prepared("normal")
        run_owner.begin_attempt("uninstall_" + consent, destructive=True)
        run_owner.update(consents={**run_owner.record["consents"], consent: {**approval, "consumed": "uninstall_intent"}})
        journal.update(setup={**setup, "phase": "uninstall_intent"})
        try:
            adb.run("uninstall", PACKAGE, check=False)
        finally:
            # Never dispatch uninstall again, including after an ambiguous transport reply.
            self._recover_first_setup()
        self._finish_setup_update()
        self._done("apk", "reinstalled")

    @staticmethod
    def local_apk_identity(path: Path) -> dict:
        try:
            return apk_tools.apk_identity(path)
        except (OSError, ValueError, KeyError, IndexError, zipfile.BadZipFile) as error:
            raise PatchError("error_apk_identity", detail=error) from error

    def verify_prepared(self, role: str) -> Path:
        journal = self._get_apk_journal()
        if journal is None:
            raise PatchError("error_apk_identity", detail="Missing owned APK journal")
        journal.record = journal.load()
        path = journal.apk(role)
        if self.local_apk_identity(path) != journal.record["apks"].get(role):
            raise PatchError("error_apk_identity", detail=path)
        return path

    def install_prepared(self, role: str, operation: str, *, safety_recovery: bool = False) -> None:
        """Persist before dispatch; audit on both sides of uncertainty and before retries."""
        path = self.verify_prepared(role)
        journal, owner = self._get_apk_journal(), self._get_run_owner()
        adb = self._get_adb()
        access_plan = self._access_plan()
        if role == "normal" and access_plan is not None and operation != "setup_normal":
            operation = access_plan["normal"]
        expected = journal.record["apks"][role]
        key = "apk_" + operation
        installs = journal.record["installs"]
        previous = installs.get(key)
        if previous is not None and previous["expected"] != expected:
            raise PatchError("error_apk_identity", detail="Install intent identity changed")
        observed = adb.installed_identity()
        if observed == expected:
            journal.update(installs={**installs, key: {"role": role, "expected": expected, "outcome": "verified"}})
            owner.complete_observed(key)
            return
        allowed = list(journal.record["apks"].values())
        setup = journal.record["setup"]
        if ((observed is not None and observed not in allowed)
                or observed is None and (setup is None or setup["phase"] != "install_intent" or role != "normal")):
            raise PatchError("error_apk_identity", detail="Installed APK is outside the saved operation")
        if previous is not None and previous["outcome"] == "verified":
            raise PatchError("error_apk_identity", detail="A verified installation was externally replaced")
        operation = Operation(key, safety=role == "normal" or safety_recovery)
        with owner.attempt(operation, failure="install_unconfirmed"):
            journal.update(installs={**installs, key: {"role": role, "expected": expected, "outcome": "intent"}})
            self._event("restoring" if role == "normal" else "working", "install_game_app",
                        detail=ui_text("normal_install_progress") if role == "normal" else ui_text("access_install_progress"))
            try:
                try:
                    adb.install(path)
                except (PatchError, OSError):
                    # An installer reply can be lost after commit. Observe before retrying.
                    if adb.installed_identity() != expected:
                        raise
                if adb.installed_identity() != expected:
                    raise PatchError("error_apk_identity", detail="Installed APK differs from prepared bytes")
                journal.update(installs={**journal.record["installs"], key: {
                    "role": role, "expected": expected, "outcome": "verified"}})
            except (PatchError, OSError) as error:
                owner.update(lifecycle="attention")
                journal.update(installs={**journal.record["installs"], key: {
                    "role": role, "expected": expected, "outcome": "attention"}})
                if role == "normal":
                    raise PatchError("error_normal_recovery", detail=path) from error
                raise PatchError("error_apk_identity", detail=path) from error

    def build_signed(self, source: Path, target: Path, replacements: dict[str, bytes]) -> None:
        from run_artifacts import safe_file
        unsigned = target.with_suffix(".unsigned")
        try:
            safe_file(source)
            safe_file(target.parent, directory=True)
            for output in (target, unsigned):
                try:
                    output.lstat()  # includes dangling symlinks and reparse points
                except FileNotFoundError:
                    continue
                raise PatchError("error_run_state", detail="Signing output already exists; retained for diagnosis")
        except (OSError, ArtifactError) as error:
            raise PatchError("error_run_state", detail=error) from error
        if set(replacements) != {"AndroidManifest.xml"}:
            raise PatchError("error_apk_identity", detail="Only manifest rewriting is permitted")
        next_update = next_log = 0.0

        def progress(done: int, total: int) -> None:
            nonlocal next_update, next_log
            self._control_boundary()
            now = time.monotonic()
            if now >= next_update or done == total:
                self._event("working", "prepare_apk", items_done=done, items_total=total)
                next_update = now + PROGRESS_INTERVAL
            if now >= next_log:
                next_log = now + PROGRESS_LOG_INTERVAL
                self.log(f"  building APK {done * 100 // total}%")

        apk_tools.rewrite_apk(source, unsigned, replacements, progress)
        self.log("  signing APK...")
        apk_tools.sign_v2(unsigned, target, (BUNDLE / "key" / "key.pk8").read_bytes(),
                          (BUNDLE / "key" / "cert.der").read_bytes())
        with target.open("rb+") as signed:
            signed.flush()
            os.fsync(signed.fileno())
        unsigned.unlink()

    def prepare_debuggable_apk(self) -> Path:
        self._step("access", "preparing the temporary access APK")
        normal = self.verify_prepared("normal")
        journal = self._get_apk_journal()
        run_owner = self._get_run_owner()
        target = journal.apk("access")
        if "access" in journal.record["apks"] and self.prepared_access != target:
            try:
                self.prepared_access = PreparedApks(run_owner, journal, self._producer_identity()).verify(
                    "access", make_debuggable_manifest(apk_manifest(normal)))
            except (ArtifactError, OSError, ValueError) as error:
                raise PatchError("error_run_pending", detail=journal.directory) from error
        # Fresh owned preparation; a saved descriptor is always rehashed before use.
        if "access" not in journal.record["apks"]:
            if target.exists():
                raise PatchError("error_run_state", detail="Uncommitted access output retained")
            manifest = make_debuggable_manifest(apk_manifest(normal))
            self.build_signed(normal, target, {"AndroidManifest.xml": manifest})
            identity = self.local_apk_identity(target)
            expected = journal.record["apks"]["normal"]
            if (not identity["debuggable"] or any(identity[k] != expected[k]
                    for k in ("package", "version", "signers"))):
                raise PatchError("error_apk_identity", detail="Access APK identity mismatch")
            journal.update(apks={**journal.record["apks"], "access": identity})
            PreparedApks(run_owner, journal, self._producer_identity()).publish("access", manifest)
            self.prepared_access = target
        self.verify_prepared("access")
        self.ui.set_step("access", "active", "installing the access APK (check the phone for a pop-up)")
        return target
