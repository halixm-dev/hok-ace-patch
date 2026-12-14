"""Headless PC and USB job controllers and workspace view-state projections for Windows."""
from __future__ import annotations

import time
import traceback
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

import app_paths  # noqa: F401 - ensures tools/ is on sys.path
import languages
from ui_strings import PatchError, ui_text

PC_TICK = 500
PC_NO_FOLLOW_UP = ("pc_close_game", "pc_game_folder_invalid", "pc_catalog_missing")

PC_INSTALLED = "installed"
PC_NOT_INSTALLED = "not_installed"
PC_REPLACED = "replaced"
PC_PARTLY = "partly"
PC_FOREIGN = "foreign"


def elapsed_text(seconds: float) -> str:
    """Seconds as m:ss, or h:mm:ss from an hour."""
    minutes, secs = divmod(int(seconds), 60)
    hours, minutes = divmod(minutes, 60)
    return f"{hours}:{minutes:02d}:{secs:02d}" if hours else f"{minutes}:{secs:02d}"


@dataclass(frozen=True)
class PcViewState:
    heading: str
    detail: str
    game_label: str
    state_text: str
    state_tone: str
    result_kind: str | None
    result_text: str
    attention_heading: bool
    show_heading: bool
    show_state_label: bool
    show_checklist: bool
    show_actions: bool
    show_progress: bool
    install_text: str
    install_enabled: bool
    check_enabled: bool
    remove_enabled: bool
    game_enabled: bool
    folder_enabled: bool
    elapsed_line: str
    error_text: str | None
    show_save_log: bool


def _pc_heading_and_detail(
    *,
    pc_busy: bool,
    pc_action: str,
    pc_result: tuple[str, float] | None,
    pc_game: Path | None,
    pc_state: str | None,
    pc_language: str | None,
    pc_version: str | None,
    pc_recoverable: bool,
    language: str,
    blocker: str,
    app_version: str,
) -> tuple[str, str]:
    if pc_busy and pc_action != "find":
        heading = {"install": "pc_installing", "restore": "pc_removing"}.get(pc_action, "pc_checking")
        return ui_text(heading), ui_text("pc_busy_note")
    kind, seconds = pc_result or ("", 0.0)
    finished = ui_text("pc_finished_in", elapsed=elapsed_text(seconds))
    if kind == "added":
        return ui_text("translation_added"), f"{ui_text('pc_result_added')} {finished}"
    if kind == "removed":
        return ui_text("translation_removed"), f"{ui_text('reads_chinese_again')} {finished}"
    if kind == "failed":
        return ui_text("work_stopped"), ui_text("pc_failed_status")
    if pc_game is None:
        return ui_text("pc_heading_no_game"), ui_text("pc_detail_no_game")
    if pc_state == PC_INSTALLED:
        if pc_language != language:
            name = languages.get(language).name
            return ui_text("pc_switch"), ui_text("pc_switch_detail", language=name)
        if pc_version != app_version:
            return ui_text("pc_update_available"), ui_text("pc_update_detail")
        return ui_text("pc_heading_installed"), ui_text("pc_detail_installed")
    if pc_state == PC_REPLACED:
        return ui_text("pc_heading_replaced"), ui_text("pc_detail_replaced")
    if pc_state == PC_PARTLY:
        if pc_recoverable:
            return ui_text("pc_heading_partly"), ui_text("pc_resume_detail")
        return ui_text("pc_heading_partly"), ui_text("pc_detail_partly")
    if pc_state == PC_FOREIGN:
        return ui_text("pc_heading_foreign"), f"{ui_text('pc_foreign_install')} {ui_text('pc_repair_advice')}"
    if pc_state == PC_NOT_INSTALLED:
        return ui_text("pc_install_translation"), blocker or ui_text("pc_detail_not_installed")
    return ui_text("pc_install_translation"), blocker or ui_text("pc_detail_unknown")


def _pc_state_line(
    *,
    pc_busy: bool,
    pc_action: str,
    pc_state: str | None,
    pc_language: str | None,
) -> tuple[str, str]:
    if pc_busy and pc_action != "find":
        return ui_text("pc_state_checking") if pc_action == "status" else ui_text("pc_state_working"), "muted"
    if pc_state == PC_INSTALLED:
        name = languages.get(pc_language).name if pc_language in languages.LANGUAGES else ""
        return ui_text("pc_state_installed", language=name).rstrip(": "), "success"
    lines = {
        PC_NOT_INSTALLED: (ui_text("pc_state_not_installed"), "disabled"),
        PC_REPLACED: (ui_text("pc_state_replaced_by_update"), "warning"),
        PC_PARTLY: (ui_text("pc_state_partly_installed"), "warning"),
        PC_FOREIGN: (ui_text("pc_state_foreign"), "warning"),
    }
    return lines.get(pc_state, (ui_text("pc_state_unknown"), "disabled"))


def project_pc_view(
    *,
    pc_busy: bool,
    pc_action: str,
    pc_result: tuple[str, float] | None,
    pc_game: Path | None,
    pc_state: str | None,
    pc_language: str | None,
    pc_version: str | None,
    pc_recoverable: bool,
    pc_error: PatchError | None,
    language: str,
    blocker: str,
    app_version: str,
    elapsed_seconds: float = 0.0,
) -> PcViewState:
    """Project the PC workspace card state without Tk widgets."""
    heading, detail = _pc_heading_and_detail(
        pc_busy=pc_busy,
        pc_action=pc_action,
        pc_result=pc_result,
        pc_game=pc_game,
        pc_state=pc_state,
        pc_language=pc_language,
        pc_version=pc_version,
        pc_recoverable=pc_recoverable,
        language=language,
        blocker=blocker,
        app_version=app_version,
    )
    game_label = str(pc_game) if pc_game is not None else ui_text("pc_no_game_found")
    state_text, state_tone = _pc_state_line(
        pc_busy=pc_busy,
        pc_action=pc_action,
        pc_state=pc_state,
        pc_language=pc_language,
    )
    result_kind = pc_result[0] if pc_result and not pc_busy else None
    result_text = ""
    if result_kind == "failed":
        result_text = ui_text("pc_outcome_failed")
    elif result_kind in ("added", "removed"):
        result_text = ui_text("pc_outcome_success")
    attention_heading = state_tone == "warning" and pc_result is None
    working = pc_busy and pc_action != "find"
    ready = not pc_busy and pc_game is not None
    install_text = ui_text("pc_install")
    if pc_state == PC_REPLACED:
        install_text = ui_text("pc_reapply")
    elif pc_state == PC_PARTLY and pc_recoverable:
        install_text = ui_text("pc_resume")
    elif pc_state == PC_INSTALLED:
        if pc_language != language:
            install_text = ui_text("pc_switch")
        elif pc_version != app_version:
            install_text = ui_text("pc_update_translation")
        else:
            install_text = ui_text("pc_reapply")
    return PcViewState(
        heading=heading,
        detail=detail,
        game_label=game_label,
        state_text=state_text,
        state_tone=state_tone,
        result_kind=result_kind,
        result_text=result_text,
        attention_heading=attention_heading,
        show_heading=result_kind != "failed",
        show_state_label=result_kind is None and not attention_heading,
        show_checklist=(not pc_busy and pc_state in (None, PC_NOT_INSTALLED, PC_REPLACED)
                        and pc_game is not None and pc_result is None),
        show_actions=not working,
        show_progress=working,
        install_text=install_text,
        install_enabled=(ready and not blocker and pc_state != PC_FOREIGN
                         and (pc_state != PC_PARTLY or pc_recoverable)),
        check_enabled=ready,
        remove_enabled=ready and pc_state == PC_INSTALLED,
        game_enabled=not pc_busy,
        folder_enabled=not pc_busy,
        elapsed_line=ui_text("pc_elapsed", elapsed=elapsed_text(elapsed_seconds)) if working else "",
        error_text=pc_error.shown() if pc_error is not None and not pc_busy else None,
        show_save_log=pc_busy or pc_error is None,
    )


class PcJobController:
    """Headless PC job state, child log monitor, and follow-up policy."""

    def __init__(self) -> None:
        self.opened = False
        self.game: Path | None = None
        self.state: str | None = None
        self.language: str | None = None
        self.version: str | None = None
        self.recoverable = False
        self.action = ""
        self.follow_up = False
        self.result: tuple[str, float] | None = None
        self.error: PatchError | None = None
        self.started = 0.0

    @staticmethod
    def should_follow_up(action: str, error: PatchError | None) -> bool:
        if action == "status":
            return False
        return error is None or bool(error.keys[:1] and error.keys[0] not in PC_NO_FOLLOW_UP)

    @staticmethod
    def find_game(
        folder: Path | None,
        *,
        find_games: Callable[[], list[Path]],
        resolve_game: Callable[[Path], Path],
        remember_game: Callable[[Path], None],
        on_log: Callable[[str], None],
    ) -> tuple[Path | None, Exception | None]:
        try:
            if folder is None:
                root = next(iter(find_games()), None)
            else:
                root = resolve_game(folder)
                try:
                    remember_game(root)
                except OSError as error:
                    on_log(f"PC edition: the game folder was not saved: {error}")
            return root, None
        except Exception as error:
            on_log(f"PC edition: finding the game failed: {error}")
            return None, error

    @staticmethod
    def watch_job(
        action: str,
        game: Path,
        work: Path,
        answer: Path,
        language: str,
        *,
        start_job: Callable[[str, Path, Path, Path, str], object],
        read_answer: Callable[..., dict],
        on_log: Callable[[str], None],
        on_clock: Callable[[float, str], None],
        on_done: Callable[[dict, PatchError | None], None],
        tick_seconds: float = PC_TICK / 1000,
        sleep: Callable[[float], None] = time.sleep,
        monotonic: Callable[[], float] = time.monotonic,
    ) -> None:
        log_path = answer.with_suffix(answer.suffix + ".log")
        try:
            answer.parent.mkdir(parents=True, exist_ok=True)
            log_path.unlink(missing_ok=True)
            child = start_job(action, game, work, answer, language)
            offset = 0
            while True:
                exit_code = child.poll()
                finished = exit_code is not None
                last_line = ""
                try:
                    with log_path.open("rb") as stream:
                        stream.seek(offset)
                        lines = []
                        for line in stream:
                            if not finished and not line.endswith(b"\n"):
                                break
                            offset += len(line)
                            message = line.decode("utf-8", "replace").rstrip()
                            if message:
                                last_line = message
                                lines.append("  " + message)
                                if len(lines) == 64:
                                    on_log("\n".join(lines))
                                    lines.clear()
                        if lines:
                            on_log("\n".join(lines))
                except OSError:
                    pass  # The child may still be opening the log.
                on_clock(monotonic(), last_line)
                if exit_code is not None:
                    break
                sleep(tick_seconds)
            result = read_answer(answer, exit_code=exit_code)
        except (OSError, PatchError) as error:
            failure = error if isinstance(error, PatchError) else PatchError("pc_engine_failed", detail=error)
            on_done({}, failure)
        else:
            on_done(result, None)

    def apply_job_result(
        self,
        action: str,
        answer: dict,
        error: PatchError | None,
        elapsed_seconds: float,
        *,
        on_log: Callable[[str], None],
    ) -> str | None:
        """Apply a finished PC job answer and return ``'status'`` if a follow-up Check should run."""
        if error is not None:
            on_log(f"\nFAILED: {error}")
        if action == "status":
            if error is None:
                self.state, self.language = answer.get("state"), answer.get("language")
                self.version = answer.get("version")
                self.recoverable = bool(answer.get("recoverable"))
                on_log(f"\nCHECKED: {self.state}" + (f" ({self.language})" if self.language else ""))
            else:
                self.state = self.language = self.version = None
                self.recoverable = False
                # A follow-up Check never hides the job's own error.
                if not (self.follow_up and self.error is not None):
                    self.error = error
                if not self.follow_up or (self.result or ("",))[0] != "failed":
                    self.result = ("failed", elapsed_seconds)
            return None
        if error is None:
            self.result = ("added" if action == "install" else "removed", elapsed_seconds)
            on_log(f"\nSUCCESS: {action} finished in {elapsed_text(elapsed_seconds)}")
        else:
            self.result, self.error = ("failed", elapsed_seconds), error
        if self.should_follow_up(action, error):
            self.state = None
            return "status"
        return None


def recovery_action(
    pending_runs: list[dict],
    *,
    pending_stop: bool,
    next_action: str | None,
) -> tuple[str, str]:
    """The attention state's (button label, instruction), from the saved run and the core's next action."""
    record = (pending_runs[0].get("record") or {}) if len(pending_runs) == 1 else {}
    authorized = len(pending_runs) == 1 and pending_runs[0].get("kind") == "authorized"
    if not authorized:
        return ui_text("check_saved_work"), ui_text("attention_check_saved_work")
    if pending_stop or record.get("stop_requested"):
        return ui_text("finish_stopping_safely"), ui_text("attention_stop_saved")
    if next_action == "restore_normal":
        return ui_text("restore_game_app"), ui_text("attention_restore_normal")
    return ui_text("continue_saved_work"), ui_text("attention_saved_action")


@dataclass(frozen=True)
class UsbViewState:
    stage: str
    tone_key: str
    heading: str
    detail: str
    items: list[str]
    note: str
    error_text: str | None
    button_text: str
    button_enabled: bool
    show_recovery_save: bool
    show_error_save: bool
    show_actions: bool
    show_progress: bool


def project_usb_view(
    *,
    busy: bool,
    closing: bool,
    stopping: bool,
    stop_saved: bool,
    run_state: dict,
    result: tuple[str, object] | None,
    pending_work: bool,
    pending_runs: list[dict],
    pending_stop: bool,
    next_action: str | None,
    connected: bool,
    blocker: str,
    usb_status: object | None,
    driver_busy: bool,
) -> UsbViewState:
    """Project the USB workspace card state without Tk widgets."""
    kind, value = result or ("idle", None)
    items: list[str] = []
    note = ""
    action = ""
    error_text: str | None = None
    tone_key = "subtle"
    if busy:
        stage = ui_text("02_working")
        state = run_state.get("state")
        if closing:
            heading = ui_text("closing_safely")
        elif stopping:
            heading = ui_text("stopping_safely") if stop_saved else ui_text("saving_stop_request")
        elif state == "restoring":
            heading = ui_text("restoring_your_game")
        elif state == "waiting":
            heading = ui_text("waiting_for_you")
        elif state == "continuing":
            heading = ui_text("continuing_saved_work")
        else:
            heading = ui_text("working_on_your_game")
        detail = ui_text("close_continuation_note") if closing else ui_text("usb_running_hint")
    elif pending_work and kind not in ("added", "removed"):
        tone_key = "warning"
        stage, heading = ui_text("02_needs_attention"), ui_text("recovery_needs_attention")
        action, detail = recovery_action(pending_runs, pending_stop=pending_stop, next_action=next_action)
        if kind == "failed":
            error_text = value.shown() if value else ui_text("unexpected_error")
    elif kind == "cancelled":
        stage, heading, detail = ui_text("02_ready_to_play"), ui_text("work_stopped"), ui_text("stopped_safely_note")
    elif kind == "added":
        tone_key = "success"
        stage, heading, detail = ui_text("02_done"), ui_text("translation_added"), ""
        text, images, dropped, skipped = value
        items = ui_text("applied_counts", text_tables=text, applied_textures=images, skipped_tables=dropped,
                        skipped_textures=skipped).split("\n")
        note = ui_text("result_open_game")
    elif kind == "removed":
        tone_key = "success"
        stage, heading, detail = ui_text("02_done"), ui_text("translation_removed"), ui_text("reads_chinese_again")
        items = [ui_text("original_files_restored", count=value)] if value else [ui_text("already_untranslated")]
        note = ui_text("removed_login_note")
    elif kind == "failed":
        tone_key = "warning"
        stage, heading, detail = ui_text("02_needs_attention"), ui_text("work_stopped"), ui_text("failed_status")
        error_text = value.shown() if value else ui_text("unexpected_error")
    else:
        stage = "" if connected else ui_text("usb_waiting")
        heading = ui_text("usb_ready_heading") if connected else ui_text("usb_waiting_heading")
        detail = blocker or (ui_text("usb_ready_hint") if connected else ui_text("usb_waiting_hint"))
    stage_label = stage.partition("/")[2].strip() if "/" in stage else stage
    again = {"added": ui_text("run_again"), "removed": ui_text("run_again"), "failed": ui_text("try_again")}
    button_text = action or again.get(kind) or ui_text("start")
    ready = not blocker and (usb_status is None or connected)
    recovery_export = pending_work and not busy
    return UsbViewState(
        stage=stage_label,
        tone_key=tone_key,
        heading=heading,
        detail=detail,
        items=items,
        note=note,
        error_text=error_text,
        button_text=button_text,
        button_enabled=not driver_busy and (pending_work or ready),
        show_recovery_save=recovery_export,
        show_error_save=not recovery_export,
        show_actions=not busy,
        show_progress=busy,
    )


class UsbJobController:
    """Headless USB patcher execution and post-run state reconciliation."""

    @staticmethod
    def execute_run(
        patcher: object,
        *,
        count_translated: Callable[[dict], tuple[int, int]],
        count_untranslated_text: Callable[[dict], int],
        count_untranslated_graphics: Callable[[dict], int],
        nothing_to_recover: str,
        on_log: Callable[[str], None] | None = None,
    ) -> tuple[str, object]:
        try:
            summary = patcher.run()
            if summary.get(nothing_to_recover):
                return nothing_to_recover, None
            if patcher.outcome.get("state") != "verified_complete":
                raise PatchError("error_run_state", detail="Missing verified completion")
            if patcher.remove:
                return "removed", len(summary.get("removed", []))
            text, images = count_translated(summary)
            return "added", (text, images, count_untranslated_text(summary), count_untranslated_graphics(summary))
        except PatchError as error:
            kind = ("cancelled" if error.keys == ("error_cancelled",) and patcher.outcome.get("state") == "cancelled"
                    else "failed")
            return kind, error
        except Exception:
            if on_log is not None:
                on_log(traceback.format_exc())
            return "failed", None
