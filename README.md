# HOK ACE Language Patcher

Repository: [halixm-dev/hok-ace-patch](https://github.com/halixm-dev/hok-ace-patch).

Installs an English or Indonesian translation into 王者万象棋 (`com.tencent.tmgp.osgame`) on an
Android phone, without root, or in the game's PC edition (`WXQ.exe`). The translation is partial:
some content stays Chinese. See the [coverage ledger](docs/translation-progress.md) for counts and
known gaps; each run reports what it applied and skipped.

| You want to patch | Use |
|---|---|
| The game on an Android phone | Windows app, phone connected by USB: [steps below](#patch-a-phone-from-windows) |
| The PC edition on this computer | Windows app: [steps below](#patch-the-pc-edition) |
| The game on the phone itself | Android app (Android 10+ on ARM64), a development build pending device acceptance: [Android guide](android/README.md) |

## Patch a phone from Windows

1. Install the game, let its in-game download finish at the login screen, then close it.
2. In the phone's Developer options, turn on **USB debugging**. Connect the phone by USB and tap
   **Allow** on its debugging prompt.
3. Open `dist\HOK ACE Language Patcher.exe`, or [run from source](#develop). If the phone does not
   appear in **Android USB** mode, click **Install Universal ADB Driver** under **Setup**, then
   reconnect the phone.
4. Under **Setup**, choose the translation and a **WORKING FOLDER** with at least 8 GB free (default:
   `HOK ACE Patcher Data` beside the exe).
5. Click **Start** and follow the prompts. Keep the game closed until the patch finishes.
6. Open the game and log in with **Scan to login**. Direct WeChat/QQ login breaks once the APK is
   re-signed. With **Root**, the patcher installs no APK, so direct login keeps working.

## Patch the PC edition

1. Let the launcher finish any update, then close the game and the launcher.
2. Open the Windows app and choose **PC**. In **Setup**, choose the translation and a working folder
   on a drive with about 10 GB free.
3. If the game folder is not found, click **Choose folder** and pick the folder that holds `WXQ.exe`.
4. Click **Install** and keep the window open until the job finishes. Then start the game from its
   launcher.

**Remove translation** puts the original files back. After a launcher update, click **Check**: use
**Reapply translation** if it shows *Replaced by an update*, or run **Repair** in the launcher first
if the files are mixed. See the [PC edition record](docs/features/pc-edition.md) for details.

## Updates and language changes

- **Switch language or apply a newer translation:** run the patcher again. No need to clear game
  data. Use the patcher (Windows or Android) that translated the phone last; each keeps its own
  record of the original files. See [language switch](docs/features/language-switch.md).
- **Remove the translation:** click **Remove translation**. Nothing is downloaded and no game data is
  deleted. The patcher-signed app stays installed; reinstall the game from the store to get the
  official app back.
- **After a game update:** run the patcher again. It restores or re-downloads files the update
  changed; see [asset restore](docs/features/asset-restore.md).

## Troubleshooting

### Android says "There was a problem parsing the package" after the S2 download

Connect the phone over USB and close any running translation patcher. From a
[source setup](#develop), find the phone's serial with `adb devices`, then run:

```bat
.venv\Scripts\python.exe app\recover_s2_update.py --serial PHONE_SERIAL
```

This installs the verified S2 download already on the phone over the re-signed game and keeps game
data. Then open the game, finish any downloads and run the patcher again. See the
[S2 device evidence](docs/evidence/2026-12-10-s2-apk.md).

### The game's update stops with "资源修复失败，请清理资源后重新下载资源"

In the Android app, click **Start**: it deletes only the damaged translated packages so the game
downloads them again. Let the game finish the update, close it, and tap **Downloads finished**. See
[update stuck: Re-download](docs/features/update-stuck-redownload.md). The Windows app does not detect
this yet; clear the game's data instead.

### The patcher asks you to clear the game's data

Clear the game's data in Android settings (you will need to log in again), let the game download to
the login screen, close it, and run the patcher again.

## How it works

The Windows app re-signs the game's APK, briefly installs an access APK to write the game's data,
stages the translation, then reinstalls the normal APK. See the
[Windows patcher record](docs/features/standalone-patcher-app.md) and
[prime-only append](docs/features/prime-only-append.md).

## Develop

Use **Python 3.12**. From the repository root in Command Prompt:

| Command | Does |
|---|---|
| `setup.bat` | Creates `.venv` and installs dependencies (set `PYTHON` if `py -3.12` is missing) |
| `run.bat` | Runs the Windows app from source |
| `build.bat` | Builds `dist\HOK ACE Language Patcher.exe` (needs [Rust](https://rustup.rs) for the native modules) |

| To | Read |
|---|---|
| Build, use native modules and runtime switches, or work on the Rust port | [Build from source](docs/runbooks/build-from-source.md) |
| Check a change offline or on a device | [Verify changes](docs/runbooks/verify-changes.md) |
| Cut a release or set the patch version | [Release](docs/runbooks/release.md) |
| Build the Android app | [Android guide](android/README.md#build-on-windows) |
| Find the right code, rules or docs for a task | [Agent instructions](AGENTS.md), [workspace map](CONTEXT.md), [project docs](docs/CONTEXT.md) |
| Learn project terms and decisions | [Glossary](GLOSSARY.md), [decisions](docs/adr/) |
| Find a resource folder | [Shared resources](resources/CONTEXT.md#layout) |
| Diagnose untranslated text or a crash | [Untranslated string](docs/runbooks/diagnose-untranslated.md), [read a crash](docs/runbooks/read-a-crash.md) |
| Check past measurements | [Lab notebook](docs/lab-notebook.md) |
