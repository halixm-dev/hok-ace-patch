# hokace workspace

The Rust migration's one Cargo workspace (`../DECISIONS.md`, ADR-012). `core/` is the shared core;
the front ends join as members when their wave starts (`../MAP.md`).
`qtsvfs/` calls the game's own `QtsVFS.dll` for the PC edition (ADR-021) and asks Windows' Restart Manager
which apps hold a game file (`holders.rs`); it is the one desktop member with `unsafe`.

```bat
cargo test --manifest-path rust\hokace\Cargo.toml
cargo build --manifest-path rust\hokace\Cargo.toml --target aarch64-linux-android
```

The Android build needs the NDK's linker; see `../../tools/ci/build_flutter_android.ps1`.
