# Move the Android stores and journals into the core

Status: ready-for-agent
Blocked by: 06

Move the Kotlin file stores to Rust. Keep the shell-provider and worker-starter preferences in their existing Android `SharedPreferences`.

- [ ] Port each store so it reads and writes the existing formats byte for byte, with the same atomic replacement.
- [ ] Read and write the legacy provider and worker-starter preferences through the Kotlin adapter. Check that Kotlin sees the latest Flutter selection and Flutter sees a selection made in Kotlin.
- [ ] Load every ticket 06 fixture and the shared `run_artifacts` vectors. Round-trip Rust-written records through the Kotlin readers, including journals, receipts, and pristine delta metadata. Carry the matching JVM unit tests over as Rust tests, or record why one is dropped.
