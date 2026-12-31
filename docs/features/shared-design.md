---
feature: shared-design
status: built; Android phone-checked, Windows checked from source; Flutter cutover shared UI phone- and PC-install-checked; Remove translation menu visibility and language note parity checked in Flutter tests 2026-12-18
updated: 2026-12-31
branch: master
---

# One design for both patchers

> **Release status (2026-12-18):** The unified Flutter app ([Flutter cutover](flutter-cutover.md)) is now the primary Windows and Android release, while the legacy Python and Kotlin apps ship alongside the first Flutter release as fallback downloads.

## English interface copy

The English instructions, consent dialogs, and recovery messages use ASD-STE100 Issue 9
writing rules. See [Product](../../PRODUCT.md#brand-commitments) for the copy rules.
On Android, entries with a `source` field accept an exact worker message from a saved run and
show the current localized text. Keep those source messages stable when you revise display text.
The 2026-12-13 copy pass revised 167 entries. The shared catalog, Windows controls and saved-run
checks, and Android unit tests passed. The Android emulator layout check passed at font scale
1.0 in both languages. The final build passed the focused menu and download-flow probes.

The follow-up pass puts multi-step instructions in numbered lists and groups related information
in short paragraphs. In dialogs, put the effect on game data before the steps that follow.

The Indonesian pass revised 126 entries using the same structure. Use Indonesian command forms and the
displayed Indonesian button labels. Keep names from the game and Android settings as shown there.

## Stitch revamp

The current unified Flutter layout is documented in [Design](../../DESIGN.md) and summarized under
[Flutter shared widgets (2026-12-18)](#flutter-shared-widgets-2026-12-18) below. In the earlier
pre-cutover native Stitch build (2026-12-10), Android grouped setup under the status and stacked
matching floating buttons at the bottom trailing edge, with a masthead showing the supplied white
mark, gradient wordmark, and three-dot menu (Technical tools, Free up space, Check for updates,
Remove translation, and Report to Discord, plus an update badge). The status and setup cards used
a borderless gradient, and both Windows targets used a shared masthead, responsive status/setup
workspace, and full-width activity panel. The Flutter cutover retains the masthead branding,
borderless Android tonal sweep, and responsive workspace while moving Android actions inside the
status cards and sharing the gradient backdrop across both platforms.

On 2026-12-10, all nine focused UI probes passed on Android 16 at 320 dp width, including
English and Indonesian labels, the floating action, badge and menu routing, independent log
scrolling, and unchanged text across identical status polls. The refresh also reuses a single
set of recovery journal reads per poll. The emulator frame sample was too small for a
before-and-after scroll benchmark.

The connected Xiaomi on Android 12 showed the startup badge, all four menu entries and
the floating Start action. The body moved during the swipe test while both controls stayed
pinned. One sample of 154 frames had a 13 ms 95th percentile in `gfxinfo`. The prior
release was not measured on this phone.

The download-wait layout probe passed on a USB-connected Redmi Note 9 Pro (Android 15).
Open game, Downloads finished and Stop safely shared the floating style and stacked at
the trailing edge in that order. The probe rendered the wait state with inert actions.

### Flutter shared widgets (2026-12-18)

The Flutter cutover app shares its surface cards, status pills, notice banners, responsive two-column
layout, segmented controls, choice tiles, language selector, dialogs, folder field, log box,
activity card, and progress widgets from `flutter/lib/src/ui/shared/` between the PC and Android
workspaces (and the USB and shell surfaces where the same control applies). Existing widget keys,
labels, semantics, and tests are preserved. Android provider-readiness and guide projection lives in
the pure `flutter/lib/src/android/android_view_model.dart` with callbacks, keeping the Flutter widget
layer separate from platform and Rust calls. The Flutter test suite covers the projection and shared
widget behavior; the live PC and Android runs are recorded in
[the 2026-12-18 acceptance evidence](../evidence/2026-12-18-flutter-live-acceptance.md).

The activity logs of the PC, USB and Android screens come from one class, `ActivityLog`
(`flutter/lib/src/shared/activity_log.dart`, 2026-12-31). Every line reads `HH:MM:SS  message`, the format that the
Android worker saves in `worker-state.json`. A run begins with `Started: <action>` and ends with one of `Finished in`,
`Failed after` or `Stopped after`, the time it took, and the detail. While the player downloads or answers, the run is
paused, not over: the log says `Waiting after` and `Continued`, and the clock that `ActivityLog` owns stands still. On
Android the worker saves the lines and the time worked (`worked_ms`) with the wait, so reopening the
app refills both: a running worker keeps ticking, a wait stands still, a run whose process died goes on, and an ended
one shows its saved lines. Free up space names the run that waits for it `paused_run`, not `run`, so a failed cleanup
spends none of that run's retries. The cards that follow an Android run keep its log in a **Patching activity** row, closed
unless the run failed. The log is in English in both interface languages. The
USB patcher names each step as it starts, and takes the lines for preparing the APKs and building the translation from
the Android worker's own constants (`WorkerStep` in `worker_status.rs`). Change a line there, not in one route.

The desktop shell centers content at `maxWidth: 1200` with 16 px outer gutters (filling the default
`1040 × 660` client area edge-to-edge like the Tk build while keeping ultrawide monitors readable).
The Android shell adapts cleanly across phone and wide viewports, keeping actions inside the status
cards (a 3:2 status+setup grid when idle/setup is visible at ≥740 logical px, and a single column
while running), and side-by-side `AceResponsiveTwoColumn` cards share the tallest card's height
while their bottom actions stay aligned.

The Flutter Android masthead three-dot overflow menu has Free up space, Check for updates, Remove
translation (only while a pristine delta is held, matching the legacy Kotlin menu), Send log,
Report to Discord
(`https://discord.gg/GczA2RfVg`), and GitHub source
(`https://github.com/halixm-dev/hok-ace-patch`). The Windows
desktop masthead shares the same three-dot overflow menu pattern (Check for updates, Send log, Report to Discord, GitHub source), gold update
dot badge, and update prompt card below the masthead across both Windows PC and Android USB targets.
The same Send log is on Android's stop and emergency cards and its launcher shortcut, and on the error, saved
work and activity cards on Windows. It replaced *Save log for help*: no build writes the log to a file any
more. It is one shared dialog
(`ace_send_log.dart`): it says what the log holds and that other people can read it, asks what went wrong,
posts the log to the patcher's Discord server through the [log relay](../../tools/log_relay/README.md) only after the player taps
Send, and shows the code that names it there. A build that does not know the relay leaves every Send log out. The
channel is not private, so the player's Android ID is masked on a phone, and the Windows user name and the PC's
name are masked on Windows. Both mask phones and addresses with `maskPhones` (`patcher_log.dart`), because the trace
also names every phone that offers wireless debugging on the same Wi-Fi. A serial number becomes `phone-1` wherever
the log says it: in adb's device list and errors, in run records, and in names such as
`adb-<serial>-<6 characters>._adb-tls-connect._tcp`. A private IPv4 address, or any IPv6 address but loopback and
multicast, becomes `address-1`. A phone or address keeps its label through one log but not into the next, and its port
and connection state stay. Version numbers look like IPv4 addresses, so a public IPv4 address stays unless adb
or mDNS names a phone by it, and so does a `10.` number after a version word. The record Android keeps of a native crash is
sent as base64, which is not masked. The Android log
leads with `DiagnosticReport.kt`: the phone, when it started and its memory, the game app's version, why Android ended
the patcher before, and the app's own logcat. The latest runs' journals and metrics, the trace and the last worker
state follow. The trace also holds why Android ended the game before each action (`GameExits.kt`), which only the
shell worker may read. The Rust bridge logs warnings and errors only, so its JNI calls do not fill the logcat.
The Windows log (`desktop_log.dart`) has the same layout: the PC and its memory, Windows' own records of the
patcher or the game crashing or hanging, the game folder's version and packages, the latest runs' records, and
`logs/patcher.log` from the patcher's state folder. Its times read `2026-12-31 16:20:25.123 +0700`, as in Android's trace.
That file is written line by line and kept to about 2 MB, so
it still holds what happened before a patcher that closed by itself: each step, error keys, a memory reading
every 15 seconds of work, and `Opened` and `Closed`. An `Opened` with no `Closed` before the next one suggests that
the patcher did not close normally; [Read a crash](../runbooks/read-a-crash.md) says how to check. Both platforms build sections, read run records and post to the relay with
`patcher_log.dart`. A gold dot badge, updated accessibility label, and
warning-colored `Update available` menu text mark an available update (avoiding `accentGold` for text
on light surfaces), and the Check for updates item updates its label dynamically while checking or
when an update is available. Card headings state the status; there are no stage pills (2026-12-30).

The Flutter Android Space freed result card uses the pre-cutover heading, kept/removed summary,
decimal Freed and Free now amounts rendered in shared `AceMetricRow` white tiles (matching USB
result count rows), and Start action. Free up space during a storage wait shows the freed amount on
the storage wait card, and Space freed posts no completion notification.

Both Windows (PC/USB/fallback) and Android share `AceShellBackdrop` (the indigo gradient with the
208×208 top-right white logo watermark at 15% opacity) and `AceMasthead` (34 px max-height wordmark
anchor, single quiet 12 px gold community/version subtitle, plus the dark translucent
segmented target switch on Windows with a white selected tab + `ink` text and muted unselected tab).
The previous Windows icon (`resources/icon.ico`) and Android adaptive launcher icon XML/artwork are
restored, and `flutter_ui` (`hokace-devtools`) syncs and `--check`s the two UI branding PNGs into
`flutter/assets/branding/` (tracked in git for clean checkouts). The Android adaptive launcher icon
artwork lives under `flutter/android/app/src/main/res/drawable-nodpi/` (copied from the old app).
Neutral `AceSurfaceCard`s are flat `card` with a fine `cardEdge` border on both platforms. PC and USB `AceLanguageSelector` controls share
`minButtonHeight: 40` and `twoColumnBreakpoint: 320` (sitting side-by-side at `1040 × 660`), while
Android uses radio `AceChoiceTile` styling (preserving `android-language-en` and
`android-language-id`). `AceFolderField` places the muted label above a single aligned row of white
path box + `Choose`/`Change` button; `AceProgressBar` uses 8 px pill-rounded `panelBottom` on
`surfaceSubtle`; `AceActivityCard` and `AceLogBox` share a fine `cardEdge` border, scrollbar
across PC and USB (with a bounded ~180 px running log on Android); dialogs
are capped at `maxWidth: 440` with normalized padding and `Cancel` before the destructive action;
consent checkboxes sit in white `surface` rounded rows; and completed/space-freed result notes use
`AceNoticeBanner`. `AceStatusPill` shows only the measured PC state, such as `Installed: English`.

#### UI/UX tidiness pass (2026-12-18)

A cross-platform Flutter UI/UX polish pass aligned Android, PC, and USB around one calm hierarchy. The
2026-12-30 pass below replaced its status pills, tonal sweep, and log placeholder.

- **Masthead & navigation:** Combined masthead community and version metadata into one 12 px gold
  `label` subtitle (`COMMUNITY PATCHER · V{version}`) beneath the 34 px wordmark anchor (removing
  the separate large version line), and replaced the inverted dark-on-dark Windows target switch
  with a translucent dark segmented pill (white selected tab + `ink` text).
- **Status, surfaces & action hierarchy:** Replaced orphaned `03 /` Android stage pills with clean
  unnumbered `status_*` strings, eliminated pink-on-amber pill clashes with crisp white pills on
  `warningSurface` cards, restored Android's borderless white→lilac→blue tonal sweep on neutral
  cards, moved result counts and Space freed amounts into shared `AceMetricRow` white tiles, and
  enforced a strict 3-tier button hierarchy (`FilledButton` primary, `OutlinedButton` secondary,
  `TextButton` tertiary/utility/destructive escape).
- **Cross-target parity & responsiveness:** Aligned PC/USB grid gutters (`16 px`), card header
  rhythm, compact single-row `AceFolderField`s, `AceLanguageSelector` (`40 px` height, `320 px`
  two-column breakpoint), 8 px pill-rounded `AceProgressBar`s, bordered scrollable `AceLogBox`es
  (with PC/USB placeholder parity and a bounded ~180 px Android running log), desktop
  `maxWidth: 1200` centering, `maxWidth: 440` dialogs with normalized padding, and white inset
  consent checkbox rows.
- **Verification expectations:** After UI or string updates, run
  `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui -- --check`,
  `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin research_checks -- check_ui_strings`,
  `flutter analyze`, `flutter test`, and regenerate screenshots via `tools/capture_ui_screenshots.ps1` for visual
  review.

#### Deslop pass (2026-12-30)

The rendered gallery was checked against `DESIGN.md` and the `deslop-ui` skill. Widget tests and the
gallery cover the result; it has not run on a phone or a real Windows install.

- **Defects:** the selected language is readable while locked, the target switch and menu sit at the
  masthead's right edge, folder buttons match their path box, and a failed start no longer reads *Ready*.
- **Android ready card:** it had shown only the word *Setup*. It now gives the before-Start instruction
  (`ready_before_start`): finish the downloads and close the game. The running card says to keep it
  closed. The unused
  `ready_before_start_root` is gone.
- **Emphasis:** one filled button per view (the update card's download action is now outlined),
  *Remove translation* is neutral and sits beside the primary action on USB as on PC, and *Game does not
  open?* is a neutral card because it shows whenever recovery files exist.
- **Copy:** each fact shows once, labels and USB stages use sentence case, and *Delete data and
  reinstall* replaces *Continue* on the USB reinstall dialog. Low free space on a drive now says how
  much the patcher needs.
- **Hidden when not needed:** *Install Universal ADB Driver* shows only while ADB runs and sees no phone.
- **Design rules changed:** `DESIGN.md` had required several patterns the pass set out to remove. Android
  cards lost their white→lilac→blue gradient and now match the Windows cards. The status pills that
  repeated the heading (`Done`, `In progress`, `Needs attention`, `SUCCESS`, `FAILED`) are gone; the
  heading carries the state, green when verified and amber when the player must act. The Android
  notification title is `HOK ACE Language Patcher`. The page gradient, wordmark, white mark, and the
  `COMMUNITY PATCHER · V{version}` subtitle stay as the brand (the user's choice).
- **Removed strings:** 25 unused keys, including the numbered `01_*`–`03_*` labels that only the
  retired Kotlin app used.
- **Extra text removed:** the language notes, the empty-log placeholder, *Read the error below*, the
  free-space line when space is sufficient, the engine line under the PC progress bar, and the summary
  line that repeated a counted result are gone. Most card details are now one or two sentences. The
  target switch gives its locked reason in a tooltip. A game that another patcher translated still gets
  the clear-data steps from the error that stops the run. Consent, data-loss, login, and privacy
  text was shortened, but every fact in it stays.

#### UI review fixes (2026-12-30)

A review against `DESIGN.md` and the `ui-ux-pro-max` skill found ten defects. Widget tests and the
rendered gallery cover the fixes; none has run on a phone, with a screen reader, or in a Windows build.

- **Hidden errors:** the re-download wait, storage wait, result, and space-freed cards now show
  `lastError` above their buttons. Before, a failed *Open game* on the re-download card showed nothing.
- **Log scrolling:** the elapsed clock returned the running log to its end every second, even during a
  drag, and the PC log never moved. `AceLogBox` now follows new lines on all three targets until the player
  scrolls back, and again once they return to the end.
- **Log between jobs:** one patch starts two workers, prepare and patch, and the second start cleared the
  Android log. The log now clears only when a new run starts, even when Android first refuses that start.
- **Choice tiles:** `AceChoiceTile` paints its fill with `Ink`. The former `Container` covered the press
  and focus colors.
- **Dialogs:** every dialog scrolls. At 200% text on a 360 × 640 screen, the Remove translation message
  had lost its last sentence.
- **Current step on Android:** the worker already saved its step in `worker-state.json`, but the Flutter port
  had dropped the Kotlin app's display of it. The running card reads the record every two seconds and shows
  its name, *Build translation*. An action shows no step until its first line, and recovery has none.
  The line has no step number on Android or USB: a patch that finds no file to write skips *Write
  translation*, and a number then looked like a fault.
- **Reason for a stop:** *Work stopped* on PC and USB was an empty card with the cause in a second card below.
  The cause and *Send log* are now in the status card. `AceErrorCard` and the `error_details` string are gone.
- **Reinstall consent:** the USB dialog has the two Android checkboxes, and both platforms give the
  1.7–2.7 GB download.
- **Keyboard focus:** focus changed a button's fill by about 1.2:1. It now adds a 2 px border above 3:1.
- **Screen readers:** card titles are headings on every target, and Android announces its status, step, and
  errors.

## Original design report (2026-10-23)

Both patchers now follow one design, taken from the rendered wxq.qq.com page and recorded in
`DESIGN.md`. They read the same colours, corners, spacing and type from `resources/ui/theme.json`, the
same fonts from `resources/fonts/` (Barlow and Barlow Condensed, OFL), and every user-facing string from
`resources/ui/strings.json` in English and Indonesian. The home screen is one column on both: hero,
① Language, ② Start, the warning or error card, the log, then the footer. ② rewrites itself in place
for each state, and while work runs it shows a bar and "Step N of M · <step>". The interface follows the
language choice on both patchers.

The 98 Indonesian strings marked `"draft": true` in `strings.json` have not been reviewed by a native
speaker. Ticket 01 was closed with that review still owed. The drafts include the Windows patcher's
interface and its 20 error messages (`error_*`, `clear_game_data`, `use_other_patcher`).

| what landed | where |
|---|---|
| the design and its tokens | `DESIGN.md` (front matter), `resources/ui/theme.json` |
| the shared strings and their check | `resources/ui/strings.json`, `tools/research/check_ui_strings.py` |
| fonts and licence | `resources/fonts/`, listed in `android/native/THIRD_PARTY.md` |
| Android: theme, fonts and strings from the shared files | Gradle `stageUiResources`, `UiText` |
| Android: ① Language, ② states, cards, footer, recovery grouping | `GuidedHome`, `PanelDialog`, `FooterRow` |
| Android: progress reports its step (six steps) | `WorkerStep`, `PatchWorkerService.show`, `UiText.step` |
| Windows: theme, fonts, single column, ② states, ① Language | `app/hok_patcher.py` |
| Windows: interface language, dialogs, device hints, errors from the strings file | `patcher_core.ui_text`, `set_interface_language`, `PatchError(*keys, **values)` |
| Windows: no builder DLLs in the exe | `app/build_exe.py` (2.6 MB smaller) |

### Verification

| check | result |
|---|---|
| `tools/research/check_ui_strings.py` | 275 strings, each in en and id; both patchers resolve to them. It also fails a Windows `PatchError` raised with text instead of keys |
| `InterfaceProbeTest`, `GuidedHomeProbeTest`, `HomeStatesCaptureTest` on the Redmi Note 9 Pro (Android 15) | pass at font scale 1.0 and 2.0 in both languages; all 52 captures of the brief's 13 states looked at (`docs/lab-notebook.md`, 2026-10-20) |
| `testDebugUnitTest`, `assembleDebug`, `assembleDebugAndroidTest` | pass |
| one Indonesian patch on the phone (patcher 1.6.1.12) | ② read "Langkah N dari 6 · <step>" through all six steps; 389 text tables and 398 images applied, 1 text table skipped; the game reached its login screen in Indonesian |
| `/impeccable critique` of the Android home screen | 29/40, up from 26/40; its three P2s were then fixed |
| Windows states and dialogs, driven from source and screenshotted | every state and both dialog kinds at 100 % in English, the main states at 150 % (CTk scaling) in Indonesian |
| `build.bat`, then `--selftest` on the 20261017 dump | `ok: true` in English and Indonesian; the exe opens its main window |
| `tools/research/check_windows_repatch.py` | 14 tests pass |

The Windows patcher has not been run against a phone with this design, and its 150 % check used
CustomTkinter's scaling rather than Windows display settings.

### Journey

- **Tickets 03, 04 and 07** (restyle each patcher whole, Android progress) were split into vertical
  slices 08 to 16 and closed as `wontfix`.
- **The Android step list** became six steps, not the Windows seven: verification is not a step of
  its own, because each install already checks the installed app. Recovery, first setup and Free up
  space keep their own wording and show no count.
- **The footer at font scale 2.0** broke labels inside words ("Technic|al tools"). `FooterRow` now
  stacks the three text buttons when a label's longest word does not fit; the brief and `DESIGN.md`
  were amended to allow it.
- **The critique's P2s**: ②'s eyebrow now follows the state (READY TO PLAY, IN PROGRESS, DONE, NEEDS
  ATTENTION), the recovery toggle reads *Hide* while open, and each screen offers one *Save log for help* (now *Send log*).
- **The Indonesian patch** found that step 3 also covers keeping the previous run's session delta when
  recovery finished that run. It stays one step. The activity log now carries steps 1 and 2 across the
  confirmation.
- **Windows tickets 14 to 16** landed together, since 15 replaced the layout 14 would have restyled.
  The hero and dialog panels are drawn with PIL, because CustomTkinter has no transparency. Review
  changes:
  - *Retry install?* is a plain question; only reinstalling and closing mid-run use a danger dialog.
  - The added counts use a Windows-only `applied_counts`, because `completed_counts` opens with
    "Normal game app verified" and only the Android patcher verifies the app.
  - The log stays raw English: `str(PatchError)` is English, and the error card shows `shown()`.

## [S1] Problem

A player who doesn't read Chinese patches their phone with the Windows patcher or the Android patcher,
and the two looked and read like two different products:

- The Windows patcher was dark, with a left sidebar of seven step rows, and English only.
- The Android patcher was light lavender, with rounded glass cards, and switched between English and
  Indonesian.

Neither followed the game's website closely. The first `DESIGN.md` was extracted from wxq.qq.com's
CSS alone, so it recorded the browser's default link blue as the brand colour.

Controls added since 2026-10-17 (Remove translation, the language note, Free up space, the result
states) were placed differently on each patcher. Many of their strings were missing from the shared
strings file. A critique of the Android home screen (26/40) found more problems:

- While work ran, a spinner and a free-text line gave no sense of progress, and Indonesian fell back
  to one generic sentence.
- Notices and the error box appeared below the log.
- About twenty full-width secondary buttons competed with Start.
- The hero's eyebrow leaned official.

## [S2] Design

**Look.** The site as rendered (sampled 2026-10-17) wins over either patcher as built. The design is
light only:

- **Page and cards:** a lavender page gradient with frosted white glass cards, and a solid fallback on
  Windows.
- **Ink and buttons:** indigo ink and a deep-indigo primary button.
- **Panels:** the hero and dialogs are deep-indigo panels with the site's ice-blue confirm button.
- **Warnings and errors:** warnings use the site's amber; errors use a red marked patcher-only.
- **Shape:** 8 px corners and no drop shadows.
- **Type:** four steps (title, heading, body and label), in Barlow with Barlow Condensed ExtraBold for
  the title. The hero is drawn locally, with no Tencent artwork.

Each patcher keeps its toolkit: CustomTkinter on Windows, its own views on Android.

**Screen.** One column, in this order:

1. **Hero.** Eyebrow `COMMUNITY PATCHER  /  HOK ACE`, the title, and one line on the partial
   translation and Scan to login.
2. **① Language.** The title, then the two-variant language note: no clear is needed while a
   pristine delta is kept, otherwise clear the game's data first. Then the two choices and the
   secondary Remove translation.
   - Remove translation shows only while a delta is kept, locks with the choices while work runs, and
     confirms with a plain dialog.
3. **② Start.** It holds the only primary button and rewrites itself in place for each state:
   - idle and not ready;
   - running, with a bar and "Step N of M · <step>";
   - the results, each with its run's counts: *Translation added*, *Translation removed*,
     *Translation written* and *Space freed*;
   - failed.
   - On Windows, the card also holds the checklist, the device status and the working folder above
     Start.
4. **Warning or error card,** directly under ②. On Android the warning card is "Game won't open?"
   with its recovery options folded. The error card holds the cause and *Send log*, plus
   *Copy error details* on Android.
5. **Log.**
6. **Footer.** The version, then a row of text buttons.

**Progress.** The Android worker state carries a stable step key and a total beside its free-text
line, and older states without one still show their line.

**Shared files.** `theme.json` is generated from `DESIGN.md`'s front matter. `strings.json` holds
every user-facing string under a stable key. Placeholders are written `{name}`, and unreviewed
Indonesian is marked `draft`. Gradle copies the files into the APK, and the Windows exe bundles them.

Action tags, protocol keys, durable records and raw technical logs stay untranslated. The Windows exe
stopped bundling Tencent's builder DLLs.

## [S3] Out of Scope

- Sharing the device workflow between the patchers.
- Recovery and Free up space on the Windows patcher.
- On Windows, a Stop button, a consent checkbox on the Remove translation dialog, and the footer's
  Technical tools and Check for updates (it has neither feature).
- The phone's status before Start on Windows: only `wait_for_device` polls adb, so a missing phone
  is not an idle blocker there.
- A dark theme, the site's cut-corner button, a toolkit change on Windows, and any Tencent artwork,
  logo or font.
- Changing any action tag, callback, consent default or the 60 dp minimum button height on Android.
