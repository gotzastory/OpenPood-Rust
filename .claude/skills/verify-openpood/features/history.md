# History

Past transcriptions grouped by day, with search and paging. UI: `src/pages/history.tsx`; IPC: `list_history`, `history_stats`, `clear_history`; store: encrypted `history.json`.

## Sub-features

- `list` day groups (`section[aria-label=<day>]`) of `HistoryEntryCard`s.
- `search` filter by text/word/model via `[aria-label="ค้นหาประวัติ"]`.
- `paging` `nav[aria-label="หน้าประวัติ"]`.
- `clear` clear all history.

## How to get to it (user POV)

Sidebar `ประวัติการถอดเสียง`.

## Driving it with cdp.mjs

Preconditions: baseline profile has no history, and entries are only created by a real dictation (needs key + mic).

- **Empty state.** Navigate; assert the page heading `ประวัติการถอดเสียง` and no `section[aria-label]` groups.
- **Search / paging / clear on real entries.** Not reachable with the seeded profile. Report as unverified with this reason.

## Gotchas

- Never drive or screenshot History against the user's real profile: entries are sensitive.
- Seeding `history.json` by hand does not work; it is DPAPI-encrypted per user.
