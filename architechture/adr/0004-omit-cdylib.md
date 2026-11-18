# ADR-0004: Omit `cdylib` crate type

- **Status:** Accepted
- **Date:** 2026-11-18
- **Tags:** build, windows, linking

## Context

With the full Tauri/Windows dependency graph, MinGW debug links can fail with “export ordinal too large” when `cdylib` is enabled.

## Decision

In `src-tauri/Cargo.toml`, ship only `staticlib` + `rlib`. Prefer the MSVC Rust toolchain on Windows.

## Consequences

- Do not re-add `cdylib` without a measured need and a verified toolchain.
- Documented in README / `AGENTS.md` so agents do not “fix” the crate types.
