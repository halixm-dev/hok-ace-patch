"""Cross-build the Android coordinator's standalone Rust JNI library."""

from __future__ import annotations

import argparse
import os
from pathlib import Path

from build_rust_wheels import API, ROOT, TARGET, _build, inspect_elf


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ndk", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=ROOT / "android/wheels/native-host")
    args = parser.parse_args()
    linker = args.ndk.resolve() / "toolchains/llvm/prebuilt/windows-x86_64/bin" / f"{TARGET}{API}-clang.cmd"
    if not linker.is_file():
        raise SystemExit(f"No NDK linker at {linker}")
    env = dict(os.environ,
               CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=str(linker),
               CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 "
               "-C link-arg=-Wl,-z,common-page-size=16384")
    binary = _build(ROOT / "crates/hok_android", env, args.work.resolve())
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
