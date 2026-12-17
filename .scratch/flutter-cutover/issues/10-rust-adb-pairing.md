# Replace the C++ pairing with Rust

Status: ready-for-agent

Not blocking: until this passes, the Flutter APK ships today's C++ pairing under ADR-025's exception.

- [x] Port BoringSSL's SPAKE2 variant on `curve25519-dalek` with the rustls key export (ADR-025, trap T9). Match the test vectors from today's `libhokace_adb.so`.
- [x] Pair with a real `adbd` on at least two phones (`cargo run -p hokace-adb --example adb_pair -- <host:port> <code> [key-dir]`). Record the result in the lab notebook. **Done 2026-12-17:** Redmi Note 9 Pro (`ebad528e`, Android 15) and Mi 10T Pro (`f15a72e`, Android 12/MIUI `V140`) both paired successfully with the exact `cargo run` example (exit `0`); see [pairing evidence](../../../docs/evidence/2026-12-17-rust-adb-pairing.md).
- [ ] Swap the plugin's pairing call to Rust and delete `android/app/src/main/cpp` in the same change.
