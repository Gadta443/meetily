# Resume notes (lead session e9efc500-385f-4a6e-9336-f1d36e803aea)

STATUS: DONE

Ray is AFK and said "keep going till we done". Push progress to his phone with
`~/Developer/meetily-ops/notify.sh "Title" "Message"`. Don't install a new Meetily build until ALL three features
are built (one install, then Ray grants permissions once). Do not ask Ray questions; decide sensibly and note it.

## Ray's decisions (2026-11-27)
1. Self-improvement: auto-apply lessons (glossary, rules, examples) from Claude reviews + Ray's edits; every change
   logged + undoable; transcript guard stays on.
2. Claude reviews the first 10 meetings (full transcript + notes OK to send). Results on ONE private claude.ai
   scorecard page. Job stops after 10.
3. Auto-record Zoom / Teams / Slack (huddles) / Google Meet: FULLY SILENT, auto-stop when the call ends, then notes.

## Plan / progress (update as you go)
- [x] T01 Me vs Others, T02 echo cancellation, thinking off, T03 guarded notes (CI 6/6 tests pass, run 45988655313)
- [x] Meetily settings: custom-openai -> LM Studio qwen/qwen3.5-9b, temp 0.3, top_p 0.8; built-in 4B deleted
- [x] T04 auto-record: built, CI green (run 45993302771), merged into me-vs-others
- [x] T05 meeting memory + LM Studio 32k load: built, CI green (run 45993081838), merged
- [x] T06 review pipeline: tested end to end; output ~/MeetingReviews (not ~/Documents: launchd can't write there); scorecard https://claude.ai/artifact/CrjeBkahPdLeb5YHH92uwW; LaunchAgent com.ray.meetily-review (600 s) running
- [x] Login item: Meetily (hidden) in login items; LaunchAgent com.ray.lmstudio-server runs ~/Developer/meetily-ops/lmstudio-server.sh
- [x] Final CI build run 46021420441 (42 tests green) (merged branch) -> download artifact, install to /Applications (quit meetily first), final ntfy, mark STATUS: DONE, remove resume agent (launchctl bootout com.ray.meetily-resume)

If builders' worktrees have uncommitted/committed work after an interruption: review their branch diff, then merge into me-vs-others.
