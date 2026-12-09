# Settings

Provider, API key, model, language, shortcuts, output/translate, mic and duration. UI: `src/pages/settings.tsx`; IPC: `get_settings` / `set_settings`; store: `config.json` via `src-tauri/src/storage/settings.rs`.

## Sub-features

- `form-save` edit fields and press `บันทึกการตั้งค่า`.
- `api-key` enter a key; it is stored DPAPI-encrypted and never comes back to the UI.
- `shortcuts` change a hotkey from its modal (`เปลี่ยนคีย์ลัด <name>`); saves on its own.

## How to get to it (user POV)

Sidebar `การตั้งค่า` (bottom).

## Driving it with cdp.mjs

Preconditions: baseline (no key saved).

- **Navigate.** Click the button whose text is `การตั้งค่า`; poll for `#settings-language`.
- **Change language.** `const s=document.querySelector("#settings-language"); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype,"value").set.call(s,"th"); s.dispatchEvent(new Event("change",{bubbles:true}));`
- **Save.** Click the button whose text is `บันทึกการตั้งค่า`; poll for the toast text `บันทึกแล้ว`.
- **Side effect.** `config.json` has `"language": "th"`.
- **API key (secret handling).** Fill `#settings-api-key` with a fake value such as `sk-verify-fake`, save. `config.json` must not contain `sk-verify-fake` (search the file); `apiKeyEncrypted` is non-empty; after navigating away and back, `#settings-api-key` is empty with the "saved" placeholder.
- **Proof.** Screenshot after the toast and the copied `config.json`. Do not screenshot with a real key typed in.

## Gotchas

- Hotkey changes register real global shortcuts while the app runs.
- Never use a real key here: the dashboard calls the provider for credits on load.
- Not yet driven end to end; if a step fails, record it here.
