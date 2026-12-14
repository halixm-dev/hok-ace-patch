"""HOK ACE Language Patcher: English or Indonesian translation for a USB-connected Android phone or the PC game.

The window has two targets: *Phone over USB* drives `patcher_core`, *PC game on this computer* drives
`pc_edition`, whose jobs run in a child process (`--pc-job`) that this window polls.
"""
from __future__ import annotations

import ctypes
import json
import tkinter
import tkinter.filedialog as filedialog
import queue
import subprocess
import sys
import threading
import time
import traceback
from pathlib import Path
from typing import Callable

import customtkinter as ctk
from PIL import Image

from app_paths import BUNDLE, SETTINGS, VERSION_FILE
from patcher_controllers import (PC_NO_FOLLOW_UP, PC_TICK, PcJobController, PcWorkspaceState,
                                 UsbJobController, elapsed_text as _elapsed, project_pc_view,
                                 project_usb_view, recovery_action as _project_recovery_action)
from patcher_core import (MIN_FREE_BYTES, STEPS, Adb, PatchError, Patcher, build_patch,
                          count_translated, count_untranslated_graphics, count_untranslated_text, free_space,
                          holds_delta, languages, load_language, load_work_dir, save_language, save_work_dir,
                          set_interface_language, ui_text)
from patcher_core import NOTHING_TO_RECOVER, discard_missing_runs, discover_pending_runs
import pc_edition
from adb_driver import driver_outcome, install_adb_driver

APP_TITLE = "HOK ACE Language Patcher"
APP_VERSION = VERSION_FILE.read_text(encoding="utf-8").strip()
FONTS = BUNDLE / "fonts"

# DESIGN.md tokens, from resources/ui/theme.json.
THEME = json.loads((BUNDLE / "ui" / "theme.json").read_text(encoding="utf-8"))
COLORS = THEME["colors"]
# Tk uses opaque surfaces, with the dark end of the atmospheric gradient as the page.
PAGE = COLORS["page-top"]
SURFACE = COLORS["surface"]
SUBTLE = COLORS["surface-subtle"]
SUCCESS = COLORS["success"]
SUCCESS_SURFACE = COLORS["success-surface"]
WARNING_SURFACE = COLORS["warning-surface"]
CARD = COLORS["card-solid"]
CARD_EDGE = COLORS["card-edge"]
INK = COLORS["ink"]
MUTED = COLORS["text-muted"]
PANEL_TOP = COLORS["panel-top"]
PANEL_BOTTOM = COLORS["panel-bottom"]
ON_PANEL = COLORS["on-panel"]
ON_PANEL_MUTED = COLORS["on-panel-muted"]
CONFIRM_RIGHT = COLORS["confirm-right"]
WARNING = COLORS["warning"]
ERROR = COLORS["error"]
ERROR_SURFACE = COLORS["error-surface"]
DISABLED_FILL = COLORS["disabled-fill"]
DISABLED_TEXT = COLORS["disabled-text"]
RADIUS = int(THEME["rounded"]["card"].removesuffix("px"))
BUTTON_RADIUS = int(THEME["rounded"]["button"].removesuffix("px"))
SPACE = {name: int(value.removesuffix("px")) for name, value in THEME["spacing"].items()}

CARD_PAD = SPACE["lg"]
WRAP = 360
BUTTON_HEIGHT = 44
LOG_HEIGHT = 170
PC_GEOMETRY = "1040x660"
PC_TWO_COLUMNS = 740

# Tk family names and weights as GDI exposes the bundled faces.
TK_FONTS = {
    ("Commissioner", 400): ("Commissioner", "normal"),
    ("Commissioner", 600): ("Commissioner SemiBold", "normal"),
    ("Ace Heading", 700): ("Ace Heading", "bold"),
    ("Barlow Condensed", 800): ("Barlow Condensed ExtraBold", "normal"),
    ("Fragment Mono", 400): ("Fragment Mono", "normal"),
}
FONT_FILES = {
    ("Commissioner", 400): "Commissioner-Regular.ttf",
    ("Commissioner", 600): "Commissioner-SemiBold.ttf",
    ("Ace Heading", 700): "AceHeading-Bold.ttf",
    ("Barlow Condensed", 800): "BarlowCondensed-ExtraBold.ttf",
    ("Fragment Mono", 400): "FragmentMono-Regular.ttf",
}
FR_PRIVATE = 0x10

# The two targets of the target choice, and the settings key that remembers the last one.
PHONE, PC = "phone", "pc"
TARGET_KEY = "target"


def load_target() -> str:
    """The target the window last showed; the phone when none was saved."""
    from run_artifacts import read_settings
    value = read_settings(SETTINGS).get(TARGET_KEY)
    return value if value in (PHONE, PC) else PHONE


def save_target(target: str) -> None:
    from run_artifacts import update_settings
    try:
        update_settings(SETTINGS, **{TARGET_KEY: target})
    except OSError:
        pass  # the choice still applies for this session


def _type(kind: str) -> tuple[tuple[str, int], int, float]:
    """The (family, weight) key, pixel size and letter spacing (em) of a DESIGN.md type step."""
    spec = THEME["typography"][kind]
    spacing = float(spec.get("letterSpacing", "0em").removesuffix("em"))
    return (spec["fontFamily"], int(spec["fontWeight"])), int(spec["fontSize"].removesuffix("px")), spacing


def _font(kind: str) -> ctk.CTkFont:
    key, size, _ = _type(kind)
    family, weight = TK_FONTS[key]
    return ctk.CTkFont(family=family, size=size, weight=weight)


def load_fonts() -> None:
    """Make the bundled fonts available to this process only; nothing is installed."""
    for path in sorted(FONTS.glob("*.ttf")):
        try:
            ctypes.windll.gdi32.AddFontResourceExW(str(path), FR_PRIVATE, 0)
        except (AttributeError, OSError):
            pass  # Tk falls back to the system font


def _size(count: int) -> str:
    """A measured byte count as the player reads it: MB below 1 GB, then GB with one decimal."""
    if count < 1024**3:
        return f"{count / 1024**2:.0f} MB"
    return f"{count / 1024**3:.1f} GB"


def _rgb(color: str) -> tuple[int, int, int]:
    return int(color[1:3], 16), int(color[3:5], 16), int(color[5:7], 16)


def _mix(color: str, over: str, alpha: float) -> str:
    """<color> at <alpha> over <over>, as #RRGGBB."""
    a, b = _rgb(color), _rgb(over)
    return "#" + "".join(f"{round(x * alpha + y * (1 - alpha)):02X}" for x, y in zip(a, b))


# (fill, hover, text, edge) of each button role in DESIGN.md's colour roles.
BUTTONS = {
    "primary": (PANEL_BOTTOM, PANEL_TOP, ON_PANEL, PANEL_BOTTOM),
    "secondary": (SURFACE, SUBTLE, INK, COLORS["outline"]),
    "danger": (ERROR, _mix(ERROR, PANEL_BOTTOM, 0.85), ON_PANEL, ERROR),
}


def _make_button(master: ctk.CTkBaseClass, role: str, command: Callable[[], None], height: int = BUTTON_HEIGHT,
                 **options) -> ctk.CTkButton:
    button = ctk.CTkButton(master, height=height, corner_radius=BUTTON_RADIUS, border_width=2, font=_font("button"),
                           text_color_disabled=DISABLED_TEXT, command=command, **options)
    _style_button(button, role, True)

    def activate(_event: tkinter.Event) -> str:
        if button.cget("state") == "normal":
            button.invoke()
        return "break"

    def focus(event: tkinter.Event) -> None:
        if button.cget("state") != "normal":
            return
        fill = button.cget("fg_color")
        current_role = next(name for name, colors in BUTTONS.items() if colors[0] == fill)
        edge = BUTTONS[current_role][3]
        indicator = PANEL_TOP if current_role == "secondary" else CONFIRM_RIGHT
        button.configure(border_color=indicator if event.type == tkinter.EventType.FocusIn else edge)

    for key in ("<space>", "<Return>"):
        tkinter.Misc.bind(button, key, activate)
    for event in ("<FocusIn>", "<FocusOut>"):
        tkinter.Misc.bind(button, event, focus)
    return button


def _style_button(button: ctk.CTkButton, role: str, enabled: bool) -> None:
    """Enable or disable <button>; a disabled one takes the disabled colours, never only a dimmer look."""
    fill, hover, text, edge = BUTTONS[role]
    if enabled:
        button.configure(state="normal", fg_color=fill, hover_color=hover, text_color=text, border_color=edge)
    else:
        button.configure(state="disabled", fg_color=DISABLED_FILL, border_color=DISABLED_FILL)
    tkinter.Frame.configure(button, takefocus=int(enabled))
    if enabled and button.focus_get() == button:
        button.configure(border_color=PANEL_TOP if role == "secondary" else CONFIRM_RIGHT)


class Dialog(ctk.CTkToplevel):
    """Light confirmation surface with a clearly marked destructive action when needed."""

    WIDTH = 468

    def __init__(self, master, title: str, message: str, confirm: bool, danger: bool, confirm_label: str | None):
        super().__init__(master, fg_color=CARD)
        self.title(title)
        self.resizable(False, False)
        self.result = False
        self.transient(master)
        for content, style, color in ((title, "heading", INK), (message, "body", MUTED)):
            ctk.CTkLabel(self, text=content, font=_font(style), text_color=color, anchor="w",
                         justify="left", wraplength=self.WIDTH - 2 * SPACE["xl"]).pack(
                fill="x", padx=SPACE["xl"], pady=(SPACE["md"], 0))
        buttons = ctk.CTkFrame(self, fg_color="transparent")
        buttons.pack(fill="x", padx=SPACE["xl"], pady=SPACE["xl"])
        label = confirm_label or ui_text("continue" if confirm else "ok")
        if confirm:
            cancel = _make_button(buttons, "secondary", self.destroy, text=ui_text("cancel"), width=110)
            cancel.pack(side="left")
        accept = _make_button(buttons, "danger" if danger else "primary", self._ok, text=label, width=140)
        accept.pack(side="right")
        self.bind("<Escape>", lambda _event: self.destroy())
        self.protocol("WM_DELETE_WINDOW", self.destroy)
        self.after(50, self._center)

    def _center(self) -> None:
        self.update_idletasks()
        master = self.master
        x = master.winfo_rootx() + (master.winfo_width() - self.winfo_width()) // 2
        y = master.winfo_rooty() + (master.winfo_height() - self.winfo_height()) // 3
        self.geometry(f"+{x}+{y}")
        self.grab_set()
        self.focus_force()

    def _ok(self) -> None:
        self.result = True
        self.destroy()

    @classmethod
    def show(cls, master, title: str, message: str, confirm: bool = False, danger: bool = False,
             confirm_label: str | None = None) -> bool:
        dialog = cls(master, title, message, confirm, danger, confirm_label)
        master.wait_window(dialog)
        return dialog.result


class App(ctk.CTk):
    def __init__(self) -> None:
        super().__init__(fg_color=PAGE)
        self.title(APP_TITLE)
        self.geometry(PC_GEOMETRY)
        self.minsize(560, 520)
        icon = BUNDLE / "icon.ico"
        if icon.exists():
            self.iconbitmap(str(icon))
        self.messages: queue.Queue = queue.Queue()
        self.busy = False
        self.worker_thread: threading.Thread | None = None
        self.control_threads: list[threading.Thread] = []
        self.patcher: Patcher | None = None
        self.closing = False
        self.stopping = False
        self.stop_saved = False
        self.pending_stop = False
        self.pending_work = False
        # The durable runs discovery found (`discover_pending_runs`): the attention state's one action reads them.
        self.pending_runs: list[dict] = []
        self.run_state: dict = {}
        self.step_detail = ""
        self.ui_cancel = threading.Event()
        self.removing = False
        self.work_dir = load_work_dir()
        self.language = load_language()
        set_interface_language(self.language)
        # Every text that follows the interface language, redrawn at once when it changes.
        self.texts: list[tuple[ctk.CTkBaseClass, Callable[[], str]]] = []
        # The step running (index into STEPS) and the last result, which ② draws itself from.
        self.step_index: int | None = None
        self.result: tuple[str, object] | None = None
        self.connected = False
        self.usb_status: str | None = None
        self.usb_probe: threading.Thread | None = None
        self.driver_busy = False
        self.driver_result: int | None = None
        self.blocker = ""
        # The PC target: the game root, the running child job, Check's last state and the last job's result.
        self.target = load_target()
        self.pc_game: Path | None = None
        self.pc_job = None
        self.pc_action = ""
        self.pc_started = 0.0
        self.pc_follow_up = False
        self.pc_state: str | None = None
        self.pc_language: str | None = None
        self.pc_version: str | None = None
        self.pc_recoverable = False
        self.pc_result: tuple[str, float] | None = None
        self.pc_error: PatchError | None = None
        self.pc_opened = False

        self.page = page = ctk.CTkScrollableFrame(self, fg_color=PAGE, corner_radius=0,
                                                  scrollbar_button_color=CARD_EDGE,
                                                  scrollbar_button_hover_color=DISABLED_TEXT)
        page.pack(fill="both", expand=True)
        page.columnconfigure(0, weight=1)
        self.column = ctk.CTkFrame(page, fg_color="transparent")
        self.column.grid(row=0, column=0, sticky="ew", padx=SPACE["md"],
                         pady=(SPACE["md"], SPACE["section"]))
        self.column.columnconfigure(0, weight=1)
        self._build_header()
        self._build_start()
        self._build_pc()
        self._build_error()
        self._build_log()
        self.device_label.configure(text=ui_text("device_not_connected"))
        self.show_work_dir()
        self.show_target()
        self.protocol("WM_DELETE_WINDOW", self.close)
        self.after(100, self.pump)
        self.after(150, self.discover_saved_work)
        self.after(200, self.poll_usb)

    # ---------- layout ----------
    def bind_text(self, widget: ctk.CTkBaseClass, text: Callable[[], str]) -> ctk.CTkBaseClass:
        widget.configure(text=text())
        self.texts.append((widget, text))
        return widget

    def card(self, row: int, fill: str = CARD, edge: str = CARD_EDGE) -> ctk.CTkFrame:
        card = ctk.CTkFrame(self.column, fg_color=fill, corner_radius=RADIUS, border_width=1, border_color=edge)
        card.grid(row=row, column=0, sticky="ew", pady=(SPACE["md"], 0))
        card.columnconfigure(0, weight=1)
        return card

    def label(self, master: ctk.CTkBaseClass, kind: str, color: str = INK, **options) -> ctk.CTkLabel:
        return ctk.CTkLabel(master, text_color=color, font=_font(kind), anchor="w", justify="left",
                            **{"text": "", "wraplength": WRAP, "height": 16, **options})

    def place(self, widget: ctk.CTkBaseClass, row: int, top: int = 0, bottom: int = 0, **options) -> None:
        widget.grid(row=row, column=0, sticky="ew", padx=CARD_PAD, pady=(top, bottom), **options)

    def _workspace_button(self, master, role: str, command: Callable[[], None], height: int = 36,
                          **options) -> ctk.CTkButton:
        button = _make_button(master, role, command, height=height, **options)
        tkinter.Misc.bind(button, "<FocusIn>", lambda _event: self._reveal_button(button), add="+")
        return button

    def _reveal_button(self, button: ctk.CTkButton) -> None:
        canvas = self.page._parent_canvas
        top = button.winfo_rooty() - canvas.winfo_rooty()
        bottom = top + button.winfo_height()
        height = canvas.winfo_height()
        if top < 0 or bottom > height:
            content = canvas.bbox("all")
            if content:
                offset = top if top < 0 else bottom - height
                canvas.yview_moveto((canvas.canvasy(0) + offset - content[1]) / (content[3] - content[1]))

    def _build_header(self) -> None:
        header = ctk.CTkFrame(self.column, fg_color="transparent")
        header.grid(row=0, column=0, sticky="ew", pady=(0, SPACE["xs"]))
        header.columnconfigure(0, weight=1)
        self.label(header, "title", ON_PANEL, text=APP_TITLE, wraplength=320).grid(
            row=0, column=0, sticky="w")
        caption = self.label(header, "label", COLORS["accent-gold"])
        self.bind_text(caption, lambda: f"{ui_text('community_patcher')} · {ui_text('windows_edition')} · v{APP_VERSION}")
        caption.grid(row=1, column=0, sticky="w")
        targets = ctk.CTkFrame(header, fg_color="transparent")
        targets.grid(row=0, column=1, rowspan=2, sticky="e")
        self.targets = {}
        for index, (target, key) in enumerate(((PC, "target_pc_short"), (PHONE, "target_android_short"))):
            button = self._workspace_button(targets, "secondary", lambda target=target: self.choose_target(target),
                                     width=68 if target == PC else 118)
            self.bind_text(button, lambda key=key: ui_text(key))
            button.grid(row=0, column=index, padx=(SPACE["xs"], 0))
            self.targets[target] = button
        self.target_note = self.bind_text(self.label(header, "body", ON_PANEL_MUTED), lambda: ui_text("target_locked"))
        self.target_note.grid(row=2, column=0, columnspan=2, sticky="w", pady=(SPACE["xs"], 0))

    def _workspace(self) -> tuple[ctk.CTkFrame, ctk.CTkFrame, ctk.CTkFrame]:
        """Status and setup are separate surfaces, stacked in narrower windows."""
        workspace = ctk.CTkFrame(self.column, fg_color="transparent")
        workspace.grid(row=3, column=0, sticky="ew", pady=(SPACE["md"], 0))
        workspace.columnconfigure(0, weight=3, uniform="workspace")
        workspace.columnconfigure(1, weight=2, uniform="workspace")
        patch, settings = (
            ctk.CTkFrame(workspace, fg_color=CARD, corner_radius=RADIUS, border_width=1, border_color=CARD_EDGE)
            for _ in range(2)
        )
        patch.grid(row=0, column=0, columnspan=2, sticky="nsew")
        settings.grid(row=1, column=0, columnspan=2, sticky="nsew", pady=(SPACE["md"], 0))
        patch.columnconfigure(0, weight=1)
        settings.columnconfigure(0, weight=1)

        def reflow(event: tkinter.Event) -> None:
            wide = workspace._reverse_widget_scaling(event.width) >= PC_TWO_COLUMNS
            patch.grid_configure(columnspan=1 if wide else 2, padx=(0, SPACE["xs"]) if wide else 0)
            settings.grid_configure(row=0 if wide else 1, column=int(wide), columnspan=1 if wide else 2,
                                    padx=(SPACE["xs"], 0) if wide else 0, pady=0 if wide else (SPACE["md"], 0))

        tkinter.Misc.bind(workspace, "<Configure>", reflow, add="+")
        return workspace, patch, settings

    @staticmethod
    def _wrap_to(panel: ctk.CTkFrame, labels: tuple[ctk.CTkLabel, ...], padding: int = 2 * CARD_PAD) -> None:
        def wrap(event: tkinter.Event) -> None:
            width = max(1, panel._reverse_widget_scaling(event.width) - padding)
            for label in labels:
                label.configure(wraplength=width)

        tkinter.Misc.bind(panel, "<Configure>", wrap, add="+")

    def _status_label(self, parent: ctk.CTkFrame, kind: str = "label") -> ctk.CTkLabel:
        label = self.label(parent, kind, corner_radius=BUTTON_RADIUS, padx=SPACE["sm"], pady=SPACE["xxs"])
        label.grid(row=0, column=0, sticky="w", padx=CARD_PAD, pady=(CARD_PAD, 0))
        return label

    def _build_pc(self) -> None:
        """Keep patch status and actions beside the installation settings."""
        self.pc_card, patch, settings = self._workspace()
        self.pc_state_label = self._status_label(patch)
        self.pc_result_label = self._status_label(patch, "title")
        self.pc_result_label.grid_remove()

        self.pc_heading = self.label(patch, "heading")
        self.place(self.pc_heading, 1, top=SPACE["md"])
        self.pc_detail = self.label(patch, "body", MUTED)
        self.place(self.pc_detail, 2, top=SPACE["xs"])

        self.pc_actions = actions = ctk.CTkFrame(patch, fg_color="transparent")
        patch.rowconfigure(4, weight=1)
        self.place(actions, 5, top=SPACE["md"], bottom=CARD_PAD)
        self.pc_install_button = self._workspace_button(actions, "primary", lambda: self.run_pc("install"), width=138)
        self.pc_install_button.grid(row=0, column=0, sticky="w")
        self.pc_check_button = self._workspace_button(actions, "secondary", lambda: self.run_pc("status"), width=76)
        self.bind_text(self.pc_check_button, lambda: ui_text("pc_check"))
        self.pc_check_button.grid(row=0, column=1, padx=SPACE["xs"])
        self.pc_remove_button = self._workspace_button(actions, "secondary", self.confirm_pc_remove, width=148)
        self.bind_text(self.pc_remove_button, lambda: ui_text("remove_translation"))
        self.pc_remove_button.grid(row=0, column=2, sticky="w")

        self.pc_checklist = self.bind_text(self.label(patch, "body", MUTED), lambda: ui_text("pc_setup_tip"))
        self.place(self.pc_checklist, 3, top=SPACE["sm"])

        self.pc_progress_view = progress = ctk.CTkFrame(patch, fg_color="transparent")
        progress.columnconfigure(0, weight=1)
        self.pc_progress = ctk.CTkProgressBar(progress, mode="indeterminate", progress_color=INK,
                                              fg_color=DISABLED_FILL, height=6, corner_radius=3)
        self.pc_progress.grid(row=0, column=0, sticky="ew")
        self.pc_elapsed_line = self.label(progress, "button")
        self.pc_elapsed_line.grid(row=1, column=0, sticky="ew", pady=(SPACE["xs"], 0))
        self.pc_operation_line = self.label(progress, "body", MUTED)
        self.pc_operation_line.grid(row=2, column=0, sticky="ew")
        self.place(progress, 5, top=SPACE["md"], bottom=CARD_PAD)

        self.place(self.bind_text(self.label(settings, "heading"), lambda: ui_text("pc_setup")), 0, top=CARD_PAD)
        self.pc_game_label, self.pc_game_button = self._folder_field(
            settings, 1, "pc_game_folder_label", "pc_choose_folder", self.choose_game)
        self.pc_folder_label, self.pc_folder_button = self._folder_field(
            settings, 2, "pc_working_folder_label", "change_folder", self.choose_folder)
        self.pc_space_label = self.label(settings, "body", MUTED)
        self.place(self.pc_space_label, 3, top=SPACE["xxs"])
        self.pc_choices = self._language_field(settings, 4)
        self._wrap_to(patch, (self.pc_heading, self.pc_detail, self.pc_operation_line, self.pc_checklist))
        self._wrap_to(settings, (self.pc_space_label,))
        self.pc_card.grid_remove()

    def _folder_field(self, setup: ctk.CTkFrame, row: int, field_key: str, button_key: str,
                      choose: Callable[[], None]) -> tuple[ctk.CTkLabel, ctk.CTkButton]:
        field = ctk.CTkFrame(setup, fg_color="transparent")
        self.place(field, row, top=SPACE["sm"])
        field.columnconfigure(0, weight=1)
        self.bind_text(self.label(field, "label", MUTED, wraplength=140), lambda: ui_text(field_key)).grid(
            row=0, column=0, sticky="ew")
        button = self._workspace_button(field, "secondary", choose, width=112)
        self.bind_text(button, lambda: ui_text(button_key))
        button.grid(row=0, column=1, sticky="e", padx=(SPACE["xs"], 0))
        path = self.label(field, "body", fg_color=SURFACE, corner_radius=BUTTON_RADIUS,
                          padx=SPACE["xs"], pady=SPACE["xs"], wraplength=230)
        path.grid(row=1, column=0, columnspan=2, sticky="ew", pady=(SPACE["xxs"], 0))
        self._wrap_to(field, (path,), padding=2 * SPACE["xs"])
        return path, button

    def _language_field(self, settings: ctk.CTkFrame, row: int, *, bottom: int = CARD_PAD) -> dict[str, ctk.CTkButton]:
        field = ctk.CTkFrame(settings, fg_color="transparent")
        self.place(field, row, top=SPACE["sm"], bottom=bottom)
        self.bind_text(self.label(field, "label", MUTED), lambda: ui_text("language")).grid(
            row=0, column=0, columnspan=2, sticky="ew")
        choices = {}
        for column, (code, language) in enumerate(languages.LANGUAGES.items()):
            field.columnconfigure(column, weight=1)
            button = self._workspace_button(field, "secondary", lambda code=code: self.choose_language(code),
                                     text=language.name, width=64)
            button.grid(row=1, column=column, sticky="ew",
                        padx=(SPACE["xs"] if column else 0, 0), pady=(SPACE["xxs"], 0))
            choices[code] = button
        return choices

    def _build_start(self) -> None:
        """Pair live patch status with USB, workspace and translation settings."""
        self.start_card, card, setup = self._workspace()
        card.rowconfigure(8, weight=1)
        self.stage = self._status_label(card)
        self.place(self.bind_text(self.label(setup, "heading"), lambda: ui_text("pc_setup")), 0, top=CARD_PAD)
        self.place(self.bind_text(self.label(setup, "label", MUTED), lambda: ui_text("device_label")), 1,
                   top=SPACE["sm"])
        self.device_label = self.label(setup, "body")
        self.place(self.device_label, 2, top=SPACE["xxs"])
        self.driver_button = self._workspace_button(setup, "secondary", self.install_driver)
        self.bind_text(self.driver_button, lambda: ui_text("usb_driver_install"))
        self.place(self.driver_button, 3, top=SPACE["xs"])
        self.driver_status = self.label(setup, "body", MUTED)
        self.place(self.driver_status, 4, top=SPACE["xxs"])
        self.folder_label, self.folder_button = self._folder_field(
            setup, 5, "pc_working_folder_label", "change_folder", self.choose_folder)
        self.space_label = self.label(setup, "body", MUTED)
        self.place(self.space_label, 6, top=SPACE["xxs"])
        self.choices = self._language_field(setup, 7, bottom=0)
        self.language_note = self.label(setup, "body", MUTED)
        self.place(self.language_note, 8, bottom=CARD_PAD)
        self.remove_button = self._workspace_button(card, "secondary", self.confirm_remove)
        self.bind_text(self.remove_button, lambda: ui_text("remove_translation"))
        self.place(self.remove_button, 11, bottom=CARD_PAD)
        self._wrap_to(setup, (self.device_label, self.driver_status, self.space_label, self.language_note))

        self.heading = self.label(card, "heading")
        self.place(self.heading, 4, top=SPACE["md"])
        self.detail = self.label(card, "body", MUTED)
        self.place(self.detail, 5, top=SPACE["xxs"])
        self.result_items = ctk.CTkFrame(card, fg_color="transparent")
        self.result_items.columnconfigure(0, weight=1)
        self.place(self.result_items, 6, top=SPACE["xs"])
        self.result_note = self.label(card, "body", color=WARNING, fg_color=WARNING_SURFACE,
                                      corner_radius=BUTTON_RADIUS, padx=SPACE["sm"], pady=SPACE["xs"])
        self.place(self.result_note, 7, top=SPACE["xs"])

        # One primary button: Start, or the one recovery action while saved work is unresolved.
        self.usb_actions = ctk.CTkFrame(card, fg_color="transparent")
        self.usb_actions.columnconfigure(0, weight=1)
        self.place(self.usb_actions, 9, top=SPACE["md"], bottom=CARD_PAD)
        self.button = self._workspace_button(self.usb_actions, "primary", self.main_action, height=BUTTON_HEIGHT)
        self.button.grid(row=0, column=0, sticky="ew")
        self.recovery_save = self._workspace_button(self.usb_actions, "secondary", self.save_log,
                                                    height=BUTTON_HEIGHT, width=164)
        self.bind_text(self.recovery_save, lambda: ui_text("save_log_for_help"))
        self.recovery_save.grid(row=0, column=1, padx=(SPACE["xs"], 0))
        self.discard_missing_button = self._workspace_button(
            self.usb_actions, "secondary", self.confirm_discard_missing, height=BUTTON_HEIGHT,
        )
        self.bind_text(self.discard_missing_button, lambda: ui_text("abort_saved_work"))
        self.discard_missing_button.grid(row=1, column=0, columnspan=2, sticky="ew", pady=(SPACE["xs"], 0))
        # Running: the bar and "Step N of M · <step>" take the button's place.
        self.progress_view = ctk.CTkFrame(card, fg_color="transparent")
        self.progress_view.columnconfigure(0, weight=1)
        self.progress = ctk.CTkProgressBar(self.progress_view, mode="determinate", progress_color=INK,
                                           fg_color=DISABLED_FILL, height=8, corner_radius=4)
        self.progress.grid(row=0, column=0, sticky="ew")
        self.step_line = self.label(self.progress_view, "button")
        self.step_line.grid(row=1, column=0, sticky="ew", pady=(SPACE["xs"], 0))
        self.operation_line = self.label(self.progress_view, "body", color=MUTED, wraplength=WRAP)
        self.operation_line.grid(row=2, column=0, sticky="ew", pady=(SPACE["xs"], 0))
        self.stop_button = self._workspace_button(self.progress_view, "secondary", self.stop_safely,
                                                  text=ui_text("stop_safely"))
        self.stop_button.grid(row=3, column=0, sticky="ew", pady=(SPACE["md"], 0))
        self.place(self.progress_view, 10, top=SPACE["md"], bottom=CARD_PAD)
        self._wrap_to(card, (self.heading, self.detail, self.step_line, self.operation_line))
        self._wrap_to(card, (self.result_note,), padding=2 * (CARD_PAD + SPACE["sm"]))

    def _build_error(self) -> None:
        """The error card, directly under ②: the cause and Save log for help."""
        self.error_card = self.card(4, ERROR_SURFACE, ERROR)
        self.place(self.bind_text(self.label(self.error_card, "heading"), lambda: ui_text("error_details")), 0,
                   top=CARD_PAD)
        self.error_text = self.label(self.error_card, "body")
        self.place(self.error_text, 1, top=SPACE["xxs"])
        self._wrap_to(self.error_card, (self.error_text,))
        self.error_save = self._workspace_button(self.error_card, "secondary", self.save_log)
        self.place(self.bind_text(self.error_save, lambda: ui_text("save_log_for_help")), 2,
                   top=SPACE["md"], bottom=CARD_PAD)
        self.error_card.grid_remove()

    def _build_log(self) -> None:
        card = self.card(5)
        header = ctk.CTkFrame(card, fg_color="transparent")
        self.place(header, 0, top=CARD_PAD)
        header.columnconfigure(0, weight=1)
        self.bind_text(self.label(header, "heading"), lambda: ui_text("patching_activity")).grid(
            row=0, column=0, sticky="w")
        self.save_log_button = self._workspace_button(header, "secondary", self.save_log, width=146)
        self.bind_text(self.save_log_button, lambda: ui_text("save_log_for_help"))
        self.save_log_button.grid(row=0, column=1, sticky="e")
        self.log_view = ctk.CTkTextbox(card, fg_color=SURFACE, text_color=INK, corner_radius=BUTTON_RADIUS,
                                      border_width=0, height=LOG_HEIGHT, font=_font("log"), wrap="word")
        self.place(self.log_view, 1, top=SPACE["xs"], bottom=CARD_PAD)
        self.log_view.configure(state="disabled")
        self.log_view.bind("<MouseWheel>", self._scroll_log)

    def _scroll_log(self, event: tkinter.Event) -> str:
        """Scroll the log inside its own panel; the page scrolls only outside it."""
        self.log_view.yview("scroll", -3 * (event.delta // 120), "units")
        return "break"

    # ---------- ① Language ----------
    def show_language_card(self) -> None:
        """The note and Remove translation, from whether this folder keeps the phone's pristine delta."""
        held = self.target == PHONE and holds_delta(self.work_dir)
        note = "language_note_no_clear" if held else "language_note_clear_first"
        # Saved unfinished work keeps its language until it finishes or Stop safely resolves it.
        self.language_note.configure(text=ui_text("choices_locked") if self.pending_work and not self.busy
                                     else ui_text(note))
        if held:
            self.remove_button.grid()
        else:
            self.remove_button.grid_remove()
        # A run reads the language once at its start, so the choices and Remove translation lock while it runs.
        locked = self.busy or self.pending_work or self.pc_busy or self.driver_busy
        _style_button(self.folder_button, "secondary", not locked)
        _style_button(self.driver_button, "secondary", not (self.busy or self.driver_busy))
        self.show_driver_status()
        for choices in (self.choices, self.pc_choices):
            for code, button in choices.items():
                chosen = code == self.language
                _style_button(button, "primary" if chosen else "secondary", not locked)
                if locked and chosen:
                    button.configure(border_color=DISABLED_TEXT)
        _style_button(self.remove_button, "secondary", not locked)
        self.show_target_card()  # the target choice locks with the language choices

    def choose_language(self, code: str) -> None:
        if self.busy or self.pc_busy or code == self.language:
            return
        if self.busy or not self.settings_available():
            return
        self.language = code
        if self.target == PC and self.pc_result and self.pc_result[0] in ("added", "removed"):
            self.pc_result = None
        save_language(code)
        set_interface_language(code)
        self.retext()

    def retext(self) -> None:
        """Redraw every text in the interface language."""
        for widget, text in self.texts:
            widget.configure(text=text())
        if not self.busy:
            self.show_usb_device()
        self.show_work_dir()
        self.show_language_card()
        self.show_start()

    # ---------- ② Start ----------
    def show_work_dir(self) -> None:
        path = str(self.work_dir)
        self.folder_label.configure(text=path)
        free = free_space(self.work_dir)
        gigabytes = f"{(free or 0) / 1024**3:.1f}"
        if free is None:
            self.blocker = ui_text("drive_not_available")
        elif free < MIN_FREE_BYTES:
            self.blocker = ui_text("drive_free_not_enough", free=gigabytes)
        else:
            self.blocker = ""
        self.space_label.configure(text=self.blocker or ui_text("drive_free", free=gigabytes),
                                   text_color=ERROR if self.blocker else MUTED)
        self.pc_folder_label.configure(text=path)
        self.pc_space_label.configure(text=self.space_label.cget("text"), text_color=ERROR if self.blocker else MUTED)

    def show_start(self) -> None:
        """Rewrite ② in place from the run state (spec, User-visible states): Working, Continuing, Stopping
        safely, Restoring, Waiting for you, Verified complete or Recovery needs attention."""
        if self.target == PC:
            self.show_pc()
            return
        self.error_card.grid_remove()
        next_action = self.patcher.outcome.get("next_action") if self.patcher is not None else None
        view = project_usb_view(
            busy=self.busy,
            closing=self.closing,
            stopping=self.stopping,
            stop_saved=self.stop_saved,
            run_state=self.run_state,
            result=self.result,
            pending_work=self.pending_work,
            pending_runs=self.pending_runs,
            pending_stop=self.pending_stop,
            next_action=next_action,
            connected=self.connected,
            blocker=self.blocker,
            usb_status=self.usb_status,
            driver_busy=self.driver_busy,
        )
        tones = {"subtle": (SUBTLE, INK), "warning": (WARNING_SURFACE, WARNING), "success": (SUCCESS_SURFACE, SUCCESS)}
        tone, foreground = tones[view.tone_key]
        if view.error_text is not None:
            self.error_text.configure(text=view.error_text)
            self.error_card.grid()
        self.stage.configure(text=view.stage, fg_color=tone, text_color=foreground)
        self._show(self.stage, bool(view.stage))
        self.heading.configure(text=view.heading)
        self.detail.configure(text=view.detail)
        self._show(self.detail, bool(view.detail))
        self._show(self.recovery_save, view.show_recovery_save)
        self._show(self.error_save, view.show_error_save)
        self.error_text.grid_configure(pady=(SPACE["xxs"], CARD_PAD if view.show_recovery_save else 0))
        self._show(self.save_log_button, not view.show_recovery_save and self.error_card.winfo_manager() == "")
        for row in self.result_items.winfo_children():
            row.destroy()
        for row, item in enumerate(view.items):
            self._count_row(row, item)
        self._show(self.result_items, bool(view.items))
        self.result_note.configure(text=view.note)
        self._show(self.result_note, bool(view.note))
        self._show(self.usb_actions, view.show_actions)
        self._show(self.discard_missing_button, view.show_discard_missing)
        if view.show_discard_missing:
            _style_button(self.discard_missing_button, "secondary", not self.driver_busy)
        self._show(self.progress_view, view.show_progress)
        if self.busy:
            self.show_step()
        else:
            self.button.configure(text=view.button_text)
            _style_button(self.button, "primary", view.button_enabled)

    def recovery_action(self) -> tuple[str, str]:
        """The attention state's (button label, instruction), from the saved run and the core's next action."""
        next_action = self.patcher.outcome.get("next_action") if self.patcher is not None else None
        return _project_recovery_action(self.pending_runs, pending_stop=self.pending_stop, next_action=next_action)

    def _count_row(self, row: int, item: str) -> None:
        """'Label: value' with the value at the end, so five-digit counts line up."""
        label, _, value = item.rpartition(": ")
        line = ctk.CTkFrame(self.result_items, fg_color=SURFACE, corner_radius=BUTTON_RADIUS)
        line.grid(row=row, column=0, sticky="ew", pady=(0, SPACE["xxs"]))
        line.columnconfigure(0, weight=1)
        ctk.CTkLabel(line, text=label or value, text_color=INK, font=_font("body"), anchor="w").grid(
            row=0, column=0, sticky="w", padx=SPACE["sm"])
        if label:
            ctk.CTkLabel(line, text=value, text_color=INK, font=_font("button"), anchor="e").grid(
                row=0, column=1, sticky="e", padx=SPACE["sm"])

    @staticmethod
    def _show(widget: ctk.CTkBaseClass, visible: bool) -> None:
        if visible:
            widget.grid()
        else:
            widget.grid_remove()

    def show_step(self) -> None:
        index = self.step_index or 0
        # Spelled out key by key so check_ui_strings.py sees every step string.
        names = {"device": ui_text("step_device"), "apk": ui_text("step_apk"), "access": ui_text("step_access"),
                 "pull": ui_text("step_pull"), "translate": ui_text("step_translate"),
                 "install": ui_text("step_install"), "restore": ui_text("step_restore")}
        self.step_line.configure(text=ui_text("progress_step", n=index + 1, total=len(STEPS),
                                              step=names[STEPS[index][0]]))

    def poll_usb(self) -> None:
        """Read ADB transport status off the UI thread while the USB workspace is idle."""
        if not self.closing and self.target == PHONE and not self.busy and not self.driver_busy and not (
                self.usb_probe is not None and self.usb_probe.is_alive()):
            self.usb_probe = threading.Thread(target=self._read_usb_status, args=(self.work_dir,), daemon=True)
            self.usb_probe.start()
        if not self.closing:
            self.after(2000, self.poll_usb)

    def _read_usb_status(self, work: Path) -> None:
        try:
            rows = Adb(work).run("devices").splitlines()[1:]
        except (OSError, PatchError, subprocess.TimeoutExpired):
            self.messages.put(("usb-status", (work, None)))
            return
        states = [parts[1] for row in rows if len(parts := row.split()) >= 2]
        status = states[0] if len(states) == 1 else "multiple" if states else "missing"
        self.messages.put(("usb-status", (work, status)))

    def show_usb_device(self) -> None:
        if self.usb_status == "device":
            text = ui_text("usb_connected")
        elif self.usb_status == "unauthorized":
            text = ui_text("device_allow_usb_debugging")
        elif self.usb_status == "multiple":
            text = ui_text("device_one_phone_only")
        else:
            text = ui_text("device_not_connected")
        self.device_label.configure(text=text, text_color=SUCCESS if self.connected else MUTED)

    def show_driver_status(self) -> None:
        code = self.driver_result
        color = MUTED
        if self.driver_busy:
            text = ui_text("usb_driver_running")
        elif code is not None:
            key = driver_outcome(code)
            text = ui_text(key)
            if key == "usb_driver_failed":
                color = ERROR
        else:
            text = ""
        self.driver_status.configure(text=text, text_color=color)
        self._show(self.driver_status, bool(text) and not self.busy)

    def install_driver(self) -> None:
        if self.target != PHONE or self.busy or self.driver_busy or self.closing:
            return
        self.driver_busy = True
        self.show_language_card()
        self.show_start()
        threading.Thread(target=self._run_driver_installer, name="adb-driver-installer").start()

    def _run_driver_installer(self) -> None:
        try:
            code = install_adb_driver()
            self.log(f"Universal ADB Driver installer exited with code {code}.")
        except Exception:
            self.log(traceback.format_exc())
            code = -1
        self.messages.put(("driver-done", code))

    # ---------- the target choice ----------
    @property
    def pc_busy(self) -> bool:
        return self.pc_job is not None

    def show_target_card(self) -> None:
        """Mark the chosen target; the choice locks while either target works or saved phone work waits."""
        locked = self.busy or self.pc_busy or self.pending_work or self.driver_busy
        for target, button in self.targets.items():
            chosen = target == self.target
            _style_button(button, "primary" if chosen else "secondary", not locked)
            if locked and chosen:
                button.configure(border_color=DISABLED_TEXT)
        self._show(self.target_note, self.pending_work and not self.busy)

    def show_target(self) -> None:
        """Switch workspaces within the shared Windows shell."""
        pc = self.target == PC
        self._show(self.start_card, not pc)
        self._show(self.pc_card, pc)
        self.page._parent_canvas.yview_moveto(0.0)
        if self.target == PHONE:
            self.error_card.grid_remove()
        self.show_language_card()
        self.show_start()

    def choose_target(self, target: str) -> None:
        if target == self.target or self.busy or self.pc_busy or self.pending_work or self.driver_busy or self.closing:
            return
        self.target = target
        save_target(target)
        self.show_target()
        if target == PC:
            self.open_pc()

    def _force_phone(self) -> None:
        """Saved phone work comes first (DESIGN.md, ② Start): show the phone target before it."""
        if self.target != PHONE:
            self.target = PHONE
            self.show_target()

    # ---------- the PC target ----------
    def open_pc(self) -> None:
        """Load the remembered game folder or find it in the launcher's records."""
        self.pc_opened = True
        if self.pc_game is None:
            self._find_pc(None)

    def _find_pc(self, folder: Path | None) -> None:
        if self.pc_busy:
            return
        self.pc_action = "find"
        self.pc_job = threading.Thread(target=self._read_pc_folder, args=(folder,), name="pc-game-discovery")
        self.pc_job.start()
        self.show_start()

    def _read_pc_folder(self, folder: Path | None) -> None:
        root, error = PcJobController.find_game(
            folder,
            find_games=lambda: pc_edition.find_games(SETTINGS),
            resolve_game=pc_edition.resolve,
            remember_game=lambda path: pc_edition.remember_game(SETTINGS, path),
            on_log=self.log,
        )
        self.messages.put(("pc-found", (root, error)))

    def choose_game(self) -> None:
        if self.pc_busy:
            return
        start = self.pc_game or Path.home()
        chosen = filedialog.askdirectory(parent=self, title=ui_text("pc_choose_folder_title"), initialdir=str(start))
        if not chosen:
            return
        self._find_pc(Path(chosen))

    def confirm_pc_remove(self) -> None:
        # A plain dialog: Remove translation puts the saved originals back and deletes no game data.
        if Dialog.show(self, ui_text("remove_the_translation_question"), ui_text("pc_remove_confirmation"),
                       confirm=True, confirm_label=ui_text("remove_the_translation")):
            self.run_pc("restore")

    def run_pc(self, action: str, follow_up: bool = False) -> None:
        """Launch and follow the PC child from a worker; Tk receives only display events."""
        if self.pc_busy or self.busy or self.closing or self.pc_game is None:
            return
        if not follow_up:
            self.pc_result = self.pc_error = None
        self.pc_action, self.pc_follow_up = action, follow_up
        answer = self.work_dir / "pc" / "jobs" / f"{action}.json"
        self.pc_started = time.monotonic()
        self.pc_job = threading.Thread(target=self._watch_pc_job, name="pc-job-monitor",
                                       args=(action, self.pc_game, self.work_dir, answer, self.language))
        self.pc_job.start()
        self.log(f"\nPC edition: {action} on {self.pc_game} (working folder {self.work_dir})")
        self.pc_operation_line.configure(text="")
        self.pc_progress.start()
        self.show_language_card()
        self.show_start()

    def _watch_pc_job(self, action: str, game: Path, work: Path, answer: Path, language: str) -> None:
        PcJobController.watch_job(
            action,
            game,
            work,
            answer,
            language,
            start_job=pc_edition.start_job,
            read_answer=pc_edition.read_answer,
            on_log=self.log,
            on_clock=lambda ts, last_line: self.messages.put(("pc-clock", (ts, last_line))),
            on_done=lambda result, failure: self.messages.put(("pc-done", (result, failure))),
        )

    def finish_pc(self, answer: dict, error: PatchError | None) -> None:
        """Apply the child's answer, then run Check after Install and Remove translation."""
        action, seconds = self.pc_action, time.monotonic() - self.pc_started
        self.pc_job = None
        self.pc_progress.stop()
        self.show_work_dir()  # the job used the working folder's space
        ctrl = PcJobController()
        ctrl.state, ctrl.language, ctrl.version = self.pc_state, self.pc_language, self.pc_version
        ctrl.recoverable, ctrl.follow_up = self.pc_recoverable, self.pc_follow_up
        ctrl.result, ctrl.error = self.pc_result, self.pc_error
        follow = ctrl.apply_job_result(action, answer, error, seconds, on_log=self.log)
        self.pc_state, self.pc_language, self.pc_version = ctrl.state, ctrl.language, ctrl.version
        self.pc_recoverable = ctrl.recoverable
        self.pc_result, self.pc_error = ctrl.result, ctrl.error
        if follow is not None:
            self.run_pc(follow, follow_up=True)
            return
        self.show_language_card()
        self.show_start()

    def show_pc(self) -> None:
        """Rewrite the PC card in place: running, a job's result, or Check's state with its next step."""
        busy = self.pc_busy
        view = project_pc_view(
            PcWorkspaceState(
                busy=busy,
                action=self.pc_action,
                result=self.pc_result,
                game=self.pc_game,
                state=self.pc_state,
                language=self.pc_language,
                version=self.pc_version,
                recoverable=self.pc_recoverable,
                error=self.pc_error,
            ),
            language=self.language,
            blocker=self.blocker,
            app_version=APP_VERSION,
            elapsed_seconds=time.monotonic() - self.pc_started if busy else 0.0,
        )
        self.pc_heading.configure(text=view.heading)
        self.pc_detail.configure(text=view.detail)
        self.pc_game_label.configure(text=view.game_label)
        tone_colors = {"success": SUCCESS, "warning": WARNING, "muted": MUTED, "disabled": DISABLED_TEXT}
        color = tone_colors[view.state_tone]
        if view.result_kind == "failed":
            self.pc_result_label.configure(text=view.result_text, text_color=ERROR, fg_color=ERROR_SURFACE)
        elif view.result_kind in ("added", "removed"):
            self.pc_result_label.configure(text=view.result_text, text_color=SUCCESS, fg_color=SUCCESS_SURFACE)
        self._show(self.pc_result_label, view.result_kind is not None)
        self.pc_heading.configure(text_color=WARNING if view.attention_heading else INK)
        self._show(self.pc_heading, view.show_heading)
        fill = SUCCESS_SURFACE if color == SUCCESS else WARNING_SURFACE if color == WARNING else SUBTLE
        self.pc_state_label.configure(text=view.state_text, text_color=color, fg_color=fill)
        self._show(self.pc_state_label, view.show_state_label)
        self._show(self.pc_checklist, view.show_checklist)
        self._show(self.pc_actions, view.show_actions)
        self._show(self.pc_progress_view, view.show_progress)
        self.pc_install_button.configure(text=view.install_text)
        _style_button(self.pc_install_button, "primary", view.install_enabled)
        _style_button(self.pc_check_button, "secondary", view.check_enabled)
        _style_button(self.pc_remove_button, "secondary", view.remove_enabled)
        _style_button(self.pc_game_button, "secondary", view.game_enabled)
        _style_button(self.pc_folder_button, "secondary", view.folder_enabled)
        if view.show_progress:
            self.pc_elapsed_line.configure(text=view.elapsed_line)
        if view.error_text is not None:
            self.error_text.configure(text=view.error_text)
            self.error_card.grid()
        else:
            self.error_card.grid_remove()
        self._show(self.error_save, True)
        self.error_text.grid_configure(pady=(SPACE["xxs"], 0))
        self._show(self.save_log_button, view.show_save_log)

    # ---------- working folder ----------
    def settings_available(self) -> bool:
        """Use the durable registry, even when another working folder was selected."""
        try:
            pending = discover_pending_runs(self.work_dir)
            if pending:
                raise PatchError("error_run_pending", detail=pending[0]["root"])
        except PatchError as error:
            self._force_phone()
            self.finish("failed", error)
            return False
        return True

    def choose_folder(self) -> None:
        if self.busy or self.pc_busy or not self.settings_available():
            return
        chosen = filedialog.askdirectory(parent=self, title=ui_text("choose_folder_title"),
                                         initialdir=str(self.work_dir if self.work_dir.exists() else self.work_dir.parent))
        if not chosen:
            return
        path = Path(chosen)
        # Keep the data in its own subfolder so the user's folder is never cluttered or cleaned up.
        if path.name != "HOK ACE Patcher Data":
            path = path / "HOK ACE Patcher Data"
        self.work_dir = path
        save_work_dir(path)
        if self.target == PC and self.pc_game is not None:
            # The saved result belongs to the working folder that supplied the receipts.
            self.pc_state = self.pc_language = self.pc_version = None
            self.pc_recoverable = False
            self.pc_result = self.pc_error = None
        self.show_work_dir()
        self.show_language_card()
        self.show_start()

    def save_log(self) -> None:
        chosen = filedialog.asksaveasfilename(parent=self, title=ui_text("save_log_for_help"),
                                              defaultextension=".txt", initialfile="hok-ace-patcher-log.txt",
                                              filetypes=[("*.txt", "*.txt")])
        if not chosen:
            return
        try:
            Path(chosen).write_text(self.log_view.get("1.0", "end"), encoding="utf-8")
        except OSError as error:
            self.log(str(error))
            return
        self.log(ui_text("log_saved", path=chosen))

    # ---------- thread-safe UI interface used by Patcher ----------
    def log(self, line: str) -> None:
        self.messages.put(("log", line))

    def set_step(self, key: str, state: str, detail: str = "") -> None:
        self.messages.put(("step", (key, state, detail)))

    def set_device(self, text: str, connected: bool) -> None:
        self.messages.put(("device", (text, connected)))

    def run_event(self, event: dict) -> None:
        self.messages.put(("event", dict(event)))

    def _cancel_dialogs(self) -> None:
        self.ui_cancel.set()
        for child in self.winfo_children():
            if isinstance(child, Dialog):
                child.destroy()

    def _wait_ended(self) -> PatchError:
        """Why a UI wait ended early: Stop safely, or Close keeping the action for the next open."""
        if self.stopping:
            return PatchError("error_cancelled")
        return PatchError("error_close_preserved")

    def _on_ui(self, func):
        done = threading.Event()
        box = {}

        def call():
            try:
                if not self.ui_cancel.is_set():
                    box["value"] = func()
            except Exception as error:
                box["error"] = error
            finally:
                done.set()

        self.messages.put(("call", call))
        while not done.wait(0.1):
            if self.ui_cancel.is_set():
                self.patcher.control_boundary()
                raise self._wait_ended()
        if self.ui_cancel.is_set():
            self.patcher.control_boundary()
            raise self._wait_ended()
        if "error" in box:
            raise box["error"]
        return box.get("value", False)

    def ask(self, title: str, message: str, danger: bool = True) -> bool:
        # Only first setup's data-loss consent asks; it is never a routine patch confirmation.
        self.run_event({"state": "waiting", "next_action": "setup_consent", "detail": ui_text("waiting_setup_consent")})
        return self._on_ui(lambda: Dialog.show(self, title, message, confirm=True, danger=danger))

    def wait_user(self, title: str, message: str) -> None:
        # An actual download wait: its one action names what it confirms.
        self.run_event({"state": "waiting", "next_action": "downloads_finished",
                        "detail": ui_text("waiting_downloads_detail")})
        self._on_ui(lambda: Dialog.show(self, title, message, confirm_label=ui_text("downloads_finished")))

    # ---------- event loop ----------
    def pump(self) -> None:
        # Yield to input and repaint even if workers keep the queue continuously full.
        deadline = time.monotonic() + 0.012
        delay = 1
        try:
            while time.monotonic() < deadline:
                kind, value = self.messages.get_nowait()
                if kind == "log":
                    self.log_view.configure(state="normal")
                    self.log_view.insert("end", value + "\n")
                    self.log_view.see("end")
                    self.log_view.configure(state="disabled")
                elif kind == "pc-clock":
                    observed, line = value
                    self.pc_elapsed_line.configure(text=ui_text("pc_elapsed", elapsed=_elapsed(observed - self.pc_started)))
                    if line:
                        self.pc_operation_line.configure(text=line if len(line) <= 110 else line[:109] + "…")
                elif kind == "pc-found":
                    root, error = value
                    self.pc_job = None
                    if error is not None:
                        self.pc_result = ("failed", 0.0)
                        self.pc_error = error if isinstance(error, PatchError) else PatchError("pc_engine_failed", detail=error)
                    elif root is not None and self.target == PC and not self.busy:
                        self.pc_game, self.pc_state, self.pc_language, self.pc_version = root, None, None, None
                        self.pc_recoverable = False
                        self.pc_result = self.pc_error = None
                    self.show_start()
                elif kind == "pc-done":
                    self.finish_pc(*value)
                elif kind == "step":
                    key, state, self.step_detail = value
                    self.operation_line.configure(text=self.step_detail)
                    index = [step for step, _ in STEPS].index(key)
                    if state == "active":
                        self.step_index = index
                        self.progress.configure(mode="indeterminate")
                        self.progress.start()
                        self.show_step()
                    elif state in ("done", "skipped"):
                        self.progress.stop()
                        self.progress.configure(mode="determinate")
                        self.progress.set((index + 1) / len(STEPS))
                elif kind == "device":
                    text, connected = value
                    self.connected = connected
                    self.device_label.configure(text=text)
                elif kind == "usb-status":
                    work, status = value
                    if (self.target == PHONE and not self.busy and not self.driver_busy and work == self.work_dir
                            and (status != self.usb_status or self.connected != (status == "device"))):
                        self.usb_status = status
                        self.connected = status == "device"
                        self.show_usb_device()
                        self.show_start()
                elif kind == "driver-done":
                    self.driver_busy = False
                    self.driver_result = value
                    self.show_language_card()
                    self.show_start()
                elif kind == "event":
                    previous = self.run_state
                    self.run_state = value
                    done, total = value.get("bytes_done"), value.get("bytes_total")
                    detail = value.get("detail") or self.step_detail
                    if isinstance(done, int) and isinstance(total, int) and total > 0:
                        self.progress.stop()
                        self.progress.configure(mode="determinate")
                        self.progress.set(min(1, done / total))
                        detail = ui_text("progress_bytes", done=_size(done), total=_size(total))
                    elif isinstance(value.get("items_done"), int) and value.get("items_total", 0) > 0:
                        self.progress.stop()
                        self.progress.configure(mode="determinate")
                        self.progress.set(value["items_done"] / value["items_total"])
                        detail = ui_text("progress_items", done=value["items_done"], total=value["items_total"])
                    elif self.busy:
                        if isinstance(done, int):
                            detail = ui_text("progress_bytes_read", done=_size(done))
                            if rate := value.get("bytes_per_second"):
                                detail = ui_text("progress_bytes_rate", done=_size(done), rate=f"{rate / 1024**2:.1f}")
                        self.progress.configure(mode="indeterminate")
                        self.progress.start()
                    if value.get("next_action") == "connect_saved_phone":
                        detail = ui_text("connect_saved_phone")
                    elif value.get("reason") == "transient_retry":
                        detail = ui_text("retrying_saved_action")
                    self.operation_line.configure(text=detail)
                    if not value.get("bytes_per_second") or previous.get("next_action") != value.get("next_action"):
                        self.show_start()
                elif kind == "control":
                    if isinstance(value, Exception):
                        self.closing = False
                        self.log(str(value))
                        self.operation_line.configure(text=ui_text("control_save_failed"))
                    elif value:
                        self.stop_saved = self.stopping
                        self.stop_button.configure(text=ui_text("stopping_safely") if self.stopping else ui_text("closing_safely"))
                        self.operation_line.configure(text=ui_text("waiting_operation_boundary"))
                    self.show_start()
                elif kind == "call":
                    value()
                elif kind == "done":
                    self.finish(*value)
        except queue.Empty:
            delay = 100
        if self.closing and not self.busy and not self.driver_busy and not any(t.is_alive() for t in self.control_threads):
            if self.worker_thread is None or not self.worker_thread.is_alive():
                self.destroy()
                return
        self.after(delay, self.pump)

    def confirm_remove(self) -> None:
        # A plain dialog: removing writes the original files back and deletes no game data.
        if Dialog.show(self, ui_text("remove_the_translation_question"), ui_text("remove_confirmation"),
                       confirm=True, confirm_label=ui_text("remove_the_translation")):
            self.start(remove=True)

    def discover_saved_work(self) -> None:
        """Show saved work at startup and leave dispatch to the player."""
        if self.busy or self.closing:
            return
        if self.driver_busy:
            self.after(250, self.discover_saved_work)
            return
        try:
            pending = discover_pending_runs(self.work_dir)
            self.pending_runs = pending
            self.pending_work = bool(pending)
            if pending:
                self._force_phone()
            if len(pending) == 1 and pending[0]["kind"] == "authorized":
                saved = pending[0]["record"]
                self.work_dir = Path(pending[0]["root"])
                self.language = saved["language"]
                set_interface_language(self.language)
                self.retext()
                self.show_work_dir()
                self.show_language_card()
                self.show_start()
            elif pending:
                self.finish("failed", PatchError("error_run_pending", detail=pending[0]["root"]))
            elif self.target == PC and not self.pc_opened:
                self.open_pc()
        except PatchError as error:
            self.pending_work = True
            self._force_phone()
            self.finish("failed", error)

    def main_action(self) -> None:
        """② Start's primary button: the recovery action while saved work is unresolved, otherwise Start."""
        if self.pending_work:
            self.recover()
        else:
            self.start()

    def recover(self) -> None:
        """Dispatch the saved action's recovery or continuation; never a fresh patch while recovery is unresolved."""
        if self.busy or self.closing:
            return
        try:
            pending = discover_pending_runs(self.work_dir)
        except PatchError as error:
            self.finish("failed", error)
            return
        self.pending_runs, self.pending_work = pending, bool(pending)
        if not pending:
            # Resolved since the screen was drawn: back to safe idle; Start stays the player's own choice.
            self.result = None
            self.show_language_card()
            self.show_start()
            return
        record = pending[0].get("record") or {}
        # Core re-reads the record under its locks and never falls through to a fresh patch.
        self.start(remove=record.get("action") == "remove", recovery_only=True)

    def confirm_discard_missing(self) -> None:
        """Ask before dropping a saved-run registry entry whose working folder is gone."""
        if self.busy or self.closing or self.driver_busy:
            return
        if not Dialog.show(
            self,
            ui_text("abort_saved_work_question"),
            ui_text("abort_saved_work_confirmation"),
            confirm=True,
            danger=True,
            confirm_label=ui_text("abort_saved_work"),
        ):
            return
        try:
            removed = discard_missing_runs()
        except PatchError as error:
            self.finish("failed", error)
            return
        for root in removed:
            self.log(f"Aborted missing saved work record: {root}")
        self.result = None
        self.pending_stop = False
        try:
            pending = discover_pending_runs(self.work_dir)
        except PatchError as error:
            self.pending_runs = []
            self.pending_work = True
            self.finish("failed", error)
            return
        self.pending_runs = pending
        self.pending_work = bool(pending)
        if pending:
            self.discover_saved_work()
            return
        self.show_work_dir()
        self.show_language_card()
        self.show_start()

    def start(self, remove: bool = False, *, recovery_only: bool = False) -> None:
        if (self.busy or self.driver_busy or self.closing
                or self.worker_thread is not None and self.worker_thread.is_alive()):
            return
        self.removing = remove
        self.busy = True
        self.stopping = self.pending_stop
        self.stop_saved = False
        self.ui_cancel.clear()
        self.run_state = {}
        self.result = None
        self.step_index = 0
        self.progress.set(0)
        self.patcher = Patcher(self, self.work_dir, self.language, remove=remove,
                               retry=self.pending_work, recovery_only=recovery_only)
        if self.pending_stop:
            self.patcher.queue_control(stop=True)
        _style_button(self.stop_button, "secondary", not self.pending_stop)
        self.stop_button.configure(text=ui_text("saving_stop_request") if self.pending_stop else ui_text("stop_safely"))
        self.show_language_card()
        self.show_start()
        self.worker_thread = threading.Thread(target=self.worker, name="patch-worker", daemon=False)
        self.worker_thread.start()

    def worker(self) -> None:
        kind, value = UsbJobController.execute_run(
            self.patcher,
            count_translated=count_translated,
            count_untranslated_text=count_untranslated_text,
            count_untranslated_graphics=count_untranslated_graphics,
            nothing_to_recover=NOTHING_TO_RECOVER,
            on_log=lambda trace: self.messages.put(("log", trace)),
        )
        self.messages.put(("done", (kind, value)))

    def finish(self, kind: str, value: object) -> None:
        self.busy = False
        self.progress.stop()
        self.result = (kind, value)
        if kind in {"cancelled", "added", "removed"}:
            self.pending_stop = False
        if kind == NOTHING_TO_RECOVER:
            # Resolved before the claim: no game file was touched; back to idle with one line saying so.
            self.result = None
            self.log(ui_text("nothing_left_to_recover_click"))
        elif kind == "failed":
            self.log(f"\nFAILED: {value or 'unexpected error'}")
        elif kind == "cancelled":
            self.log("\nSTOPPED: consistency verified")
        elif kind == "added":
            self.log("\nSUCCESS: {} text tables and {} images applied, {} text tables and {} images skipped"
                     .format(*value))
        else:
            self.log(f"\nSUCCESS: translation removed, {value} original game files restored")
        try:
            self.pending_runs = discover_pending_runs(self.work_dir)
            self.pending_work = bool(self.pending_runs)
        except PatchError:
            self.pending_runs = []
            self.pending_work = True
        if not self.pending_work and self.patcher is not None and self.patcher.run_owner is None:
            # Stop before selecting/authorizing a phone dispatched no game mutation.
            self.pending_stop = False
        self.show_work_dir()
        self.show_language_card()
        self.show_start()

    def _request_control(self, *, stop: bool = False, close: bool = False) -> None:
        patcher = self.patcher
        patcher.queue_control(stop=stop, close=close)
        def save():
            try:
                durable = patcher.request_control(stop=stop, close=close)
                self.messages.put(("control", durable))
            except Exception as error:
                self.messages.put(("control", error))
        thread = threading.Thread(target=save, name="patch-control", daemon=False)
        self.control_threads.append(thread)
        thread.start()

    def stop_safely(self) -> None:
        if not self.busy or self.stopping or self.closing:
            return
        self.stopping = True
        self.pending_stop = True
        _style_button(self.stop_button, "secondary", False)
        self.stop_button.configure(text=ui_text("saving_stop_request"))
        self._request_control(stop=True)
        self._cancel_dialogs()

    def close(self) -> None:
        if self.pc_busy:
            # A PC job cannot stop part-way and its answer is read here: the player waits for it.
            Dialog.show(self, ui_text("pc_close_wait_title"), ui_text("pc_close_wait"))
            return
        if self.closing:
            return
        self.closing = True
        if self.busy:
            _style_button(self.stop_button, "secondary", False)
            self._request_control(close=True)
            self._cancel_dialogs()
            self.show_start()
        elif not self.driver_busy and not any(t.is_alive() for t in self.control_threads):
            self.destroy()


class LogStream:
    """File-like sink so print() inside the translation runtime works in a windowed exe."""

    def __init__(self, app: App):
        self.app = app

    def write(self, text: str) -> int:
        for line in text.rstrip().splitlines():
            self.app.log("  " + line)
        return len(text)

    def flush(self) -> None:
        pass


def run_gui() -> None:
    """Launch the Tk desktop window."""
    try:
        # Own taskbar identity so Windows shows our icon instead of the Python one.
        ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("HOKAce.EnglishPatcher")
    except Exception:  # noqa: BLE001 - the taskbar icon is cosmetic and never stops the app
        pass
    load_fonts()
    ctk.set_appearance_mode("light")
    app = App()
    sys.stdout = sys.stderr = LogStream(app)
    app.mainloop()
