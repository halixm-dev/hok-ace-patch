# Bridge the Android platform services

Status: ready-for-agent

- [ ] Keep the Kotlin plugin limited to Shizuku, the Binder user service and Android package installation. Cover service readiness, permission changes, disconnects and package installation results at the bridge.
- [ ] Verify Android wireless-debugging pairing interoperability before replacing today's C++ path. Preserve the existing path until pure-Rust SPAKE2 and TLS key export meet ADR-025 on real devices.
- [ ] Build the Android ARM64 app dependencies and verify the bridge on a physical device. Preserve the package ID, app signing identity and recovery state format.
