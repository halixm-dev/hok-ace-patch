# Remaining Rust research checks

Status: ready-for-agent

## Problem

ADR-011 ports the `tools/research` checks and workflow generators to Rust. Most have parity evidence ([Wave 9](../../rust/MAP.md)); the rest are listed in the ticket. This was ticket 07 of the [Flutter cutover](../flutter-cutover/spec.md) until 2026-12-02. It moved out because the Flutter release does not depend on it.

## Implementation decisions

- Keep each Python reference check until its Rust replacement passes parity.
- Keep one-off probes and shipped artwork out of this work (ADR-011).
- A check that the Flutter release needs goes to [cutover ticket 12](../flutter-cutover/issues/12-offline-parity.md), not here.

## Tickets

| # | Ticket | Depends on |
|---|---|---|
| 01 | [Port the remaining checks](issues/01-remaining-checks.md) | |

## Out of scope

The Flutter app and its release.
