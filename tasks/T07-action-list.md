# T07: Master action list on the home screen

Repo ~/Developer/meetily, Tauri 2 (Rust `frontend/src-tauri/src`, Next.js `frontend/src`). Work on branch
`t07-actions` in the worktree you were given (`~/Developer/meetily-t07`). Do NOT build the app locally (no disk
space; CI builds it). You MAY run `cargo test --lib actions` locally only if `cargo` exists; otherwise rely on
careful code + CI. Commit in small steps; end commit messages with
`Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Do not push.

Read first: `tasks/T03-guarded-summary.md`, `frontend/src-tauri/src/summary/guard.rs` (esp. `split_sections`,
`cells`, `action_table_rows`, and how `guard_summary` writes the "⚠️ Needs checking" list),
`frontend/src-tauri/templates/standard_meeting.json`, `tasks/T07-reference/testcall_notes.md` (real notes).

## Goal
When Meetily is idle, the home screen shows ONE master list of action items from all meetings (fed
automatically from each meeting's notes) plus Ray's own to-dos, and he can tick them off. The notes stay the
source of what exists; the list stores what Ray has done with each item.

## 1. Storage (new migration `frontend/src-tauri/migrations/20261129000000_add_action_items.sql`)
```sql
CREATE TABLE IF NOT EXISTS action_items (
  id TEXT PRIMARY KEY NOT NULL,          -- uuid
  meeting_id TEXT REFERENCES meetings(id) ON DELETE CASCADE,  -- NULL for manual to-dos
  item_key TEXT NOT NULL,                -- normalised task text (lowercase, alnum + single spaces)
  mine INTEGER NOT NULL DEFAULT 0,       -- 1 = Ray's
  owner TEXT,                            -- "Me", a name, or "Unclear"
  task TEXT NOT NULL,
  due_text TEXT,                         -- as written in the notes ("Not stated" -> NULL)
  due_date TEXT,                         -- YYYY-MM-DD resolved (see 3), or NULL
  quote TEXT, quote_time TEXT,
  flagged INTEGER NOT NULL DEFAULT 0,    -- came from "Needs checking"
  source TEXT NOT NULL,                  -- 'notes' | 'manual'
  status TEXT NOT NULL DEFAULT 'open',   -- 'open' | 'done' | 'dismissed'
  in_notes INTEGER NOT NULL DEFAULT 1,   -- 0 = no longer in that meeting's notes (user edited it out)
  user_edited INTEGER NOT NULL DEFAULT 0,-- Ray changed task/due/owner in the list: sync must not overwrite those
  done_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_action_items_meeting_key ON action_items(meeting_id, item_key) WHERE meeting_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_action_items_status ON action_items(status);
```

## 2. Parser (new module `src/actions/` : `mod.rs`, `parse.rs`, `due.rs`, `repo.rs`, `commands.rs`)
`parse_action_items(markdown) -> Vec<ParsedItem>`. Reuse guard.rs helpers (make `split_sections`/`cells`
`pub(crate)` if needed; do not change their behaviour or any guard test).
- "My Action Items" table: columns Task | Due | Exact quote | Time → mine=1, owner "Me".
- "Others' Action Items": Owner | Task | Due | Exact quote | Time → mine = owner is "Me"/"Ray" (case-insens.), else 0.
- Tolerate: headings as `**X**`, `## X`, `### X`; missing trailing columns; extra spaces; escaped pipes; rows
  with "None noted"; header/separator rows; the "🔧 Corrected by transcript check" section (ignore it).
- "⚠️ Needs checking" bullet lines that belong to an action section (format `- <section>: <item> — <why>`, see
  guard.rs; the item may be a whole table row) → parse into an item with flagged=1 (best effort; if the item is
  a row, split its cells by that section's column order).
- `item_key` = normalised task. Skip items whose task is empty.
- After Ray edits notes in the editor the saved markdown may be BlockNote's export (different heading/table
  formatting). Parser must cope: add a test with a hand-written BlockNote-style version of the test-call notes.

## 3. Due dates (`due.rs`): `resolve_due(due_text, meeting_date) -> Option<NaiveDate>`
Handle: "Today", "Tonight", "Tomorrow", weekday names ("Friday", "by Friday", "next Friday" → +7), "end of
(the) week" → Friday, "end of (the) month", "next week" → following Monday, explicit dates in words or digits
("December 17th", "17 December", "the seventeenth of December", "Dec 17", "17/12", "2026-12-17"),
"before/by X" → X. Year: the first occurrence on/after (meeting_date − 7 days). "Not stated"/unparseable → None.
Unit-test each form.

## 4. Sync (`repo.rs`)
`sync_meeting(pool, meeting_id, markdown, meeting_date)` in one transaction:
- Upsert parsed items by (meeting_id, item_key). Existing row: keep `status`, `done_at`; if `user_edited=0`
  refresh owner/mine/task/due/quote/flagged; always set `in_notes=1`.
- Rows of that meeting with source='notes' not in the parse → `in_notes=0` (they disappear from the open list
  but done ones stay in Done).
`sync_all(pool)`: for every meeting with a completed summary, take `result` JSON field `"markdown"` (NOT
`english_cache`) and sync it. Cheap enough to run on every list load.
Hook: after a summary completes (`SummaryProcessesRepository::update_process_completed` callers) and after
`api_save_meeting_summary` succeeds, call `sync_meeting` (best effort, log warn on error, never fail the
caller) and emit Tauri event `action-items-changed`.

## 5. Tauri commands (register in lib.rs)
- `action_items_list()` → runs `sync_all`, returns items with `meeting_title`, `meeting_date` (YYYY-MM-DD),
  excluding `status='dismissed'` and excluding `in_notes=0 AND status='open'`.
- `action_item_set_status(id, status)` ('open'|'done'|'dismissed'; sets/clears done_at).
- `action_item_add(task, due_text?)` → manual, mine=1, owner "Me", due resolved against today.
- `action_item_update(id, task?, due_text?, mine?)` → sets user_edited=1 (re-resolves due_date).
- `action_item_delete(id)` → only for source='manual'; notes items are dismissed instead.
Each mutating command emits `action-items-changed`.

## 6. Home screen UI (`frontend/src/components/ActionList/`)
Placement: in `src/app/_components/TranscriptPanel.tsx`, when NOT recording, not paused, not
processing/stopping, and there are no transcript segments, render `<ActionList />` where the transcript view
is (keep the PermissionWarning above it). During/after recording the transcript shows as today. Leave room at
the bottom for the floating record button (it overlaps the last ~120px).

Design: match the app (Tailwind, gray-50/white, components in `src/components/ui`, lucide icons). Width like the
transcript column (`w-2/3 max-w-[750px]`).
- Header "Action items" with open count. Tabs: **Mine** (default) · **Others** · **Done**.
- Mine: an "Add a to-do…" input at the top (Enter adds; optional due typed after " by ", e.g. "Call bank by
  Friday"). Groups: **Overdue** (due_date < today, red due chip), **Today**, **Next 7 days**, **Later**,
  **No date** (sorted by meeting date, newest first). Hide empty groups.
- Others: same rows grouped by owner ("Unclear" last). Each row has a "Mine" action (sets mine=1) for when the
  owner was wrong.
- Row: round checkbox (ticks → status done, row fades and moves to Done with an "Undo" toast), task text (click
  to edit inline; Enter saves), due chip (shows due_text; relative label like "Fri 5 Dec" when resolved),
  "⚠ check" badge when flagged (tooltip: "Couldn't be matched to the transcript; check the notes"), meeting
  title as a small link to `/meeting-details?id=…` with the meeting date, an info icon whose tooltip shows the
  exact quote and time, and a hover "×" (dismiss for notes items, delete for manual) with Undo toast.
- Done: newest done first, done date shown, unticking reopens.
- Empty state for Mine: "No open action items. They'll appear here after your next meeting."
- Refresh: on mount, on window focus, and on the `action-items-changed` event (use `@tauri-apps/api/event`
  `listen`, unlisten on unmount).
- Typed API wrapper in `src/services/actionItemsService.ts` (follow how other services call `invoke`).

## 7. Tests (Rust, `#[cfg(test)]` in the actions module) + CI
- Parser: `tasks/T07-reference/testcall_notes.md` → 4 Others items, owner "Unclear", tasks/due/quote/time as in
  the file; `tasks/T03-reference/fixtures/m1_guarded_reference.md` and `m2_guarded_reference.md` → the rows of
  their My/Others tables (count them from the files) incl. any Needs-checking action items as flagged; the
  BlockNote-style variant; a "None noted" table → 0 items. Load fixtures with `include_str!` relative paths.
- Due resolver: every form in section 3, including year rollover (meeting 2026-12-20, "January 5th" →
  2027-01-05) and "Not stated" → None.
- Sync: use an in-memory SQLite pool with the migrations (`sqlx::migrate!("./migrations")`), insert a meeting,
  sync, tick one done, re-sync with an edited markdown (one item removed, one added): the done item keeps
  done; the removed open item has in_notes=0; the new item appears; a user-edited task is not overwritten.
- Add `cargo test --lib actions` to the "Test transcript guard" step in `.github/workflows/build-macos.yml`
  (after the existing lines). Frontend: make sure `pnpm run build`/type-check would pass (no unused imports,
  correct types); there is no local node build, so be careful.

## Done when
All of the above committed on `t07-actions`. Reply with: commit list, files touched, any deviation from this
spec and why, and anything you were unsure of.
