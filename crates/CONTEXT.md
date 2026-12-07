# Native bindings used by the patchers

## Inputs

- Read [hok_bc7](hok_bc7/), [hok_astc](hok_astc/), [hok_codecs](hok_codecs/), or [hok_android](hok_android/) for the affected binding. The Windows build starts at [build_exe.py](../app/build_exe.py). The Android wheels start at [build_rust_wheels.py](../android/native/build_rust_wheels.py).
- Use [bc7_mode6.py](../tools/bc7_mode6.py) as the BC7 reference and [hokace-codecs](../rust/hokace/codecs/) for the ASTC port.

## Process

1. Preserve the Python reference behavior at the binding boundary.
2. Verify the native path and its packaging using the codec-specific checks below. For the native block scan, use the [Rust port guide](../rust/CONTEXT.md).

## Outputs

- The Windows build writes `hok_bc7.pyd` and `hok_astc.pyd` under `build/native/`. Android uses native wheels built for ARM64.

## Check

- Use the codec-specific parity checks below and the Windows frozen `--smoketest <out-dir>` for changes to the freeze.

## Codec parity

- **Native BC7**: `crates/hok_bc7` must give the bytes and decoded pixels of `bc7_mode6`'s Python modes (`_mode6`, `_separate`, `_mode7_python`) and `encode_block`'s Python search; check any change to either with `tools/research/check_bc7_native.py` and `tools/research/bc7_corpus.py replay --backend native --final` (lab notebook, 2026-11-26). The frozen `--smoketest` fails unless the native search ran through mode 7. Source runs fall back to Python when it is not built; `HOK_BC7_ENCODER=native|python` requires one.
- **Native ASTC**: `crates/hok_astc` must give the `astc_encoder` wheel's bytes on every call of both codec taps (`cargo run --release -p hokace-codecs --example tap -- <tap>`, and through `mobile_graphics._encode_astc` with `HOK_ASTC_ENCODER=native`). `mobile_graphics` uses it when it loads and falls back to the wheel otherwise; `HOK_ASTC_ENCODER=native|python` requires one. The frozen `--smoketest` fails unless it loaded and matched the wheel. On Android, `build.gradle.kts` installs the ARM64 wheel `android/native/build_rust_wheels.py` builds, and the `astc_encoder` wheel stays installed as the fallback (`mobile_graphics` imports it at load, and the codec gate requires it); each build writes `ASTC encoder: native|python` at the top of its `build.log`. The old wheel was built with `-ffp-contract=fast`, so the phone's texture bytes may differ from it; on the Mi 10T Pro device cycle every applied file matched the wheel's run byte for byte (lab notebook, 2026-12-02).
