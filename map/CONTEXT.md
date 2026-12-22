# OpenPood system map

Find what a change touches before you open code. Pick one card, then open the cited lines.

## Inputs

- `map/CONTEXT.md` (reference): this hub
- One card from the table below

Open a second card only when the first card names it under "If you change this".

## Do NOT load

- `ARCHITECTURE.md` as a whole. Open only the section a card names.
- All cards at once, or source files over 500 lines as a whole. Open them at the cited line.
- `node_modules/`, `dist/`, `src-tauri/target/`, lockfiles, release notes
- `.agents/skills/` in bulk. Load one skill by name.

## Cards

| Your change touches | Card |
|---|---|
| A setting, its default, saving, the Settings page | [app-settings](objects/app-settings.md) |
| Busy, recording state, cancel flags, widget colour state | [run-state](objects/run-state.md) |
| Hotkey to pasted text: order of steps, cancel, history | [dictation-run](processes/dictation-run.md) |
| Pasting into the other app, clipboard save and restore, focus | [safe-paste](processes/safe-paste.md) |
| Something with no card: history, hotkeys, widget, local models, IPC command, provider | [effects](effects.md) |

No card fits? Check [effects](effects.md), then use [Where to start](../ARCHITECTURE.md#L428) in ARCHITECTURE.md.

## Names that collide

- `run_transcription` is a command in `commands/transcription.rs` and the pipeline in `pipeline/mod.rs`.
- `WidgetSettings` is where the widget sits. `WidgetState` is what it is doing.

## Card rules

- Code wins. If a card and the code differ, fix the card in the same PR.
- A card holds shape and blast radius. Rules stay in ARCHITECTURE.md, reasons in the ADRs. Link, do not copy.
- Write each citation as a link whose text is a symbol on that exact line. `python -I _tools/links.py` checks it.
- `Status: verified <date> @ <commit>` only after every citation was opened. Otherwise `Status: draft`.
