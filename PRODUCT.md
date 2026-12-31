# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

One product on two platforms: the **Windows patcher** (a desktop app that patches a phone connected
over USB, or the PC edition of the game on the same computer) and the **Android patcher** (an app that
patches the phone it runs on, through Wireless debugging, Shizuku, or Root).
Both follow one shared design (`DESIGN.md`) rather than each platform's native design language.

## Users

Players of 王者万象棋 (Honor of Kings: Ace, Chinese server) who don't read Chinese, mainly English
and Indonesian speakers, patching their own phone or their own PC install. They are comfortable enough to enable USB
debugging or install Shizuku when told how, but they are not developers: they follow the steps the
patcher gives them and rarely read logs.

## Product Purpose

Install an English or Indonesian translation into the game, on an Android phone or a Windows PC, by
rewriting the game's own data packages. A phone does not need root. The job is done when the game opens
and works with the translation in place, and the patcher has reported what it applied and what it
skipped.

## Positioning

A free community tool. On a phone it changes the game's data and, unless the player uses Root,
installs a re-signed copy of the game's own APK. On a PC it changes the game's data only.

## Operating Context

- **Windows patcher**: the player first picks *Android USB* or *PC*. The language choice is shared
  by both and sets the interface language.
  - **Android USB**: the player connects the phone by USB with USB debugging allowed (and picks one when
    several are connected), picks a
    language and a working folder (about 8 GB), and clicks Start. It runs seven device steps: connect
    phone, prepare game APK, unlock data access, read language data, build translation, install
    translation, restore game.
  - **PC**: the patcher finds the game from the launcher's records or a folder
    the player picks (it remembers the folder), and offers **Install**, **Check** and **Remove
    translation**. Check runs on request and after a translation job, and says *installed*, *not
    installed*, *replaced by an update*, *partly installed*, or *another patcher's translation*.
    When another patcher's files are present, Install stays available: if a compatible read-only
    backup from that patcher exists it restores the original files first; otherwise it deletes the
    conflicting package files automatically and guides the player to open the game launcher to
    re-download the originals, then select **Downloads finished** to complete a clean install. The
    game and its launcher must stay closed during checks and installs.
    A PC job cannot be stopped part-way (no Stop safely); an install takes about 10 minutes, Check
    and Remove translation under a minute each. The working folder keeps the original files the
    install replaced (about 4 GB), which Remove translation and a language switch put back.
- **Android patcher**: the player picks a shell provider (Wireless debugging, the default, Shizuku or Root), a
  language and taps Start. The patcher checks and recovers unfinished work before patching, asks
  for explicit consent before anything that deletes game data (Re-download excepted, below), and
  keeps recovery tools for a game that won't open. It also offers *Remove translation* and *Free up
  space*.
- **Both patchers** offer *Remove translation* on a phone while they keep a pristine delta: it restores the
  original game files without clearing the game's data.
- The translation is written only after the in-game update finishes. Both patchers say so on the
  Start card, before Start: finish every in-game download and close the game. No routine checkbox
  or dialog follows Start; *Remove translation* asks once, at the tap. During a run the game must
  stay closed.
- Re-download is automatic. When Start finds damaged game files,
  the run deletes exactly those package files, without a review, so the game downloads them again.
  Then **Open game**, finish the downloads, close the game, return and tap **Downloads finished** to
  continue the saved translation. A package still damaged after its own download, or a deletion
  interrupted twice, is not deleted again by itself: the main card shows it for review above
  **Delete and re-download**.
- A run can be stopped safely and continued. Saved work is continued or recovered before anything
  new: on Windows, opening the patcher shows saved USB work and waits for the player. The Start button
  becomes its recovery action (*Continue saved work*, *Finish
  stopping safely*, *Restore interrupted patch* …), and the heading names the state (*Working on your game*,
  *Continuing saved work*, *Stopping safely*, *Restoring your game*, *Waiting for you*, *Recovery
  needs attention*). Only a verified run reads as complete. Afterwards the player logs in with *Scan to login*, because re-signing breaks direct
  WeChat/QQ login. Root installs no APK, so a game app that was never re-signed keeps direct login.
- Releases are published on GitHub (`halixm-dev/hok-ace-patch`). The Android patcher checks
  for updates on launch and on request. A menu badge signals a newer version. The player can
  download it in the app and confirm installation in Android.

## Capabilities and Constraints

- Coverage is partial: catalog text tables, catalog edits, two Career-atlas labels, 32 card titles and one Lua label.
  Some game text always stays Chinese. Never call it a complete translation.
- Switching language, or applying a newer translation, needs no clear on a phone the same patcher
  translated: each keeps a pristine delta and rebuilds the untranslated files first. When a phone
  already carries another patcher's translation (including EN→ID bridging), installing over it is
  supported without clearing game data; the result card warns that Remove restores the prior foreign
  translation rather than clean Chinese unless you clear game data. A phone translated by a version
  from before deltas, or one a game update changed without a compatible delta, still needs the
  game's data cleared. Repatching after an in-game update needs no clear either, in both
  patchers; on Android it ran on real updates (2026-11-13 and 2026-11-18). When an update left a
  package holding both updated and translated files, the Android patcher writes the original bytes back
  where it can and re-downloads the rest; the Windows patcher still refuses it, and then a clear is
  needed. So is one when the delta predates the asset record (fingerprints) the update check reads.
- First setup on an officially signed game deletes local game data and needs a fresh download
  (about 1.7–2.7 GB) and a new login. Consent checkboxes start unchecked.
- The patcher sends a log only when the player taps *Send*, after the player says what went wrong and what they
  did before that. The dialog says first what the log holds, and that
  other people in the patcher's Discord server can read it.
- The interface is in English or Indonesian, following the chosen translation. Technical logs stay
  untranslated.
- Vocabulary follows `GLOSSARY.md` (Windows patcher, Android patcher, normal APK, access APK,
  override layer, and so on).

## Brand Commitments

- Name: **HOK ACE Language Patcher**. Self-description: a community patcher.
- Unofficial and not affiliated with Tencent. The supplied mark and wordmark always appear with the
  words `COMMUNITY PATCHER`. Avoid additional Tencent artwork or typefaces.
- Always say that some game text stays Chinese, and report counts as *applied*.
- Voice: plain, calm instructions that put the game's safety first ("Keep the game closed"). Warnings
  state the consequence and the next step; they never alarm or blame.
- Use [ASD-STE100 Simplified Technical English, Issue 9](https://www.asd-ste100.org/about_STE.html)
  for English interface copy. Give one instruction per sentence in the command form. Use at most
  20 words per instruction sentence. Use consistent technical terms and the same labels that users
  see in the patcher, the game, or the operating system.

## Evidence on Hand

- `docs/translation-progress.md`: the measured coverage ledger.
- `docs/lab-notebook.md`: device and pipeline evidence, the single source for numbers and verdicts.
- No testimonials, user counts or press exist. Don't invent them.

## Product Principles

1. **The game's safety comes first.** Every flow protects the player's game and data; anything
   destructive needs explicit, informed consent.
2. **Report what happened.** Say what was applied and what was skipped. Never promise a complete
   translation.
3. **One product on two platforms.** Same steps, same words, same look, wherever the platforms allow.
4. **One next step.** Each screen says what to do next, in the player's language, and leaves out text
   that does not help the player act.

## Accessibility & Inclusion

Interface text in English and Indonesian. Text scales with the Android system font size and with
Windows display scaling. Color never carries a status without words that say the same thing.
