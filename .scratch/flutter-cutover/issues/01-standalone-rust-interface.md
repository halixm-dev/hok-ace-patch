# Expose a standalone Rust interface for Flutter

Status: ready-for-agent

- [ ] Implement the native app-facing interface and generate reproducible `flutter_rust_bridge` v2 bindings. Document typed inputs, results, errors, progress, logs and Stop/Close semantics.
- [ ] Replace remaining Python host callbacks reached by the shipped workflows. Connect the native Android checkpoint entry point to the platform clock and coordinator.
- [ ] Exercise Windows and Android app entry points without starting or importing Python. Compare English and Indonesian results to the pipeline baselines and verify the PC transaction and owned-run recovery fixtures.

The complete Rust PC catalog build is wired into the opt-in PC workflow. It matched 483 files per language and warm cache reuse using the restored game as a read-only source.

Registry and launcher discovery and the Toolhelp process guard are implemented in the Rust Windows host. The application fixture verified both paths with the equivalent Python callbacks disabled.

The Rust PC job owns saved state, observed-file verification and interrupted-run recovery. The standalone executable passed the six-step Check, English Install, Indonesian Switch and Restore fixture on copies of packages 0 and 10. Reports, logs, state bytes and game-file hashes matched the reference.

Android checkpoint input auditing, receipt publication, inspection, completed-output copy, attempt reset and kept-delta publication run in Rust. The combined native switches run fresh Translate and Remove checkpoints in Rust, including the update guard, kept-delta rebuild, mixed-package cache, scratch staging, pending delta and elapsed time. The existing app supplies local time for delta metadata and receives mixed-package counters. The real-staging desktop fixture matched English, Indonesian switch and Remove with Python staging disabled.

Rust measures the reusable checkpoint identity from verified files and the coordinator's evidence. The 16 identity cases matched Python, including changed snapshots, changed engines and invalid kept records.

Rust also measures the Android Re-download plan, reads its kept evidence and publishes the completion marker. Eleven private fixtures matched Python. Kotlin still owns approval, deletion and recovery.

The Android preparation bridge can use Rust for the normal and access APKs and v2 signing. The Java signer owns RSA. All 14 desktop cases matched the Python bridge, including signing failures. The actual Java callback still needs a phone run.

Rust checks both Android catalogs and the five codecs at startup. The core entry point needs only the two catalog files. Desktop parity passed with the Python diagnostic and catalog helpers disabled. The current bridge still verifies imports for the hybrid application's fallback paths.

The Kotlin coordinator can now call startup directly through JNI. A plain JVM produced the same report as the native bridge and checked Unicode paths, catalog errors and immutability. The opt-in coordinator and APK preparation use Rust preflight directly. APK preparation also rewrites and signs both APK roles in Rust through the existing Java signer. The private ARM64 probe matched Python's entries and stable signer and verified cleanup after a signing failure.

The opt-in coordinator also streams the snapshot into Rust through JNI and calls Rust for its receipt and owned-attempt reset. Desktop parity covered the extracted files, manifest, stream digest, receipt, unsafe reset refusals and provider I/O errors. The coordinator still owns the Android pipe, live verification and journal. The private ARM64 startup and snapshot probes passed.

The coordinator now inspects saved builds, copies completed output, computes Translate and Remove finalization plans, and counts results through direct Rust calls. The JVM matched the Python bridge on copied bytes and receipts, plans, results and refusals. Direct Rust also measures checkpoint identity and both storage budgets using the coordinator's live evidence. The JVM matched the identities and budgets. Fresh Translate and Remove use the direct checkpoint call with a platform clock and diagnostics callback.

The private ARM64 staging probe matched the desktop Python hashes and reopened the receipts for English, an Indonesian switch and Remove with Python stopped. The private ARM64 Re-download probe matched the reference review and kept marker for a combined Watchdog and texture failure. Fresh Translate and Remove also promoted or cleared the legacy delta through Rust. Live game apply and recovery remain separate gates.

The [runtime call inventory](../../../rust/research/wxq-patch-runtime.md) identifies the shipped installer callers. The Rust PC path covers their transaction, launcher-file checks, discovery and QtsVFS staging. The older runtime commands stay in the reference bundle.

Windows phone hosts can call `hokace_core::patcher_core::run_process` directly. The current Python UI uses the same entry point. The Android native host calls Rust for the engine and APK role diagnostics. See the [host contract and replay evidence](../../../rust/HANDOFF.md#standalone-host-work-2026-12-02).
