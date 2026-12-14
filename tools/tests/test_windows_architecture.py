"""Tests for Windows patcher architecture: standalone imports, collaborators, headless CLI, and controllers."""
from __future__ import annotations

import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
APP = ROOT / "app"


class StandaloneImportTests(unittest.TestCase):
    def _run_import(self, code: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-c", f"import sys; sys.path.insert(0, {str(APP)!r}); {code}"],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_app_modules_import_standalone_without_patcher_core_order(self) -> None:
        modules = (
            "ui_strings",
            "adb_device",
            "adb_driver",
            "device_transaction",
            "patch_session",
            "pc_edition",
            "windows_checkpoints",
            "pristine_layer",
            "apk_preparation",
            "game_data_pull",
            "translation_payload",
        )
        for name in modules:
            with self.subTest(module=name):
                result = self._run_import(f"import {name}")
                self.assertEqual(result.returncode, 0, msg=result.stderr)

    def test_windows_checkpoints_has_no_circular_import_of_patcher_core(self) -> None:
        result = self._run_import(
            "import sys, windows_checkpoints; assert 'patcher_core' not in sys.modules"
        )
        self.assertEqual(result.returncode, 0, msg=result.stderr)

    def test_shared_package_constant_lives_in_one_place(self) -> None:
        result = self._run_import(
            "import app_paths, adb_device, device_transaction, patch_session, patcher_core; "
            "vals = {app_paths.PACKAGE, adb_device.PACKAGE, device_transaction.PACKAGE, "
            "patch_session.PACKAGE, patcher_core.PACKAGE}; "
            "assert len(vals) == 1, vals"
        )
        self.assertEqual(result.returncode, 0, msg=result.stderr)

    def test_patcher_uses_explicit_collaborators_instead_of_mixins(self) -> None:
        if str(APP) not in sys.path:
            sys.path.insert(0, str(APP))
        import apk_preparation
        import game_data_pull
        import patcher_core
        import pristine_layer
        import translation_payload

        for mixin_cls in (
            pristine_layer.PristineLayer,
            apk_preparation.ApkPreparation,
            game_data_pull.GameDataPull,
            translation_payload.TranslationPayload,
        ):
            self.assertFalse(issubclass(patcher_core.Patcher, mixin_cls))


class CollaboratorDirectTests(unittest.TestCase):
    def test_pristine_layer_runs_directly_with_explicit_dependencies(self) -> None:
        if str(APP) not in sys.path:
            sys.path.insert(0, str(APP))
        import tempfile
        import app_paths  # noqa: F401
        import languages
        from pristine_layer import PristineLayer

        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            session = work / "sessions" / "s1"
            (session / "game" / "WXQ_Data" / "Package" / "builtin" / "1").mkdir(parents=True)
            (session / "game" / "WXQ_Data" / "Package" / "builtin" / "1" / "1.info").write_text('{"version":1}', encoding="utf-8")
            snapshots: list[Path] = []
            logs: list[str] = []
            layer = PristineLayer(
                work,
                work / "pristine",
                languages.get("en"),
                log=logs.append,
                preserve_recovery_snapshot=snapshots.append,
                get_data_version=lambda: "1.0",
            )
            self.assertIsNone(layer.restore_pristine(session))
            self.assertEqual(snapshots, [session])
            self.assertEqual(layer._delta_info()["data_version"], "1.0")

    def test_apk_preparation_and_pull_and_payload_instantiate_directly(self) -> None:
        if str(APP) not in sys.path:
            sys.path.insert(0, str(APP))
        from types import SimpleNamespace
        import app_paths  # noqa: F401
        import languages
        from apk_preparation import ApkPreparation
        from game_data_pull import GameDataPull
        from translation_payload import TranslationPayload

        ui = SimpleNamespace(log=lambda _m: None, set_step=lambda *_a: None, ask=lambda *_a: True)
        work = Path("unused-work")
        apks = ApkPreparation(
            ui,
            log=ui.log,
            step=lambda *_a: None,
            done=lambda *_a: None,
            event=lambda *_a, **_kw: None,
            control_boundary=lambda: None,
            producer_identity=lambda: None,
            access_plan=lambda: None,
            recover_first_setup=lambda: None,
            finish_setup_update=lambda: None,
            get_adb=lambda: SimpleNamespace(assert_target=lambda: None, shell=lambda *_a, **_kw: "package:/data/app/base.apk\n"),
            get_run_owner=lambda: None,
            get_apk_journal=lambda: None,
            set_apk_journal=lambda _j: None,
            set_normal_apk=lambda _p: None,
            get_preparation_candidate=lambda: None,
            set_preparation_candidate=lambda _c: None,
        )
        self.assertEqual(apks.find_installed_apk(), "/data/app/base.apk")

        pull = GameDataPull(
            work,
            ui,
            log=ui.log,
            step=lambda *_a: None,
            done=lambda *_a: None,
            event=lambda *_a, **_kw: None,
            producer_identity=lambda: None,
            preserve_recovery_snapshot=lambda _s: None,
            get_adb=lambda: None,
            get_run_owner=lambda: None,
            get_apk_journal=lambda: None,
            set_data_version=lambda _v: None,
        )
        self.assertIs(pull.ui, ui)

        payload = TranslationPayload(
            work,
            work / "pristine",
            languages.get("en"),
            log=ui.log,
            step=lambda *_a: None,
            done=lambda *_a: None,
            event=lambda *_a, **_kw: None,
            control_boundary=lambda: None,
            get_run_owner=lambda: None,
            get_normal_apk=lambda: None,
            get_transaction=lambda: None,
            set_file_transaction=lambda _tx: None,
            read_delta=lambda _n: None,
            delta_info=lambda: {},
        )
        self.assertIsNone(payload.active_build)


class HeadlessCliDispatchTests(unittest.TestCase):
    def _run_hok_patcher(self, code: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-c", f"import sys\nsys.path.insert(0, {str(APP)!r})\n{code}"],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_headless_pc_job_dispatches_without_tk_pil_or_adb(self) -> None:
        code = (
            "import sys, types\n"
            "from unittest.mock import patch\n"
            "import hok_patcher\n"
            "fake_pc = types.SimpleNamespace(job=lambda *a: 42)\n"
            "with patch.dict(sys.modules, {'pc_edition': fake_pc}):\n"
            "    rc = hok_patcher.main(['--pc-job', 'status', 'g', 'w', 'a.json', 'en'])\n"
            "assert rc == 42, rc\n"
            "for mod in ('tkinter', 'customtkinter', 'PIL', 'adb_device', 'patcher_core'):\n"
            "    assert mod not in sys.modules, f'{mod} was imported'\n"
        )
        result = self._run_hok_patcher(code)
        self.assertEqual(result.returncode, 0, msg=result.stderr)


    def test_headless_pc_selftest_dispatches_without_tk_pil_or_adb(self) -> None:
        code = (
            "import sys, types\n"
            "from pathlib import Path\n"
            "from unittest.mock import patch\n"
            "import hok_patcher\n"
            "seen = []\n"
            "fake_pc = types.SimpleNamespace(selftest=lambda g, o, c: seen.append((g, o, c)))\n"
            "with patch.dict(sys.modules, {'pc_edition': fake_pc}):\n"
            "    rc = hok_patcher.main(['--pc-selftest', 'g', 'o'])\n"
            "assert rc == 0, rc\n"
            "assert seen == [(Path('g'), Path('o'), frozenset())], seen\n"
            "for mod in ('tkinter', 'customtkinter', 'PIL', 'adb_device', 'patcher_core'):\n"
            "    assert mod not in sys.modules, f'{mod} was imported'\n"
        )
        result = self._run_hok_patcher(code)
        self.assertEqual(result.returncode, 0, msg=result.stderr)


    def test_headless_selftest_dispatches_without_tk_pil_or_adb(self) -> None:
        code = (
            "import sys, tempfile\n"
            "from pathlib import Path\n"
            "from unittest.mock import patch\n"
            "import hok_patcher, patcher_cli\n"
            "with tempfile.TemporaryDirectory() as tmp:\n"
            "    out = Path(tmp) / 'out'\n"
            "    out.mkdir()\n"
            "    with patch.object(patcher_cli, 'selftest') as mock_st:\n"
            "        rc = hok_patcher.main(['--selftest', 'game', str(out), 'id'])\n"
            "    assert rc == 0 and mock_st.called\n"
            "for mod in ('tkinter', 'customtkinter', 'PIL', 'adb_device', 'patcher_core'):\n"
            "    assert mod not in sys.modules, f'{mod} was imported'\n"
        )
        result = self._run_hok_patcher(code)
        self.assertEqual(result.returncode, 0, msg=result.stderr)


    def test_headless_smoketest_dispatches_before_tk_pil_or_adb(self) -> None:
        code = (
            "import sys\n"
            "from pathlib import Path\n"
            "from unittest.mock import patch\n"
            "import hok_patcher, patcher_cli\n"
            "with patch.object(patcher_cli, 'smoketest') as mock_sm:\n"
            "    rc = hok_patcher.main(['--smoketest', 'out'])\n"
            "assert rc == 0 and mock_sm.call_args[0][0] == Path('out')\n"
            "for mod in ('tkinter', 'customtkinter', 'PIL', 'adb_device', 'patcher_core'):\n"
            "    assert mod not in sys.modules, f'{mod} was imported'\n"
        )
        result = self._run_hok_patcher(code)
        self.assertEqual(result.returncode, 0, msg=result.stderr)


class HeadlessControllerTests(unittest.TestCase):
    def setUp(self) -> None:
        if str(APP) not in sys.path:
            sys.path.insert(0, str(APP))

    def test_pc_controller_follow_up_policy_and_error_precedence(self) -> None:
        import app_paths  # noqa: F401
        from patcher_controllers import PcJobController
        from ui_strings import PatchError

        ctrl = PcJobController()
        logs: list[str] = []
        # Install succeeds -> requests follow-up status check.
        next_action = ctrl.apply_job_result("install", {}, None, 12.0, on_log=logs.append)
        self.assertEqual(next_action, "status")
        self.assertEqual(ctrl.result, ("added", 12.0))

        # Follow-up status succeeds -> updates state/language/version/recoverable.
        follow = ctrl.apply_job_result(
            "status",
            {"state": "installed", "language": "en", "version": "1.0", "recoverable": True},
            None,
            1.0,
            on_log=logs.append,
        )
        self.assertIsNone(follow)
        self.assertEqual(ctrl.state, "installed")
        self.assertEqual(ctrl.language, "en")
        self.assertTrue(ctrl.recoverable)

        # Install fails with non-PC_NO_FOLLOW_UP error -> requests follow-up status,
        # and a failing follow-up status preserves the original install error.
        ctrl.follow_up = False
        orig_err = PatchError("pc_engine_failed", detail="boom")
        self.assertEqual(ctrl.apply_job_result("install", {}, orig_err, 3.0, on_log=logs.append), "status")
        ctrl.follow_up = True
        ctrl.apply_job_result("status", {}, PatchError("pc_engine_failed", detail="status-err"), 1.0, on_log=logs.append)
        self.assertIs(ctrl.error, orig_err)

        # Install fails with PC_NO_FOLLOW_UP error -> no follow-up check.
        ctrl.follow_up = False
        no_follow_err = PatchError("pc_close_game")
        self.assertIsNone(ctrl.apply_job_result("install", {}, no_follow_err, 1.0, on_log=logs.append))

    def test_pc_controller_watch_job_tails_log_and_reports_done(self) -> None:
        import tempfile
        import app_paths  # noqa: F401
        from patcher_controllers import PcJobController

        class FakeChild:
            def __init__(self, log_path: Path) -> None:
                self._polls = 0
                self._log_path = log_path

            def poll(self):
                self._polls += 1
                if self._polls == 1:
                    self._log_path.write_text("first line\npartial", encoding="utf-8")
                    return None
                self._log_path.write_text("first line\npartial done\n", encoding="utf-8")
                return 0

        with tempfile.TemporaryDirectory() as tmp:
            answer = Path(tmp) / "status.json"
            log_path = answer.with_suffix(".json.log")
            logs: list[str] = []
            clocks: list[tuple[float, str]] = []
            done: list[tuple[dict, object]] = []
            ticks = iter([10.0, 10.5])

            PcJobController.watch_job(
                "status",
                Path("game"),
                Path(tmp),
                answer,
                "en",
                start_job=lambda *_a: FakeChild(log_path),
                read_answer=lambda _p, exit_code: {"state": "not_installed", "rc": exit_code},
                on_log=logs.append,
                on_clock=lambda ts, line: clocks.append((ts, line)),
                on_done=lambda res, err: done.append((res, err)),
                sleep=lambda _s: None,
                monotonic=lambda: next(ticks, 11.0),
            )
            self.assertEqual(logs, ["  first line", "  partial done"])
            self.assertEqual(clocks, [(10.0, "first line"), (10.5, "partial done")])
            self.assertEqual(done, [({"state": "not_installed", "rc": 0}, None)])

    def test_pc_view_projection_without_tk_stubs(self) -> None:
        import app_paths  # noqa: F401
        from patcher_controllers import PcWorkspaceState, project_pc_view
        from ui_strings import ui_text

        view = project_pc_view(
            PcWorkspaceState(
                game=Path("C:/Games/WXQ"),
                state="installed",
                language="id",
                version="1.0",
            ),
            language="en",
            blocker="",
            app_version="1.0",
        )
        self.assertEqual(view.state_tone, "success")
        self.assertTrue(view.install_enabled)
        self.assertTrue(view.remove_enabled)
        self.assertTrue(view.check_enabled)
        self.assertIn("English", view.detail)
        self.assertEqual(view.install_text, ui_text("pc_switch"))

        partly = project_pc_view(
            PcWorkspaceState(game=Path("C:/Games/WXQ"), state="partly", recoverable=True),
            language="en",
            blocker="",
            app_version="1.0",
        )
        self.assertEqual(partly.state_tone, "warning")
        self.assertTrue(partly.install_enabled)
        self.assertEqual(partly.install_text, ui_text("pc_resume"))

        foreign = project_pc_view(
            PcWorkspaceState(game=Path("C:/Games/WXQ"), state="foreign"),
            language="en",
            blocker="",
            app_version="1.0",
        )
        self.assertEqual(foreign.state_tone, "warning")
        self.assertFalse(foreign.install_enabled)

    def test_usb_controller_and_view_projection_without_tk_stubs(self) -> None:
        from types import SimpleNamespace
        import app_paths  # noqa: F401
        from patcher_controllers import UsbJobController, project_usb_view, recovery_action
        from ui_strings import PatchError, ui_text

        fake_patcher = SimpleNamespace(
            run=lambda: {"packages": [{"stage_report": {"text_tables": 3}}]},
            outcome={"state": "verified_complete"},
            remove=False,
        )
        kind, value = UsbJobController.execute_run(
            fake_patcher,
            count_translated=lambda _s: (3, 2),
            count_untranslated_text=lambda _s: 1,
            count_untranslated_graphics=lambda _s: 0,
            nothing_to_recover="nothing_to_recover",
        )
        self.assertEqual((kind, value), ("added", (3, 2, 1, 0)))

        cancelled_patcher = SimpleNamespace(
            run=lambda: (_ for _ in ()).throw(PatchError("error_cancelled")),
            outcome={"state": "cancelled"},
            remove=False,
        )
        ckind, cerr = UsbJobController.execute_run(
            cancelled_patcher,
            count_translated=lambda _s: (0, 0),
            count_untranslated_text=lambda _s: 0,
            count_untranslated_graphics=lambda _s: 0,
            nothing_to_recover="nothing_to_recover",
        )
        self.assertEqual(ckind, "cancelled")
        self.assertIsInstance(cerr, PatchError)

        label, _ = recovery_action(
            [{"kind": "authorized", "record": {"stop_requested": False}}],
            pending_stop=False,
            next_action="restore_normal",
        )
        self.assertEqual(label, ui_text("restore_game_app"))

        usb_view = project_usb_view(
            busy=False,
            closing=False,
            stopping=False,
            stop_saved=False,
            run_state={},
            result=("added", (3, 2, 1, 0)),
            pending_work=False,
            pending_runs=[],
            pending_stop=False,
            next_action=None,
            connected=True,
            blocker="",
            usb_status=True,
            driver_busy=False,
        )
        self.assertEqual(usb_view.tone_key, "success")
        self.assertEqual(len(usb_view.items), 4)
        self.assertEqual(usb_view.button_text, ui_text("run_again"))
        self.assertFalse(usb_view.show_discard_missing)

        from ui_strings import PatchError
        missing_view = project_usb_view(
            busy=False,
            closing=False,
            stopping=False,
            stop_saved=False,
            run_state={},
            result=("failed", PatchError("error_run_missing", detail="D:\\missing")),
            pending_work=True,
            pending_runs=[],
            pending_stop=False,
            next_action=None,
            connected=False,
            blocker="",
            usb_status=None,
            driver_busy=False,
        )
        self.assertTrue(missing_view.show_discard_missing)

        for err_key in ("error_run_state", "error_run_busy"):
            other_err = project_usb_view(
                busy=False, closing=False, stopping=False, stop_saved=False, run_state={},
                result=("failed", PatchError(err_key, detail="x")), pending_work=True, pending_runs=[],
                pending_stop=False, next_action=None, connected=False, blocker="", usb_status=None,
                driver_busy=False,
            )
            self.assertFalse(other_err.show_discard_missing)

        busy_missing = project_usb_view(
            busy=True, closing=False, stopping=False, stop_saved=False, run_state={},
            result=("failed", PatchError("error_run_missing", detail="D:\\missing")), pending_work=True,
            pending_runs=[], pending_stop=False, next_action=None, connected=False, blocker="",
            usb_status=None, driver_busy=False,
        )
        self.assertFalse(busy_missing.show_discard_missing)

        no_pending = project_usb_view(
            busy=False, closing=False, stopping=False, stop_saved=False, run_state={},
            result=("failed", PatchError("error_run_missing", detail="D:\\missing")), pending_work=False,
            pending_runs=[], pending_stop=False, next_action=None, connected=False, blocker="",
            usb_status=None, driver_busy=False,
        )
        self.assertFalse(no_pending.show_discard_missing)


if __name__ == "__main__":
    unittest.main()
