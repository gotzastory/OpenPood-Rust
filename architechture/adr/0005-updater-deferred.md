# ADR-0005: Auto-updater deferred

- **Status:** Accepted (deferred)
- **Date:** 2026-11-18
- **Tags:** packaging, mvp-scope

## Context

Auto-update is useful for desktop apps but out of MVP scope. Frontend already has update-shaped APIs from the Electron port.

## Decision

Do not wire `tauri-plugin-updater`. Keep `typeless` update methods as intentional no-ops returning a disabled status.

## Consequences

- When enabling updater later: replace stubs, add plugin + capabilities via `.agents/skills/tauri-app-updater`, and supersede this ADR.
- Agents must not treat empty update APIs as bugs to “finish” unless asked.
