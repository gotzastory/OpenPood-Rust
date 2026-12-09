# Dictionary

Words the STT/LLM should know (hint list) and exact-match correction rules applied after transcription. UI: `src/pages/dictionary.tsx`; store: `dictionary.json` via `src-tauri/src/storage/dictionary.rs`.

## Sub-features

- `words-add` add a word from `#dict-input`.
- `words-remove` remove a word with its chip's `ลบคำ <word>` button.
- `rules-add` add a `from → to` correction on the `กฎแก้คำ` tab.
- `rules-remove` remove a rule (`ลบ correction rule <from> ไป <to>`).

## How to get to it (user POV)

Sidebar `คำศัพท์`. Tabs `คำที่ต้องการให้รู้จัก` (words) and `กฎแก้คำ` (rules).

## Driving it with cdp.mjs

Preconditions: baseline; dictionary empty.

- **Navigate.** `cdp.mjs eval main 'new Promise(r=>{const go=()=>{const b=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==="คำศัพท์"); if(!b) return setTimeout(go,300); b.click(); const w=()=>document.querySelector("#dict-input")&&!document.querySelector(".dictionary-add-button").disabled?r(location.hash):setTimeout(w,200); w();}; go();})'` → `"#/dictionary"`.
- **Add word.** `cdp.mjs eval main '(()=>{const i=document.querySelector("#dict-input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(i,"VerifyWord42"); i.dispatchEvent(new Event("input",{bubbles:true})); return new Promise(r=>setTimeout(()=>{document.querySelector(".dictionary-add-button").click(); setTimeout(()=>r(!!document.querySelector("[aria-label=\"ลบคำ VerifyWord42\"]")),800)},100));})()'` → `true`.
- **Side effect.** `%APPDATA%\com.openpood.desktop\dictionary.json` has `"words": ["VerifyWord42"]`. Copy it to evidence.
- **Remove word.** Click `[aria-label="ลบคำ VerifyWord42"]`; poll until it is gone and the empty text `ยังไม่มีคำในพจนานุกรม` shows; the file's `words` is `[]`.
- **Rules.** Click `#dictionary-tab-rules`, fill `#corr-from-input` and `#corr-to-input`, click the submit button in that form (text `เพิ่ม`). The list shows a remove button labelled `ลบ correction rule <from> ไป <to>`; the file's `corrections` has `{ "from", "to" }`.
- **Proof.** `cdp.mjs shot main <evidence>\dictionary-added.png` plus the copied `dictionary.json`.

## Gotchas

- The add button is disabled until the list loads (`words === null`); wait for it to enable before clicking.
- Proven end to end on 2026-12-10 (words-add).
