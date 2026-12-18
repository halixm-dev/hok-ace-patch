"""Cross-build the Rust wireless debugging pairing JNI library (`libhokace_adb_rs.so`)."""

from __future__ import annotations

import argparse
import os
import subprocess
from pathlib import Path

from build_rust_wheels import ROOT, TARGET, inspect_elf

API = 29


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ndk", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=ROOT / "android/wheels/adb-jni")
    args = parser.parse_args()
    linker = args.ndk.resolve() / "toolchains/llvm/prebuilt/windows-x86_64/bin" / f"{TARGET}{API}-clang.cmd"
    ar = args.ndk.resolve() / "toolchains/llvm/prebuilt/windows-x86_64/bin" / "llvm-ar.exe"
    if not linker.is_file():
        raise SystemExit(f"No NDK linker at {linker}")
    env = dict(
        os.environ,
        CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=str(linker),
        CC_aarch64_linux_android=str(linker),
        AR_aarch64_linux_android=str(ar),
    )
    subprocess.run(
        [
            "cargo",
            "build",
            "--locked",
            "--release",
            "--target",
            TARGET,
            "-p",
            "hokace-adb-jni",
        ],
        check=True,
        env=env,
        # From the workspace folder, so rustup and cargo pick up rust-toolchain.toml
        # and .cargo/config.toml (the 16 KiB page-size linker flags).
        cwd=ROOT / "rust/hokace",
    )
    binary = ROOT / "rust/hokace/target" / TARGET / "release" / "libhokace_adb_rs.so"
    if not binary.is_file():
        raise SystemExit(f"Built library missing: {binary}")
    native = binary.read_bytes()
    elf = inspect_elf(native)
    if elf["machine"] != 183 or not elf["aligned_16k"]:
        raise SystemExit(f"{binary.name}: expected 16 KiB-aligned ARM64 ELF")
    target = args.output / "arm64-v8a" / binary.name
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(native)
    print(f"Built {target}")


if __name__ == "__main__":
    main()
