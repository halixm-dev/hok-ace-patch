# Verify offline parity of the Flutter builds

Status: ready-for-agent
Blocked by: 05, 09, 11

- [ ] Compare both languages' app-case results and payload hashes from the release builds against the pipeline baselines.
- [ ] Run the writable PC Install, repeat Install, Switch and Restore on a disposable copy through the release GUI and its packaged Rust child. Exercise the Windows fake-ADB smoke and all 28 paired checkpoint scenarios through the release entry point.
- [ ] Exercise the ticket 06 saved-state fixtures through the release Android host. Verify Kotlin can read the resulting records and that the saved run resumes correctly. Include timeout, process death and UI reattachment checks from tickets 01, 02, 08 and 09. Keep game data disposable.
- [ ] Run any research check that this proof needs and that the Python reference still owns. Record the toolchain, game versions and any failure.
