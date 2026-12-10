"""Recover the verified S2 APK download over USB, then let the game finish updating."""

from __future__ import annotations

import argparse
import hashlib
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from patcher_core import APP_NAME, BUNDLE, PACKAGE, Adb, PatchError, apk_manifest, apk_tools
from axml_label import set_label

S2_VERSION = 856397
S2_SIZE = 273_924_625
# The exact Tencent-signed download captured and verified in docs/evidence/2026-12-10-s2-apk.md.
S2_SHA256 = "57e773bd8f729023c9face1cf00690bc01d1fe51fa8659d8a7dcfe1555fbe7a2"
S2_DOWNLOAD = (
    f"/sdcard/Android/data/{PACKAGE}/files/Temp/"
    "208505821_2400473_2.0.0.1_20261203094629_10537312_a.apk"
)


def _recover(adb: Adb, work: Path) -> None:
    cert = (BUNDLE / "key" / "cert.der").read_bytes()
    signers = [hashlib.sha256(cert).hexdigest()]
    installed = adb.installed_identity()
    if installed is None:
        raise PatchError("error_game_not_installed")
    if installed["debuggable"] or installed["signers"] != signers:
        raise PatchError("error_apk_identity", detail="This recovery requires the patcher's normal game APK.")
    if installed["version"] >= S2_VERSION:
        print("S2 or newer is already installed.")
        return

    storage = adb.shell("df -k /data | tail -n 1").split()
    if len(storage) < 5 or not storage[3].isdecimal():
        raise PatchError("error_apk_identity", detail="Could not check free space on the phone.")
    if int(storage[3]) * 1024 < S2_SIZE:
        raise PatchError(
            "error_apk_identity",
            detail="The phone has less free space than the S2 APK. Free up space on the phone and retry.",
        )

    remote = adb.shell(f"if [ -f '{S2_DOWNLOAD}' ]; then sha256sum '{S2_DOWNLOAD}'; fi")
    if remote.split()[:1] != [S2_SHA256]:
        raise PatchError(
            "error_apk_identity",
            detail="The verified S2 download is missing or incomplete. Finish the download in the game first.",
        )
    with tempfile.TemporaryDirectory(prefix="s2-", dir=work) as temporary:
        folder = Path(temporary)
        source = folder / "download.apk"
        print("Copying the S2 APK from the phone...", flush=True)
        adb.run("pull", S2_DOWNLOAD, str(source))
        identity = apk_tools.apk_identity(source)
        if (identity["sha256"] != S2_SHA256 or identity["package"] != PACKAGE
                or identity["version"] != S2_VERSION or identity["debuggable"]):
            raise PatchError("error_apk_identity", detail="The copied S2 APK did not match the verified download.")
        manifest = apk_manifest(source)
        try:
            label = set_label(manifest, APP_NAME)
        except ValueError as error:
            print(f"Keeping the game's launcher name ({error}).")
            label = manifest
        if label != manifest:
            renamed = folder / "renamed.apk"
            apk_tools.rewrite_apk(source, renamed, {"AndroidManifest.xml": label})
            source = renamed
        signed = folder / "s2-update.apk"
        apk_tools.sign_v2(source, signed, (BUNDLE / "key" / "key.pk8").read_bytes(), cert)
        prepared = apk_tools.apk_identity(signed)
        if (prepared["package"] != PACKAGE or prepared["version"] != S2_VERSION
                or prepared["debuggable"] or prepared["signers"] != signers):
            raise PatchError("error_apk_identity", detail="The re-signed S2 APK failed its identity check.")
        if adb.installed_identity() != installed:
            raise PatchError("error_apk_identity", detail="The installed game changed. Close other patchers and retry.")
        print("Installing S2 over the existing game...", flush=True)
        adb.install(signed)
    print("S2 APK installed. Open the game, finish its downloads, then run the translation patcher.")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True, help="Phone serial from adb devices")
    args = parser.parse_args()
    work = Path(__file__).resolve().parents[1] / "build" / "s2-update"
    try:
        _recover(Adb(work, serial=args.serial, android_user=0), work)
    except (PatchError, OSError, ValueError, zipfile.BadZipFile, subprocess.TimeoutExpired) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
