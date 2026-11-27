# T05: Meeting memory (self-improvement) + LM Studio 32k load

Repo ~/Developer/meetily, Tauri 2 (Rust `frontend/src-tauri/src`, Next.js `frontend/src`). Work on branch
`t05-memory` in the worktree you were given. Read `tasks/T03-guarded-summary.md` and
`frontend/src-tauri/src/summary/guard.rs` first: summaries are checked against the transcript after generation.

## Goal
The notes get better over time. A local "meeting memory" file holds lessons; it is applied to every summary,
and it is updated automatically from (a) the user's edits to the notes and (b) external Claude reviews (a
separate script edits the same file; you only need to read it and keep the format). Every change is logged and
undoable.

## 1. File format: `<app data dir>/meeting_memory.json`
```json
{
  "version": 1,
  "glossary": [ {"heard": "Chill Fear", "correct": "Chilufya", "note": "accountant"} ],
  "people":   [ {"name": "Chilufya", "role": "accountant"} ],
  "rules":    [ "Payments the recorder promises to make are action items for Me." ],
  "examples": [ {"kind": "missed", "row": "| Pay K4,200 deposit to Mr. Phiri | Friday the fifth of December | ... | 13:25 |",
                 "section": "My Action Items", "why": "added by user", "meeting_id": "...", "at": "2026-11-27T10:00:00Z"} ],
  "changelog": [ {"at": "2026-11-27T10:00:00Z", "by": "user-edit|claude-review|manual", "change": "added example (missed)"} ]
}
```
`kind` is one of `missed` (should have been listed), `wrong` (should not have been listed), `corrected` (row fixed).
Missing file = empty memory. Unknown fields must be preserved when rewriting (use `serde_json::Value` round-trip or
`#[serde(flatten)] extra`). Writes are atomic (write temp + rename). Before every write, copy the current file to
`<app data dir>/meeting_memory_history/<UTC timestamp>.json` (undo = copy a snapshot back). Keep at most 200
snapshots (delete oldest).

## 2. Apply memory to every summary (Rust, `src/summary/`)
New module `src/summary/memory.rs`: load (tolerant: invalid JSON -> log warn, use empty memory, never crash).
In `processor.rs` `generate_meeting_summary`, before anything else:
- Glossary: replace each `heard` with `correct` in the transcript text, whole-word, case-insensitive (word
  boundaries on both sides; multi-word `heard` allowed). Use the corrected transcript for the LLM call AND for
  `guard_summary` (so quotes and owners match).
- Prompt: append a `**MEETING MEMORY (lessons from past meetings):**` block to the final-report system prompt
  (after ACCURACY_RULES, before SECTION-SPECIFIC INSTRUCTIONS) only when the memory is non-empty:
  "Known people:" list (name — role), "Rules:" list (max 15, newest first), and "Examples from past meetings:"
  (max 4 newest examples, each: kind, section, row, why). Keep the block under ~1,500 characters (truncate
  examples first). State that examples are for format and judgement only and must not be copied into this
  meeting's notes unless the transcript supports them.
- Unit tests: glossary replacement (case, word boundaries, multi-word, no partial-word replacement), prompt block
  construction (empty memory -> no block; limits applied), tolerant loading, unknown-field preservation.

## 3. Learn from the user's edits
Find where an edited summary is saved (BlockNote editor save in the meeting details page → a Tauri command that
writes `summary_processes.result` and/or `meeting_notes`; trace it). When the user saves an edited summary for a
meeting whose AI-generated original is available (the generated markdown; if the app overwrites it, store the
original first, e.g. use the existing `result_backup` column or add `ai_original` handling — pick the least
invasive option and explain it):
- Parse the action-item tables ("My Action Items", "Others' Action Items") of the original and the edited
  version (reuse guard.rs's section/table parsing — make the helpers `pub(crate)`).
- Rows in the edit but not the original → example `missed`; rows in the original but not the edit → `wrong`;
  rows whose Task cell matches (case-insensitive, trimmed) but other cells differ → `corrected` (store the edited
  row). Ignore the "Corrected by transcript check" and "Needs checking" sections.
- Append examples (keep the newest 30 overall), add one changelog entry per save ("user-edit: N missed, N wrong,
  N corrected"), snapshot + atomic write as above. Do this in Rust in a background task; never block or fail the
  save.
- Unit-test the diff logic on small markdown fixtures.

## 4. LM Studio: make sure the model is loaded with 32k context
LM Studio may (re)load the model with its default 8k context, which is too small for a 1-hour meeting. In
`src/summary/llm_client.rs` (or processor), before the final-report call, when the provider is CustomOpenAI and the
endpoint host is `localhost` or `127.0.0.1` on port 1234 (LM Studio):
- `GET http://<host>:1234/api/v1/models` → find the entry whose `key` equals the configured model; if it lists
  loaded instances with a context length ≥ 32768 (inspect the real response shape below), do nothing.
- Otherwise `POST http://<host>:1234/api/v1/models/load` with JSON `{"model": "<model>", "context_length": 32768}`.
  Log the outcome; any error → log warn and continue (never fail the summary because of this).
- Response shape: run `curl -s localhost:1234/api/v1/models` yourself (LM Studio is running on this Mac with
  `qwen/qwen3.5-9b` loaded) and code against what you see. Do NOT call the load endpoint yourself (it would
  disturb running work).

## Rules
- No Rust toolchain locally; don't install anything; don't run cargo/npm. CI compiles and runs tests.
- Add your test module names to the CI test step in `.github/workflows/build-macos.yml` (one `cargo test --lib
  <filter>` line per module, after the existing guard line).
- No new crates/npm packages (`serde_json`, `reqwest`, `chrono`, `regex` exist). Minimal changes elsewhere.
- Commit on your branch: "Meeting memory: glossary, rules, examples, learning from edits; LM Studio 32k load"
  with trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Do not push.

## Deliverable (reply under 450 words)
Files changed; where the edited summary is saved and how you keep the AI original; anything uncertain; risky
compile spots.
