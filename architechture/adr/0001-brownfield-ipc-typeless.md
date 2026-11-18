# ADR-0001: Brownfield IPC via `typeless`

- **Status:** Accepted
- **Date:** 2026-11-18
- **Tags:** ipc, frontend, tauri

## Context

OpenPood is an Electron → Tauri port. The UI needs a stable way to call Rust commands and listen for events without scattering raw `invoke` / `listen` calls.

## Decision

Use the default Tauri **brownfield** IPC pattern (commands + events), not Isolation. All frontend IPC goes through a single façade: `src/lib/typeless.ts`.

## Consequences

- New IPC always updates together: Rust command + `lib.rs` registration + `typeless` method + `types.d.ts` when shapes are shared.
- Easier port and grep surface; Isolation pattern stays out of scope unless security requirements change.
