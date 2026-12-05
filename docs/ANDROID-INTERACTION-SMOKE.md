# Android game interaction smoke test

Device: V2230A ARM64, Lilyco WebView host 75c0f69, downloaded Android ABI1 r5.
Test archive: engine demo XP3 (two entries, five parsed scenes).

Baseline: WebView reported a 360×666 CSS viewport and 2×2 stage.
New Game hid the title but could not find chapter s001 in the archive.

Candidate: used USB ADB WebView DevTools request interception for the modified
main.js and style.css; no changes to the installed pinned release archive.

- Stage measured 320×180 CSS px after reload.
- New Game began the loaded *start scene when no chapter chart existed.
- Touch advanced from the first dialogue to the second and third.
- Save slot 1 recorded effect index 5. After advancing, Load restored the exact
  saved dialogue.
- A separate physical ADB input tap advanced dialogue from …… to よし。
- A physical ADB input tap opened backlog with seven entries; Close dismissed it.

Not verified: real branching choices, complete game assets, background/character
rendering, audio, full offline gameplay, or the packaged release of this fix.
The demo lacks the referenced background, character, and BGM archives.
