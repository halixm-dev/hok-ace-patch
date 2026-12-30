# hokace workspace

The Rust migration's one Cargo workspace (`../DECISIONS.md`, ADR-012). `core/` is the shared core;
the front ends join as members when their wave starts (`../MAP.md`).
`qtsvfs/` calls the game's own `QtsVFS.dll` for the PC edition (ADR-021) and asks Windows' Restart Manager
which apps hold a game file (`holders.rs`); it and `luacheck/` are the desktop members with `unsafe`.
`devtools/` holds the repository's generators and checks, and `luacheck/` runs the S2 Lua hooks in a vendored
Lua 5.4; neither ships.

```bat
cargo test --manifest-path rust\hokace\Cargo.toml
cargo build --manifest-path rust\hokace\Cargo.toml -p hokace-bridge -p hokace-adb-jni --target aarch64-linux-android
```

The Android build needs the NDK's linker; see `../../tools/ci/build_flutter_android.ps1`.
