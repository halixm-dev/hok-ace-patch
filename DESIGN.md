---
name: HOK ACE Language Patcher
description: A status-first workspace with light periwinkle cards and indigo actions.
colors:
  page-top: "#3F459A"
  page-mid: "#737CD9"
  page-bottom: "#C4CCF7"
  card: "#EEF1FF"
  card-solid: "#EEF1FF"
  card-edge: "#B8C0EE"
  card-sweep-lilac: "#E6DCFA"
  card-sweep-blue: "#CFD6FA"
  surface: "#FFFFFF"
  surface-subtle: "#E2E6FD"
  ink: "#161B4A"
  text-muted: "#434978"
  outline: "#6E74A3"
  panel-top: "#343B8E"
  panel-bottom: "#262B73"
  on-panel: "#FFFFFF"
  on-panel-muted: "#EEF1FF"
  accent-gold: "#F2CF66"
  confirm-right: "#BFC6FF"
  success: "#1B6B45"
  success-surface: "#D6F5E3"
  warning: "#7A5400"
  warning-surface: "#FFEDCC"
  error: "#BA1A1A"
  error-surface: "#FFDAD6"
  disabled-fill: "#E2E6FD"
  disabled-text: "#62678E"
typography:
  title:
    fontFamily: Barlow Condensed
    fontWeight: 800
    fontSize: 32px
  heading:
    fontFamily: Ace Heading
    fontWeight: 700
    fontSize: 20px
  body:
    fontFamily: Commissioner
    fontWeight: 400
    fontSize: 14px
  label:
    fontFamily: Commissioner
    fontWeight: 600
    fontSize: 12px
    letterSpacing: 0.025em
  button:
    fontFamily: Commissioner
    fontWeight: 600
    fontSize: 14px
  log:
    fontFamily: Fragment Mono
    fontWeight: 400
    fontSize: 12px
rounded:
  card: "20px"
  button: "12px"
  field: "12px"
spacing:
  xxs: "4px"
  xs: "8px"
  sm: "12px"
  md: "16px"
  lg: "20px"
  xl: "24px"
  section: "32px"
components:
  button-primary:
    backgroundColor: "{colors.panel-bottom}"
    textColor: "{colors.on-panel}"
    typography: "{typography.button}"
    rounded: "{rounded.button}"
  button-primary-hover:
    backgroundColor: "{colors.panel-top}"
  button-secondary:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.button}"
    rounded: "{rounded.button}"
  button-secondary-hover:
    backgroundColor: "{colors.surface-subtle}"
  button-text:
    backgroundColor: transparent
    textColor: "{colors.ink}"
    typography: "{typography.button}"
    height: "48px"
  button-danger:
    backgroundColor: "{colors.error}"
    textColor: "{colors.on-panel}"
    typography: "{typography.button}"
    rounded: "{rounded.button}"
  button-disabled:
    backgroundColor: "{colors.disabled-fill}"
    textColor: "{colors.disabled-text}"
  card:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "{rounded.card}"
    padding: "{spacing.lg}"
  folder-path:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.field}"
    padding: "{spacing.xs}"
  status:
    backgroundColor: "{colors.surface-subtle}"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    padding: "4px 12px"
  status-verified:
    backgroundColor: "{colors.success-surface}"
    textColor: "{colors.success}"
  status-attention:
    backgroundColor: "{colors.warning-surface}"
    textColor: "{colors.warning}"
  choice:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.button}"
    rounded: "{rounded.field}"
  choice-selected:
    backgroundColor: "{colors.surface-subtle}"
  target-selected:
    backgroundColor: "{colors.panel-bottom}"
    textColor: "{colors.on-panel}"
    typography: "{typography.button}"
    rounded: "{rounded.button}"
    height: "36px"
---
# Design System: HOK ACE Language Patcher

## Overview

**Creative North Star: "Status first"**

The Android patcher and both Windows targets share the unified Flutter Stitch workspace. Both Windows
and Android share `AceShellBackdrop`'s indigo page gradient with the 15% opacity white mark behind
the gradient HONOR OF KINGS ACE wordmark. The masthead identifies the community patcher and its
installed version in quiet 12 px metadata. Light cards give the current state, its next action, and
setup clear places in the workspace.

Keep the interface calm while the patcher works and specific when the player needs to act. Show
the worker's current step and use the run's own counts for results.

**Key Characteristics:**

- Indigo shell with light periwinkle cards and white inset surfaces.
- Current status before setup, with the next action within reach.
- Gold metadata in the masthead and explicit labels for verified results and attention.

## Colors

| Role | Use |
|---|---|
| Primary | Both Windows and Android share `AceShellBackdrop`'s indigo page gradient (`page-top` → `page-mid` → `page-bottom`) and 15% opacity top-right white logo watermark. Use deep indigo (`panel-bottom`) and white text for the primary action. |
| Secondary | Gold is the masthead's combined community and version subtitle (`COMMUNITY PATCHER · V{version}` / `PATCHER KOMUNITAS · V{version}`). |
| Neutral | Windows cards use a fine `card-edge` border. Neutral Android status and setup cards use a borderless white-to-periwinkle tonal sweep (`surface` → `card-sweep-lilac` → `card-sweep-blue`). White surfaces hold folder paths, activity logs, consent checkbox rows, and shared `AceMetricRow` result tiles. Use `ink` for content and `text-muted` for supporting copy. |
| Status | Pair the neutral, amber, green, and red treatments with labels. Use neutral periwinkle for progress, amber for attention, green for verified results and live USB connection, and red for errors and destructive confirmation. Warning/attention cards on amber `warning-surface` use a white `surface` pill with `warning` or `error` text and a crisp matching border—never pink `error-surface` on amber. |
| Disabled | Use the disabled fill and text for locked choices and unavailable actions. |

**The Verified Success Rule.** Show a verified result in green. The status label tells the
player what the patcher verified.

## Typography

| Role | Family and size |
|---|---|
| Masthead | Shared HONOR OF KINGS ACE wordmark PNG (`34` logical px max height anchor) with Commissioner SemiBold (12) gold combined community/version subtitle. Barlow Condensed ExtraBold (32) remains the bundled display token (`AceType.title`). |
| Section heading and Android count | Ace Heading Bold (20) |
| Instructions and details | Commissioner Regular (14) |
| Labels and status | Commissioner SemiBold (12). Android adds 0.025 em tracking. |
| Controls | Commissioner SemiBold (14) |
| Activity | Fragment Mono Regular (12) |

Ace Heading is a static Hubot Sans instance with a separate font name. Barlow Condensed is the
bundled display face for Windows. The Android wordmark ships as a PNG drawn from the supplied
[title source font](resources/ui/branding/source/honor-of-kings-ace-title.otf). The four UI font families ship with their licenses. The
numbers are scaled text units on Android and logical pixels on Windows. Follow Android font
settings and Windows display scaling.

## Layout

Use 16 dp or logical px outer gutters and a 20 dp or logical px inset on cards. Separate the
status, setup, and activity surfaces with the spacing scale.

- **Android.** Keep status, actions, and setup in the scrolling body—actions live directly inside
  the status cards rather than in a bottom-trailing floating button stack. When idle or setup is
  visible on wide viewports (740 logical px or wider), status and setup sit side by side in a 3:2
  grid; running work hides setup and shows a single-column status card with progress and bounded
  activity. Place the closed-game and download instructions before Start patching, keep language
  and connection method in one setup card, and open the connection guide on demand. Use two columns
  for language choices and result tiles at 360 dp or wider with a font scale of 1.15 or less, and
  one column at smaller widths or larger font sizes. The fixed masthead's three-dot menu has a
  48 dp touch target, tooltip, and spoken label. A gold badge, the menu label, and warning-colored
  menu text indicate a newer app version. On Flutter Android, the menu includes Free up space,
  Check for updates, Remove translation (when original files are backed up), Send log
  (left out, like every Send log button, of a build without the log relay), Report to Discord, and GitHub source. Send log's dialog says
  who can read the log before it is sent, on Android and Windows.

- **Windows.** Put the target switch next to the masthead. Center desktop workspace content at
  `maxWidth: 1200` logical px (filling the default `1040 × 660` window edge-to-edge with 16 logical
  px outer gutters while keeping ultrawide monitors readable). From 740 logical px of workspace
  width, place status and its actions beside setup in a 3-to-2 grid with 16 logical px horizontal
  gaps; at smaller widths, stack status and setup. Both PC and USB language selectors use 40 px
  minimum button height and switch to two columns from 320 logical px so English and Bahasa
  Indonesia sit side by side at `1040 × 660`. Activity sits below the workspace at both widths,
  with a single Send log action visible.

## Elevation & Depth

Use tonal layering for depth. The shell frames the periwinkle cards, and white surfaces sit
inside the cards. The Android setup and status cards sweep from white through lilac and blue.
Tonal fill and the radio indicator distinguish selected Android choices.

## Shapes

Use 20 dp or logical px corners for cards and 12 dp or logical px corners for buttons and
fields. Status labels are compact and rounded. Let controls grow with wrapped text on Android.

## Components

### Buttons and choices

- **3-tier button hierarchy (`>= 48 dp` touch targets on primary/card actions):**
  1. **Primary (`FilledButton`):** Deep indigo (`panel-bottom`) with white text, or red (`error`)
     for destructive confirmations.
  2. **Secondary (`OutlinedButton`):** White (`surface`) fill with `ink` text and a fine `outline`
     border.
  3. **Tertiary / utility / destructive escape (`TextButton`):** Transparent fill for `Cancel`,
     `Not yet`, `Stop safely` on non-running cards, `Send log` on stop/emergency cards,
     and `Abort saved work` (in `error` foreground) so secondary and escape actions never compete
     visually with the primary CTA.
- The masthead target switch on Windows is a dark translucent segmented pill (`panel-bottom`
  translucent track with a subtle `on-panel` border): the selected tab uses a crisp white `surface`
  fill with `ink` text, and the unselected tab uses a transparent fill with `on-panel-muted` text.
- Android choices use radio controls (`AceChoiceTile`). A selected row uses a periwinkle fill and a
  checked radio indicator, with a short prerequisite below each connection method. Windows language
  choices use compact segmented buttons (`40 px` minimum height, two columns from `320 px`). On
  Windows, Tab reaches enabled buttons and scrolls them into view; Enter or Space activates the
  focused button, focus changes the border, and hover changes the fill.
- **Compact folder fields (`AceFolderField`):** Place the muted 12 px label above the field, then
  place the white path box (`minHeight: 40`, fine `card-edge` border) and the `Choose`/`Change`
  button on one aligned row (stacking on narrow widths `< 320 px` or large text scale).
- **Progress bars and activity logs:** Progress bars (`AceProgressBar`) are 8 px pill-rounded
  (`clipRadius: 999`) `panel-bottom` tracks on `surface-subtle` across Android, PC, and USB.
  Activity log boxes (`AceLogBox`) use a white surface with a fine `card-edge` border and
  scrollbar, empty-state placeholder copy on PC and USB, and a bounded height (`~180 px`) on
  Android's running card so `Stop safely` stays reachable.

### Task status

- Show the next step and put recovery or error details close to it. Saved work takes priority
  in the next action. During work, show progress and the current step, with Stop safely
  where available.
- Let the heading carry the status when a chip would repeat it. Visible Android stage pills use
  clean unnumbered sentence-case strings (`Ready`, `Needs access`, `In progress`, `Done`, `Needs
  attention`) via `status_*` keys in `resources/ui/strings.json` (legacy numbered `03_*` keys
  remain in the catalog for legacy Android/Kotlin). Warning and attention cards on amber
  `warning-surface` pair with a white `surface` pill using `warning` or `error` text and a crisp
  matching border—never pink `error-surface` on amber. Neutral Android cards use the borderless
  white→lilac→blue tonal sweep, while Windows cards keep the fine `card-edge` border. The Windows
  USB ready heading carries the ready state.

- On Windows, the Android USB target pairs live connection status with the working folder and
  language. Put Send log beside the recovery action while saved work waits, in an
  error card when one is visible, and beside Activity otherwise.
  PC setup shows game and working folders, available space, and language. PC status
  presents Install, Check, and Remove translation for the measured state. Running work locks
  target, language, and setup.
- The PC card uses the shared small status pill style for state and result labels, with concise
  copy (`SUCCESS`, `FAILED`, `Installing…`, `Removing…`, `Checking…`, and measured states such as `Installed: English`). Use green for success and red for failure, with the heading (`Work stopped` on failure) and details below the pill.
- On Android, a verified result that leaves the game ready to play leads with Open game.
  Show applied and skipped totals in white count tiles. Use the amber callout for Scan to login
  where applicable.

### Dialogs

Use a light card (`card-solid`, `maxWidth: 440`) with normalized title, content, and actions
padding and clear actions. Consent checkboxes open unchecked and sit inside crisp white `surface`
rounded rows (`AceRadius.field`) so they read as deliberate tappable controls. Reserve red for the
destructive action. Remove translation asks for one confirmation. On Windows, Tab reaches Cancel
before the destructive action, and Escape closes the dialog.

## Do's and Don'ts

- **Do** keep shared English and Indonesian text in `resources/ui/strings.json`. The selected
  translation sets the interface language. Technical logs keep their original wording.
- **Do** describe translation coverage in the results. Label counts as applied or skipped.
- **Do** use the 208 dp white mark (`resources/ui/branding/hok_ace_logo_white.png`) as a
  15% opacity watermark in the upper-right background. The first card can cover its lower edge.

`resources/ui/theme.json` supplies the runtime tokens. Flutter consumes generated `tokens.g.dart`
and `strings.g.dart` via the `flutter_ui` generator (`--check` verifies outputs are current).

## Flutter implementation (ADR-018)

- **Generator (`rust/hokace/devtools/src/bin/flutter_ui.rs`):** Generates `flutter/lib/src/generated/tokens.g.dart` (`AceColors`, `AceRadius`, `AceSpace`, `AceType`, `aceTheme()`) and `flutter/lib/src/generated/strings.g.dart` (`AceLocale`, `AceStrings`), copies UI fonts and the four OFL license files from `resources/fonts/` into `flutter/assets/fonts/` (skipping `sub.ttf`), and copies the two UI branding PNGs (`hok_ace_logo_white.png`, `honor_of_kings_ace_wordmark.png`) from `resources/ui/branding/` into `flutter/assets/branding/` (tracked in git for clean checkouts). Run `--check` in CI to verify generated outputs are current.
- **Unified shell & masthead hierarchy:** Both Windows (PC/USB/fallback) and Android share `AceShellBackdrop` (the indigo `pageTop`→`pageMid`→`pageBottom` gradient with the 208×208 top-right `hok_ace_logo_white.png` watermark at 15% opacity) and `AceMasthead` (`honor_of_kings_ace_wordmark.png` constrained to `34 px` max height as the visual anchor, single `12 px` gold community/version subtitle `COMMUNITY PATCHER · V{version}`, dark translucent segmented target switch with white selected tab + `ink` text and muted unselected tab, optional locked note, and optional overflow menu). Desktop workspace content is centered with `maxWidth: 1200`. Windows uses the restored `resources/icon.ico` as `app_icon.ico`, and Android uses the adaptive launcher icon XML backed by `flutter/android/app/src/main/res/drawable-nodpi/ic_launcher_artwork.png` (copied from the old app).
- **Shared controls, surfaces & responsive layout:** `AceSurfaceCard` renders Windows cards with a fine `cardEdge` border and neutral Android cards with the borderless white→lilac→blue tonal sweep (`sweep: true`). `AceLanguageSelector` supports segmented buttons (PC/USB at `minButtonHeight: 40`, `twoColumnBreakpoint: 320`) and radio `AceChoiceTile` controls (Android at `≥360` content width and `≤1.15` text scale, keeping `android-language-en` / `android-language-id` keys). Android uses `AceResponsiveTwoColumn(breakpoint: 740)` whenever the setup card is visible (single column while running) and `AceNoticeBanner` for completed and space-freed result notes. Shared `AceMetricRow` white tiles display USB result counts and Android Space freed / completed amounts; `AceFolderField` places the muted label above a single aligned row of white path box + `Choose`/`Change` button; `AceProgressBar` defaults to 8 px pill-rounded `panelBottom` on `surfaceSubtle`; and `AceLogBox` defaults to a fine `cardEdge` border with scrollbar (bounded to ~180 px on Android's running card).
- **Dialogs & consent polish:** `showAceConfirmDialog` and `showAceMessageDialog` constrain dialog content to `maxWidth: 440` with normalized title/content/actions padding and place `Cancel` before the destructive action. Android consent checkboxes (`FirstSetupConsentCard`, `SetupUpdateCard`) sit inside white `surface` rounded rows (`AceRadius.field`).
- **Typography & scale:** `AceType` converts `letterSpacing` in `em` from `theme.json` into logical pixels (`em * fontSize`). The shell respects `MediaQuery.textScalerOf(context)` and switches Android language choices to one column below `360` logical px or above `1.15` text scale, PC/USB language choices below `320` logical px, and workspace cards to a 3:2 grid from `740` logical px.
- **Key naming (T13):** Digit-leading keys are prefixed with `s` (`01_your_translation` → `s01YourTranslation`), and Dart reserved keywords are suffixed with `Action` (`continue` → `continueAction`).
- **Locale & fonts:** The selected `AceLocale` sets `MaterialApp.locale` directly rather than following the system locale. Font licenses are registered at startup via `LicenseRegistry.addLicense`.
- **String gate:** `research_checks check_ui_strings` scans `resources/ui/strings.json` and `flutter/lib/**/*.dart` (excluding `src/generated/` and `src/rust/`) to verify `.lookup(...)` keys/placeholders and reject hardcoded user-facing literals.
