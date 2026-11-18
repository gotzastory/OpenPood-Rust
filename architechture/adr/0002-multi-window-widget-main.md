# ADR-0002: Multi-window widget + dashboard

- **Status:** Accepted
- **Date:** 2026-11-18
- **Tags:** windows, ux, tauri

## Context

Dictation must paste into whatever app the user was using. A single dashboard window would fight focus and screen space during recording.

## Decision

Two WebView windows:

| Label | Role |
|-------|------|
| `widget` | Persistent always-on-top recording overlay (`tauri.conf.json`) |
| `main` | Dashboard on demand; close **hides** instead of quitting |

Tray and single-instance focus `main`. Both labels stay listed in `capabilities/default.json`.

## Consequences

- Close-handler special-cases `main`.
- Capability / permission changes must consider both windows.
- Window helpers live in `runtime/window.rs` with state in `AppState`.
