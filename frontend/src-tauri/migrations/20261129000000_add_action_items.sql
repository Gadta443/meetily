-- Master action list: items parsed from each meeting's notes plus manual to-dos.
CREATE TABLE IF NOT EXISTS action_items (
  id TEXT PRIMARY KEY NOT NULL,
  meeting_id TEXT REFERENCES meetings(id) ON DELETE CASCADE,
  item_key TEXT NOT NULL,
  mine INTEGER NOT NULL DEFAULT 0,
  owner TEXT,
  task TEXT NOT NULL,
  due_text TEXT,
  due_date TEXT,
  quote TEXT,
  quote_time TEXT,
  flagged INTEGER NOT NULL DEFAULT 0,
  source TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'open',
  in_notes INTEGER NOT NULL DEFAULT 1,
  user_edited INTEGER NOT NULL DEFAULT 0,
  done_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_action_items_meeting_key ON action_items(meeting_id, item_key) WHERE meeting_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_action_items_status ON action_items(status);
