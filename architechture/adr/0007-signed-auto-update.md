# ADR-0007: Signed auto-update from GitHub Releases

- **Status:** Accepted (supersedes ADR-0005)
- **Date:** 2026-12-22
- **Tags:** packaging, updater

## Context

ADR-0005 deferred the updater for the MVP. The updater has since shipped.

## Decision

Use `tauri-plugin-updater` from Rust (`runtime/updater.rs`). It reads `latest.json` from GitHub Releases and verifies the signature with the public key in `tauri.conf.json`. The frontend goes through our own commands, so it needs no updater capability.

## Consequences

- Every release must be signed with the matching private key.
