# OpenPood verification map

The maintained list of user-facing features and how to prove each one in the real app. Read the parent `SKILL.md` first (launch, doctor, cleanup, data safety), then use the matching file below.

## Baseline preconditions

- `openpood-verify.ps1 launch` printed `READY` and `doctor` prints `doctor: OK`.
- The profile is the seeded one: onboarding done, no API key, empty dictionary and history, autostart off.
- The dashboard is open: `Start-Process .\src-tauri\target\debug\openpood.exe`, then `node .agents/skills/verify-openpood/cdp.mjs wait main 30`.

## Features

| ID | File | Surface |
|---|---|---|
| dashboard-open | [dashboard-open.md](dashboard-open.md) | tray / second launch → `main` |
| dictionary | [dictionary.md](dictionary.md) | `main` `#/dictionary` |
| settings | [settings.md](settings.md) | `main` `#/settings` |
| history | [history.md](history.md) | `main` `#/history` |

Not mapped yet: onboarding (`surface=onboarding`, needs a profile with `onboardingCompleted: false`), widget recording states, dictation/translate end to end (needs key + mic, see SKILL.md).

## Driving conventions

- Every `eval` that waits for UI polls inside a Promise; never read once right after a click.
- Fill React inputs with the native value setter plus an `input` event (`change` for selects). Click with `.click()`.
- Cause changes through the UI only. `window.typeless` may be used to read state for a second view, never to make the change under test.

## Proof and skip reporting

- UI proof: the `eval` result that asserts the expected element + a `shot` of the end state.
- Mutation proof: the store file from `%APPDATA%\com.openpood.desktop\`, copied to the evidence dir before cleanup.
- Name the feature ID and the entry point with each artifact.
- An unreachable path is reported with the command tried and the unmet precondition. Do not weaken the journey to pass.
