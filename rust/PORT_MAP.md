# Port map: hok-ace-android-en

2 of 11 units have a Rust port; **3 changed upstream** since they were recorded: re-record them and run `diff`.

## Ports

| Unit | Crate | In Rust | Kept in the original | Cases | Last diff | Original |
| --- | --- | --- | --- | ---: | ---: | --- |
| `tools/block_scan/__init__.py` | `rust/stale-blocks-rs` | `stale_blocks` | `premultiplied_diff`, `block_mismatch` | 0 | not run | **changed**: `rust-anything record rust/stale-blocks-rs` |
| `tools/research/pixel_diff/__init__.py` | `rust/mean-abs-diff-rs` | `mean_abs_diff` | `outside_ranges`, `sprite_diff` | 0 | not run | **changed**: `rust-anything record rust/mean-abs-diff-rs` |
| `tools/research/pixel_diff/__init__.py` | `rust/outside-ranges-rs` | `outside_ranges` | `mean_abs_diff`, `sprite_diff` | 0 | not run | **changed**: `rust-anything record rust/outside-ranges-rs` |

## Not ported yet

In the order `analyze` suggests.

| Unit | Status | Lines | Exports | Readiness |
| --- | --- | ---: | ---: | ---: |
| `tools/research/career_atlas/` | ready | 227 | 11 | 60 |
| `tools/research/latin_line_break_probe/` | ready | 73 | 5 | 79 |
| `rust/generators/` | caution | 631 | 11 | 36 |
| `android/native/` | caution | 965 | 17 | 22 |
| `rust/harness/` | caution | 14797 | 293 | 0 |
| `tools/research/` | blocked | 16360 | 0 | 0 |
| `tools/` | blocked | 10904 | 0 | 0 |
| `android/app/src/main/python/` | blocked | 2159 | 0 | 0 |
| `app/` | blocked | 7133 | 0 | 0 |

4 of these units have no port on purpose (4 blocked, 0 kept in the original), so 5 units are left to port:

- `tools/research/`: blocked, Uses dynamic code (eval, new Function or computed imports)
- `tools/`: blocked, Uses dynamic code (eval, new Function or computed imports)
- `android/app/src/main/python/`: blocked, Uses dynamic code (eval, new Function or computed imports)
- `app/`: blocked, Uses dynamic code (eval, new Function or computed imports)

Regenerate with `rust-anything map --write`. Commit this file: when the original changes upstream, the next map marks every port whose recording it outdated.
