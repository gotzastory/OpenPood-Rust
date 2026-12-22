# Architecture Decision Records (ADR)

Decisions we made while building OpenPood. One file per decision — add a new numbered file when something structural changes; do not rewrite history in place (supersede instead).

## Index

| ID | Title | Status |
|----|-------|--------|
| [0001](0001-brownfield-ipc-typeless.md) | Brownfield IPC via `typeless` | Accepted |
| [0002](0002-multi-window-widget-main.md) | Multi-window widget + dashboard | Accepted |
| [0003](0003-dpapi-api-key.md) | API keys with DPAPI (not Stronghold) | Accepted |
| [0004](0004-omit-cdylib.md) | Omit `cdylib` crate type | Accepted |
| [0005](0005-updater-deferred.md) | Auto-updater deferred | Superseded by 0007 |
| [0006](0006-native-win32-host.md) | Call Win32 directly for paste (no PowerShell host) | Accepted |
| [0007](0007-signed-auto-update.md) | Signed auto-update from GitHub Releases | Accepted |

## When to add one

New window topology, IPC pattern, secret storage, packaging/crate-type, or intentionally deferred major feature → new `NNNN-kebab-title.md`.

System map (not decisions): [../../ARCHITECTURE.md](../../ARCHITECTURE.md).
