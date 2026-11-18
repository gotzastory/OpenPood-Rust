# ADR-0003: API keys with DPAPI (not Stronghold)

- **Status:** Accepted
- **Date:** 2026-11-18
- **Tags:** security, secrets, windows

## Context

Settings store an AI provider API key on disk. MVP is Windows-only. Stronghold adds plugin UX and a password/unlock model we do not need yet.

## Decision

Encrypt the API key at rest with Windows **DPAPI** in `crypto.rs`. `get_settings` redacts `apiKey` to `''` and exposes `hasApiKey` only.

## Consequences

- Non-Windows builds cannot protect keys the same way — acceptable while product stays Windows MVP.
- Revisit Stronghold / cross-platform store if leaving Windows-only (see roadmap).
- Never log, commit, or return plaintext keys over IPC.
