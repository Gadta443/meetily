# Resume notes (lead session e9efc500-385f-4a6e-9336-f1d36e803aea)

STATUS: IN PROGRESS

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
- [ ] T04 auto-record (Rust + frontend) - spec tasks/T04-auto-record.md - Sonnet builder in worktree ../meetily-t04 (branch t04-auto-record)
- [ ] T05 meeting memory + learning from edits (+ LM Studio 32k load) - Sonnet builder in ../meetily-t05 (branch t05-memory)
- [ ] T06 review pipeline: ~/Developer/meetily-ops/review (review_watch.py, REVIEW_PROMPT.md, scorecard_page.py) - written; test with REVIEW_TEST=1 REVIEW_APP_DIR/REVIEW_OUT on scratch copy; then publish empty scorecard, install LaunchAgent com.ray.meetily-review (600 s)
- [x] Login item: Meetily (hidden) in login items; LaunchAgent com.ray.lmstudio-server runs ~/Developer/meetily-ops/lmstudio-server.sh
- [ ] One CI build, install, final ntfy, mark STATUS: DONE, remove resume agent (launchctl bootout com.ray.meetily-resume)

If builders' worktrees have uncommitted/committed work after an interruption: review their branch diff, then merge into me-vs-others.
