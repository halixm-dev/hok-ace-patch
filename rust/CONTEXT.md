# Rust migration and standalone ports

## Inputs

- For the whole-app migration, read [MAP.md](MAP.md) for current unit state, [HANDOFF.md](HANDOFF.md) for where to resume, and [DECISIONS.md](DECISIONS.md) for decisions. The [Cargo workspace](hokace/Cargo.toml) and [pipeline baselines](app-cases/) supply code and fixtures.
- For the Python extension ports, start in [stale-blocks-rs](stale-blocks-rs/), [outside-ranges-rs](outside-ranges-rs/), or [mean-abs-diff-rs](mean-abs-diff-rs/). Read [crates](../crates/CONTEXT.md) for the app's codec bindings.

## Process

1. Keep Python as the reference until the lift. Follow the unit plan and record results in the migration map.
2. For an existing switch-on block, use the port tooling and keep its recorded inputs valid.

## Outputs

- The migration produces Rust modules and parity records. `app/build_exe.py` builds the Windows `stale_blocks_rs` extension under `build/native/stale_blocks_rs/`.

## Check

- Use [pipeline_case.py](harness/pipeline_case.py) for whole-pipeline baselines and the checks below for standalone ports.

## Standalone port checks

- **Native block scan**: `rust/stale-blocks-rs` must match `tools/block_scan` on every recorded case; after any change to either, re-record and run `rust-anything gate rust/stale-blocks-rs` (lab notebook, 2026-11-27). The switch-on block falls back to Python where the module is missing (a source run without it, an Android build without the `stale_blocks_rs` wheel `android/native/build_rust_wheels.py` makes); the frozen `--smoketest` fails unless the native scan loaded. Change that block only with `rust-anything enable` / `disable`.

- **Research pixel comparisons.** `check_graphics.py`'s byte comparisons (`tools/research/pixel_diff.outside_ranges` and `.mean_abs_diff`) in Rust (PyO3), one rust-anything port each, switched on by its marked block in `tools/research/pixel_diff/__init__.py`; each crate's recording fingerprints the file with the other's block in it, so after enabling or disabling one, re-record both with `--inputs <crate>/test-inputs.jsonl`; research only, built by hand (`rust-anything build`), the Python runs where it is not built
