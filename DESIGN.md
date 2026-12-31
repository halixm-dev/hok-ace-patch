---
name: HOK ACE Language Patcher
description: Light periwinkle cards on an indigo page, with the current state first.
colors:
  page-top: "#3F459A"
  page-mid: "#737CD9"
  page-bottom: "#C4CCF7"
  card: "#EEF1FF"
  card-solid: "#EEF1FF"
  card-edge: "#B8C0EE"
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
  choice:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.button}"
    rounded: "{rounded.field}"
  choice-selected:
    backgroundColor: "{colors.confirm-right}"
  target-selected:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.button}"
    rounded: "{rounded.button}"
    height: "36px"
---
# Design System: HOK ACE Language Patcher

## Overview

The Android patcher and both Windows targets share one Flutter design. Light cards on an indigo page
show the current state, its next action, and setup, in that order. The interface stays calm while the
patcher works and is specific when the player must act.

The page gradient, the wordmark, and the white mark behind them carry the brand. Everything else is
plain: flat cards, one filled button, and color only for meaning.

`resources/ui/theme.json` supplies the runtime tokens and `resources/ui/strings.json` the text. The
`flutter_ui` generator writes both into `flutter/lib/src/generated/`.

## Colors

| Role | Use |
|---|---|
| Page | The indigo gradient (`page-top` → `page-mid` → `page-bottom`), with the 208 px white mark at 15% opacity in the upper right. The first card can cover its lower edge. This is the only gradient. |
| Primary action | `panel-bottom` with white text. |
| Gold | The masthead subtitle and the badge that marks an available app update. Do not use gold for text on a light surface. |
| Cards | `card` with a fine `card-edge` border, on every platform. White `surface` holds folder paths, logs, consent rows, and result counts. Use `ink` for content and `text-muted` for supporting copy. |
| Status | Amber for attention, green for a verified result or a live USB connection, red for errors and destructive confirmation. Color always comes with words that say the same thing. |
| Disabled | The disabled fill and text for locked choices and unavailable actions. |

Use green only for a result that the patcher verified.

## Typography

| Role | Family and size |
|---|---|
| Masthead | Wordmark image, 34 px high at most, with a gold Commissioner SemiBold (12) subtitle: `COMMUNITY PATCHER · V{version}` |
| Card heading | Ace Heading Bold (20) |
| Instructions and details | Commissioner Regular (14) |
| Labels | Commissioner SemiBold (12), 0.025 em tracking |
| Controls | Commissioner SemiBold (14) |
| Activity log | Fragment Mono Regular (12). An empty log stays blank. Each line starts with its time, `HH:MM:SS`. |

Ace Heading is a static Hubot Sans instance with a separate font name. Barlow Condensed ExtraBold (32)
is bundled as the `title` token, which no screen uses now. The wordmark was drawn from the supplied
[title source font](resources/ui/branding/source/honor-of-kings-ace-title.otf). The UI fonts ship with
their licenses. Sizes follow the Android font setting and Windows display scaling.

## Layout

Use 16 px outer gutters and a 20 px inset on cards. Sizes are logical pixels (dp on Android).

- **Both platforms.** From 740 px of width, status and setup sit side by side in a 3:2 grid. Below
  that width, they stack.
- **Android.** Actions sit inside the card they belong to, in the scrolling body. Running work hides
  setup and shows progress above a log about 180 px high, so **Stop safely** stays in reach. Language
  choices use two columns from 360 px of card width at a font scale of 1.15 or less, and one column
  otherwise. The connection guide opens on demand.
- **Windows.** Center the content at a maximum width of 1200 px. The target switch and the three-dot
  menu sit at the right edge of the masthead. Language choices use two columns from 320 px. Activity
  sits below the workspace.

Use a 48 px touch target on Android. Let controls grow with wrapped text.

## Elevation and shape

Cards are flat. Tone separates the page, the cards, and the white surfaces; there are no shadows.
Cards have 20 px corners. Buttons and fields have 12 px corners.

## Components

### Buttons

| Level | Use |
|---|---|
| Filled | The one main action of the view. Red only in a destructive confirmation. |
| Outlined | Other actions on the card, an update card's download, **Cancel** in a dialog, and **Send log** on Windows. |
| Text | Ways out and small tools on a card: **Not yet**, **Cancel**, **Remove translation**, **Send log** on Android, and **Abort saved work** (red text). |

- On Android, a card's actions take the full card width. The update card's two buttons share a row.
- On Windows, a card's actions share one row and wrap when they do not fit.
- **Remove translation** stays neutral until its confirmation.
- Optional content on Android opens from a text toggle with a chevron, lined up with the card's text.

### Choices

- Android choices are rows with a radio control and a `confirm-right` fill when selected. A connection
  method adds a few words that help the player choose.
- When several phones are connected over USB, Windows shows the same rows, with the model and serial number.
- Windows language choices are compact buttons, 40 px high or more. The selected one is filled.
- The Windows target switch is a dark translucent track with a white selected tab.
- A locked choice keeps its selection visible with the disabled fill and text. The locked target switch
  gives the reason in a tooltip.
- On Windows, Tab reaches enabled buttons and scrolls them into view, and Enter or Space activates
  them. Focus adds a 2 px border, `accent-gold` on a dark or red fill and `ink` on a light one, and
  hover changes the fill.

### Folder fields

Put the label above one row that holds the white path box and its button at the same height. The button
says **Choose folder** while no folder is set, and **Change…** after that. The row stacks below 320 px
or at a large text scale. Show the drive's free space only when it is too low.

### Progress and activity

Progress bars are 8 px high and rounded, `panel-bottom` on `surface-subtle`. Log boxes are white with a
fine border and a scrollbar. A log follows new lines and stops while the player reads back.
On Android the cards after a run keep its log in a **Patching activity** disclosure row, open only after a
failure. The clock stands still while the player downloads or answers.

### Menu

The masthead's three-dot menu has a tooltip and a spoken label. A gold badge and warning-colored menu
text mark an available app update. Android adds Free up space, and Remove translation while the
original files are backed up. A build without the log relay has no Send log item or button.

### Task status

- The card heading states the status. A verified result has a green heading and a state that needs the
  player has an amber one. Do not add a pill that repeats the heading.
- A pill is only for a measured fact that the heading leaves out, such as `Installed: English` on PC.
- Work that must be settled before anything else uses an amber card with an `ink` heading.
- Saved work takes priority over a new start. Show the next step, and put recovery or error details
  next to it.
- A failure gives its reason in an error banner in the status card, under the heading.
- Screen readers list card titles as headings. They announce a changed status title, an error, and the
  Android step.
- During work, show progress, the current step, and **Stop safely** where it is available. Lock the
  target, the language, and setup.
- Optional tools, such as Android's recovery options, stay on a neutral card.
- Report applied and skipped counts in white rows. When the game is ready to play, the Android result
  leads with **Open game**.
- Show one **Send log** action at a time: in the status card while saved work waits or after a
  failure, and beside Activity otherwise. Offer the USB driver only while ADB runs and sees no phone.

### Dialogs

Use a `card-solid` card, 440 px wide at most. State the effect first, then the steps. **Cancel** comes
before the destructive action, and Escape closes the dialog on Windows. A dialog scrolls when large
text does not fit, and its buttons stay in view. Consent checkboxes start unchecked, each in its own
white row, and the destructive action stays off until all are checked. The Send log dialog says who can
read the log before it is sent, and **Send** stays off until each question has an answer.

## Wording

[Product](PRODUCT.md#brand-commitments) sets the voice and the English writing standard.

- Leave out text that does not change what the player does. Do not explain how the patcher works,
  repeat a button in a sentence, or tell the player to read what is already on the screen.
- Keep a card's detail to two or three short sentences. Longer steps belong in the connection guide or
  a dialog. Always keep consent, data loss, login, and privacy facts.
- State each fact once per screen.
- Name the exact action on a button, and use the same label in the instructions.
- Use sentence case. Do not use all capitals, numbered labels, or separator characters (`·`, `/`, `|`)
  between words. The masthead subtitle is the one exception.
- Say what the patcher measured. Report counts as *applied* or *skipped*, and never call the
  translation complete.
- Keep every English and Indonesian string in `resources/ui/strings.json`. The selected translation
  sets the interface language. Technical logs keep their original wording.

## Implementation

| Part | Where |
|---|---|
| Generator | `rust/hokace/devtools/src/bin/flutter_ui.rs` writes the tokens and strings and copies the fonts, licenses, and branding images. `--check` confirms that the outputs are current. |
| Page and masthead | `AceShellBackdrop` and `AceMasthead` |
| Cards and grid | `AceSurfaceCard` and `AceResponsiveTwoColumn` |
| Titles and focus | `AceHeading`, `aceFocusSide` for themed buttons, and `AceFocusRing` for other controls |
| Controls | `AceLanguageSelector`, `AceChoiceTile`, `AceFolderField`, `AceProgressBar`, `AceLogBox`, `AceMetricRow`, `AceNoticeBanner`, and `AceStatusPill` |
| Dialogs | `showAceConfirmDialog`, `showAceMessageDialog`, and `AceConsentRow` |
| App icons | `resources/icon.ico` on Windows. On Android, the adaptive icon with `ic_launcher_artwork.png`. |
| String gate | `research_checks check_ui_strings` checks keys and placeholders, and rejects user-facing text written directly in Dart. |

- The generator turns `letterSpacing` in `em` into logical pixels. It adds an `s` before a key that
  starts with a digit, and `Action` after a Dart reserved word (`continue` → `continueAction`).
- The selected language sets `MaterialApp.locale`; the system language does not. Font licenses are
  registered at startup.
