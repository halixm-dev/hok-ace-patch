# Replace the C++ pairing with Rust

Status: ready-for-agent

Not blocking: until this passes, the Flutter APK ships today's C++ pairing under ADR-025's exception.

- [ ] Port BoringSSL's SPAKE2 variant on `curve25519-dalek` with the rustls key export (ADR-025, trap T9). Match the test vectors from today's `libhokace_adb.so`.
- [ ] Pair with a real `adbd` on at least two phones. Record the result in the lab notebook.
- [ ] After ticket 02 supplies the plugin and the live pairing gate passes, switch Flutter's pairing call to Rust. Keep `android/app/src/main/cpp` for the Kotlin fallback build until that app retires.
