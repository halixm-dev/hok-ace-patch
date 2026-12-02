# Replace the C++ pairing with Rust

Status: ready-for-agent

Not blocking: until this passes, the Flutter APK ships today's C++ pairing under ADR-025's exception.

- [ ] Port BoringSSL's SPAKE2 variant on `curve25519-dalek` with the rustls key export (ADR-025, trap T9). Match the test vectors from today's `libhokace_adb.so`.
- [ ] Pair with a real `adbd` on at least two phones. Record the result in the lab notebook.
- [ ] Swap the plugin's pairing call to Rust and delete `android/app/src/main/cpp` in the same change.
