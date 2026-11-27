//! Local "meeting memory": glossary, people, rules and examples learned from past meetings.
//!
//! The file `<app data dir>/meeting_memory.json` is applied to every summary and updated from the
//! user's edits to action-item tables. Unknown fields are preserved because the whole file is kept
//! as a `serde_json::Value`. Every write snapshots the previous file into
//! `<app data dir>/meeting_memory_history/` and replaces the file atomically.

use crate::summary::guard::{action_table_rows, TableRow};
use chrono::{SecondsFormat, Utc};
use log::{info, warn};
use regex::Regex;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

pub const MEMORY_FILE: &str = "meeting_memory.json";
pub const HISTORY_DIR: &str = "meeting_memory_history";
const MAX_SNAPSHOTS: usize = 200;
const MAX_EXAMPLES: usize = 30;
const MAX_BLOCK_CHARS: usize = 1500;
const MAX_PROMPT_RULES: usize = 15;
const MAX_PROMPT_EXAMPLES: usize = 4;

/// Serialises every read-modify-write of the memory file inside this process.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn empty_root() -> Value {
    json!({
        "version": 1,
        "glossary": [],
        "people": [],
        "rules": [],
        "examples": [],
        "changelog": []
    })
}

#[derive(Debug, Clone)]
pub struct MeetingMemory {
    pub root: Value,
}

impl Default for MeetingMemory {
    fn default() -> Self {
        MeetingMemory { root: empty_root() }
    }
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Case-insensitive whole-word regex for a (possibly multi-word) glossary entry.
fn glossary_regex(heard: &str) -> Option<Regex> {
    let trimmed = heard.trim();
    let words: Vec<String> = trimmed.split_whitespace().map(regex::escape).collect();
    if words.is_empty() {
        return None;
    }
    let first = trimmed.chars().next()?;
    let last = trimmed.chars().last()?;
    let mut pat = String::from("(?i)");
    if is_word_char(first) {
        pat.push_str(r"\b");
    }
    pat.push_str(&words.join(r"\s+"));
    if is_word_char(last) {
        pat.push_str(r"\b");
    }
    Regex::new(&pat).ok()
}

fn clip(s: &str, max: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<&str>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        let head: String = flat.chars().take(max).collect();
        format!("{}…", head)
    }
}

impl MeetingMemory {
    fn items(&self, key: &str) -> &[Value] {
        self.root
            .get(key)
            .and_then(Value::as_array)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// (heard, correct) pairs with a non-empty `heard`.
    pub fn glossary(&self) -> Vec<(String, String)> {
        self.items("glossary")
            .iter()
            .filter_map(|g| {
                let heard = str_field(g, "heard").trim();
                let correct = str_field(g, "correct").trim();
                if heard.is_empty() || correct.is_empty() {
                    None
                } else {
                    Some((heard.to_string(), correct.to_string()))
                }
            })
            .collect()
    }

    /// (name, role) pairs with a non-empty name.
    pub fn people(&self) -> Vec<(String, String)> {
        self.items("people")
            .iter()
            .filter_map(|p| {
                let name = str_field(p, "name").trim();
                if name.is_empty() {
                    None
                } else {
                    Some((name.to_string(), str_field(p, "role").trim().to_string()))
                }
            })
            .collect()
    }

    pub fn rules(&self) -> Vec<String> {
        self.items("rules")
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// Replace every glossary `heard` term by its `correct` form (whole word, case-insensitive).
    pub fn apply_glossary(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (heard, correct) in self.glossary() {
            if let Some(re) = glossary_regex(&heard) {
                out = re
                    .replace_all(&out, regex::NoExpand(correct.as_str()))
                    .into_owned();
            }
        }
        out
    }

    /// The block appended to the final-report system prompt. Empty string when there is nothing
    /// to say (the glossary is applied to the transcript directly and is not part of the block).
    pub fn prompt_block(&self) -> String {
        let mut people: Vec<String> = self
            .people()
            .into_iter()
            .map(|(name, role)| {
                if role.is_empty() {
                    clip(&name, 80)
                } else {
                    clip(&format!("{} — {}", name, role), 120)
                }
            })
            .collect();
        let mut rules: Vec<String> = self
            .rules()
            .iter()
            .rev()
            .take(MAX_PROMPT_RULES)
            .map(|r| clip(r, 260))
            .collect();
        let mut examples: Vec<String> = self
            .items("examples")
            .iter()
            .rev()
            .take(MAX_PROMPT_EXAMPLES)
            .map(|e| {
                let mut line = format!(
                    "[{}] {}: {}",
                    str_field(e, "kind"),
                    str_field(e, "section"),
                    clip(str_field(e, "row"), 220)
                );
                let why = str_field(e, "why");
                if !why.is_empty() {
                    line.push_str(&format!(" (why: {})", clip(why, 80)));
                }
                line
            })
            .collect();

        loop {
            if people.is_empty() && rules.is_empty() && examples.is_empty() {
                return String::new();
            }
            let block = render_block(&people, &rules, &examples);
            if block.chars().count() <= MAX_BLOCK_CHARS {
                return block;
            }
            // truncate examples first, then rules, then people (oldest / least important last)
            if examples.pop().is_some() {
                continue;
            }
            if rules.pop().is_some() {
                continue;
            }
            people.pop();
        }
    }
}

fn render_block(people: &[String], rules: &[String], examples: &[String]) -> String {
    let mut out = String::from(
        "**MEETING MEMORY (lessons from past meetings):**\nUse these lessons to judge format and wording. Examples are for format and judgement only; do not copy them into this meeting's notes unless the transcript supports them.",
    );
    if !people.is_empty() {
        out.push_str("\nKnown people:");
        for p in people {
            out.push_str("\n- ");
            out.push_str(p);
        }
    }
    if !rules.is_empty() {
        out.push_str("\nRules:");
        for r in rules {
            out.push_str("\n- ");
            out.push_str(r);
        }
    }
    if !examples.is_empty() {
        out.push_str("\nExamples from past meetings:");
        for e in examples {
            out.push_str("\n- ");
            out.push_str(e);
        }
    }
    out
}

/// Parse memory JSON text; anything that is not a JSON object gives an empty memory.
pub fn parse_memory(text: &str) -> MeetingMemory {
    match serde_json::from_str::<Value>(text) {
        Ok(v) if v.is_object() => MeetingMemory { root: v },
        Ok(_) => {
            warn!("meeting_memory.json is not a JSON object; using empty memory");
            MeetingMemory::default()
        }
        Err(e) => {
            warn!("meeting_memory.json is not valid JSON ({}); using empty memory", e);
            MeetingMemory::default()
        }
    }
}

/// Tolerant load: missing or broken file gives an empty memory, never an error.
pub fn load(dir: &Path) -> MeetingMemory {
    let path = dir.join(MEMORY_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => parse_memory(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => MeetingMemory::default(),
        Err(e) => {
            warn!("Could not read {}: {}; using empty memory", path.display(), e);
            MeetingMemory::default()
        }
    }
}

fn snapshot_and_prune(dir: &Path, current: &Path) -> Result<(), String> {
    let hist = dir.join(HISTORY_DIR);
    fs::create_dir_all(&hist).map_err(|e| format!("create history dir: {}", e))?;
    let stamp = Utc::now().format("%Y%m%dT%H%M%S%.3fZ").to_string();
    fs::copy(current, hist.join(format!("{}.json", stamp)))
        .map_err(|e| format!("snapshot memory: {}", e))?;
    let mut names: Vec<String> = fs::read_dir(&hist)
        .map_err(|e| format!("read history dir: {}", e))?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    if names.len() > MAX_SNAPSHOTS {
        let excess = names.len() - MAX_SNAPSHOTS;
        for name in names.iter().take(excess) {
            let _ = fs::remove_file(hist.join(name));
        }
    }
    Ok(())
}

/// Snapshot the current file, then write `root` atomically (temp file + rename).
fn write_locked(dir: &Path, root: &Value) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("create memory dir: {}", e))?;
    let path = dir.join(MEMORY_FILE);
    if path.exists() {
        snapshot_and_prune(dir, &path)?;
    }
    let tmp = dir.join(format!("{}.tmp", MEMORY_FILE));
    let data = serde_json::to_string_pretty(root).map_err(|e| format!("serialise memory: {}", e))?;
    {
        let mut f = fs::File::create(&tmp).map_err(|e| format!("create temp file: {}", e))?;
        f.write_all(data.as_bytes())
            .map_err(|e| format!("write temp file: {}", e))?;
        f.sync_all().map_err(|e| format!("sync temp file: {}", e))?;
    }
    fs::rename(&tmp, &path).map_err(|e| format!("replace memory file: {}", e))
}

/// Load, let `f` modify the root, and write back (with snapshot) when `f` returns true.
pub fn update<F: FnOnce(&mut Value) -> bool>(dir: &Path, f: F) -> Result<bool, String> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut root = load(dir).root;
    if !f(&mut root) {
        return Ok(false);
    }
    write_locked(dir, &root)?;
    Ok(true)
}

fn array_mut<'a>(root: &'a mut Value, key: &str) -> &'a mut Vec<Value> {
    if !root.is_object() {
        *root = empty_root();
    }
    let obj = root.as_object_mut().expect("root is an object");
    let slot = obj
        .entry(key.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !slot.is_array() {
        *slot = Value::Array(Vec::new());
    }
    slot.as_array_mut().expect("slot is an array")
}

// ---------------------------------------------------------------------------
// Learning from the user's edits
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ExampleDiff {
    /// "missed", "wrong" or "corrected"
    pub kind: &'static str,
    pub section: String,
    pub row: String,
}

fn canon(s: &str) -> String {
    s.replace('\\', "")
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
        .to_lowercase()
}

fn row_key(r: &TableRow) -> (String, String) {
    (canon(&r.section), canon(&r.task))
}

/// Compare the action-item tables of the AI original with the user's edited version.
pub fn diff_action_rows(original: &str, edited: &str) -> Vec<ExampleDiff> {
    let orig = action_table_rows(original);
    let edit = action_table_rows(edited);
    let mut used = vec![false; orig.len()];
    let mut out: Vec<ExampleDiff> = Vec::new();
    for e in &edit {
        let key = row_key(e);
        let found = (0..orig.len()).find(|&i| !used[i] && row_key(&orig[i]) == key);
        match found {
            Some(i) => {
                used[i] = true;
                if canon(&orig[i].row) != canon(&e.row) {
                    out.push(ExampleDiff {
                        kind: "corrected",
                        section: e.section.clone(),
                        row: e.row.clone(),
                    });
                }
            }
            None => out.push(ExampleDiff {
                kind: "missed",
                section: e.section.clone(),
                row: e.row.clone(),
            }),
        }
    }
    for (i, o) in orig.iter().enumerate() {
        if !used[i] {
            out.push(ExampleDiff { kind: "wrong", section: o.section.clone(), row: o.row.clone() });
        }
    }
    out
}

fn example_signature(e: &Value) -> (String, String, String) {
    (
        str_field(e, "kind").to_string(),
        str_field(e, "section").to_string(),
        str_field(e, "row").to_string(),
    )
}

fn is_user_edit_example_for(e: &Value, meeting_id: &str) -> bool {
    str_field(e, "source") == "user-edit" && str_field(e, "meeting_id") == meeting_id
}

/// Record the action-item differences between the AI original and the user's edit as examples.
/// Idempotent per meeting: re-saving replaces that meeting's earlier user-edit examples.
/// Returns Some((missed, wrong, corrected)) when the file was changed.
pub fn learn_from_edit(
    dir: &Path,
    meeting_id: &str,
    original_md: &str,
    edited_md: &str,
) -> Result<Option<(usize, usize, usize)>, String> {
    let diffs = diff_action_rows(original_md, edited_md);
    let missed = diffs.iter().filter(|d| d.kind == "missed").count();
    let wrong = diffs.iter().filter(|d| d.kind == "wrong").count();
    let corrected = diffs.iter().filter(|d| d.kind == "corrected").count();
    let at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);

    let changed = update(dir, |root| {
        let examples = array_mut(root, "examples");
        let mut previous: Vec<(String, String, String)> = examples
            .iter()
            .filter(|e| is_user_edit_example_for(e, meeting_id))
            .map(example_signature)
            .collect();
        let mut next: Vec<(String, String, String)> = diffs
            .iter()
            .map(|d| (d.kind.to_string(), d.section.clone(), d.row.clone()))
            .collect();
        previous.sort();
        next.sort();
        if previous == next {
            return false;
        }
        examples.retain(|e| !is_user_edit_example_for(e, meeting_id));
        for d in &diffs {
            let why = match d.kind {
                "missed" => "added by user",
                "wrong" => "removed by user",
                _ => "row corrected by user",
            };
            examples.push(json!({
                "kind": d.kind,
                "row": d.row,
                "section": d.section,
                "why": why,
                "meeting_id": meeting_id,
                "at": at,
                "source": "user-edit"
            }));
        }
        if examples.len() > MAX_EXAMPLES {
            let excess = examples.len() - MAX_EXAMPLES;
            examples.drain(0..excess);
        }
        let log = array_mut(root, "changelog");
        log.push(json!({
            "at": at,
            "by": "user-edit",
            "change": format!("user-edit: {} missed, {} wrong, {} corrected", missed, wrong, corrected)
        }));
        true
    })?;
    if changed {
        info!(
            "Meeting memory updated from edit of {}: {} missed, {} wrong, {} corrected",
            meeting_id, missed, wrong, corrected
        );
        Ok(Some((missed, wrong, corrected)))
    } else {
        Ok(None)
    }
}

fn safe_file_stem(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

/// Called after the user saved a summary. `previous` is the stored result as it was before the
/// save. While it has no `summary_json` it is still the AI-generated text, so its markdown is kept
/// as the meeting's original in `<dir>/summary_originals/<meeting id>.md` (a regeneration produces
/// a result without `summary_json` again and so refreshes the original). Then the original and the
/// saved markdown are compared and the differences are learned.
pub fn learn_from_saved_summary(
    dir: &Path,
    meeting_id: &str,
    previous: Option<&Value>,
    saved: &Value,
) -> Result<Option<(usize, usize, usize)>, String> {
    let edited = match saved.get("markdown").and_then(Value::as_str) {
        Some(m) if !m.trim().is_empty() => m,
        _ => return Ok(None),
    };
    let originals = dir.join("summary_originals");
    let path = originals.join(format!("{}.md", safe_file_stem(meeting_id)));
    if let Some(prev) = previous {
        if prev.get("summary_json").is_none() {
            if let Some(md) = prev.get("markdown").and_then(Value::as_str) {
                if !md.trim().is_empty() {
                    fs::create_dir_all(&originals)
                        .map_err(|e| format!("create originals dir: {}", e))?;
                    fs::write(&path, md).map_err(|e| format!("store AI original: {}", e))?;
                }
            }
        }
    }
    let original = match fs::read_to_string(&path) {
        Ok(o) => o,
        Err(_) => return Ok(None),
    };
    learn_from_edit(dir, meeting_id, &original, edited)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(v: Value) -> MeetingMemory {
        MeetingMemory { root: v }
    }

    #[test]
    fn glossary_is_case_insensitive_and_whole_word() {
        let m = mem(json!({"glossary": [{"heard": "Chill Fear", "correct": "Chilufya"}]}));
        assert_eq!(
            m.apply_glossary("Ask chill fear about it. CHILL   FEAR agreed."),
            "Ask Chilufya about it. Chilufya agreed."
        );
        assert_eq!(m.apply_glossary("chill fearful"), "chill fearful");
        assert_eq!(m.apply_glossary("unchill fear"), "unchill fear");
    }

    #[test]
    fn glossary_single_word_no_partial_replacement() {
        let m = mem(json!({"glossary": [{"heard": "Fiery", "correct": "Phiri"}]}));
        assert_eq!(m.apply_glossary("fiery, Fiery's and fieryness"), "Phiri, Phiri's and fieryness");
    }

    #[test]
    fn glossary_replacement_is_literal() {
        let m = mem(json!({"glossary": [{"heard": "cost", "correct": "$1 cost"}]}));
        assert_eq!(m.apply_glossary("the cost"), "the $1 cost");
    }

    #[test]
    fn empty_memory_has_no_prompt_block() {
        assert_eq!(MeetingMemory::default().prompt_block(), "");
        // glossary alone is applied to the transcript, not the prompt
        let m = mem(json!({"glossary": [{"heard": "a b", "correct": "c"}]}));
        assert_eq!(m.prompt_block(), "");
    }

    #[test]
    fn prompt_block_applies_limits_and_order() {
        let rules: Vec<String> = (1..=20).map(|i| format!("rule{}", i)).collect();
        let examples: Vec<Value> = (1..=6)
            .map(|i| json!({"kind": "missed", "section": "My Action Items", "row": format!("| task{} |", i), "why": "added by user"}))
            .collect();
        let m = mem(json!({
            "people": [{"name": "Chilufya", "role": "accountant"}],
            "rules": rules,
            "examples": examples
        }));
        let block = m.prompt_block();
        assert!(block.starts_with("**MEETING MEMORY (lessons from past meetings):**"));
        assert!(block.contains("Known people:\n- Chilufya — accountant"));
        assert!(block.contains("rule20"));
        assert!(block.contains("rule6"));
        assert!(!block.contains("rule5\n") && !block.ends_with("rule5"));
        assert!(block.contains("task6") && block.contains("task3"));
        assert!(!block.contains("task2 |"));
        assert!(block.contains("must not") || block.contains("do not copy"));
        assert!(block.chars().count() <= MAX_BLOCK_CHARS);
    }

    #[test]
    fn prompt_block_truncates_examples_first() {
        let long = "x".repeat(400);
        let examples: Vec<Value> = (0..4)
            .map(|_| json!({"kind": "wrong", "section": "S", "row": long, "why": "w"}))
            .collect();
        let m = mem(json!({
            "people": [{"name": "Chilufya", "role": "accountant"}],
            "rules": ["Keep payments as action items for Me."],
            "examples": examples
        }));
        let block = m.prompt_block();
        assert!(block.chars().count() <= MAX_BLOCK_CHARS);
        assert!(block.contains("Chilufya"));
        assert!(block.contains("Keep payments"));
    }

    #[test]
    fn loading_is_tolerant() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).rules().is_empty());
        fs::write(dir.path().join(MEMORY_FILE), "{ not json").unwrap();
        assert!(load(dir.path()).glossary().is_empty());
        fs::write(dir.path().join(MEMORY_FILE), "[1,2]").unwrap();
        assert!(load(dir.path()).people().is_empty());
        fs::write(dir.path().join(MEMORY_FILE), r#"{"rules": ["a", 5, "b"]}"#).unwrap();
        assert_eq!(load(dir.path()).rules(), vec!["a".to_string(), "b".to_string()]);
    }

    const ORIGINAL: &str = "**My Action Items**\n| Task | Due | Exact quote | Time |\n|---|---|---|---|\n| Send the invoice | Friday | \"I'll send the invoice\" | 1:05 |\n| Call the bank | Not stated | \"let me call the bank\" | 2:10 |\n\n**Others' Action Items**\n| Owner | Task | Due | Exact quote | Time |\n|---|---|---|---|---|\n| Chilufya | Prepare accounts | Monday | \"I will prepare the accounts\" | 3:00 |\n\n**Needs checking (could not be verified against the transcript)**\n| Task | Due |\n| Ignored | row |\n";

    const EDITED: &str = "**My Action Items**\n| Task | Due | Exact quote | Time |\n|---|---|---|---|\n| send the invoice  | Monday | \"I'll send the invoice\" | 1:05 |\n| Pay K4,200 deposit to Mr. Phiri | Friday the fifth | \"I will pay the deposit\" | 13:25 |\n\n**Others' Action Items**\n| Owner | Task | Due | Exact quote | Time |\n|---|---|---|---|---|\n| Chilufya | Prepare accounts | Monday | \"I will prepare the accounts\" | 3:00 |\n";

    #[test]
    fn diff_finds_missed_wrong_corrected() {
        let d = diff_action_rows(ORIGINAL, EDITED);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].kind, "corrected");
        assert_eq!(d[0].section, "My Action Items");
        assert!(d[0].row.contains("Monday"));
        assert_eq!(d[1].kind, "missed");
        assert!(d[1].row.contains("K4,200"));
        assert_eq!(d[2].kind, "wrong");
        assert!(d[2].row.contains("Call the bank"));
    }

    #[test]
    fn diff_of_identical_documents_is_empty() {
        assert!(diff_action_rows(ORIGINAL, ORIGINAL).is_empty());
    }

    #[test]
    fn diff_ignores_checking_sections() {
        let edited = ORIGINAL.replace("| Ignored | row |", "| Other | changed |");
        assert!(diff_action_rows(ORIGINAL, &edited).is_empty());
    }

    #[test]
    fn learning_writes_snapshot_preserves_unknown_fields_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let initial = json!({
            "version": 1,
            "future_field": {"keep": true},
            "rules": ["r1"],
            "examples": [{"kind": "missed", "row": "| old |", "section": "S", "extra": 7}]
        });
        fs::write(dir.path().join(MEMORY_FILE), serde_json::to_string(&initial).unwrap()).unwrap();

        let r = learn_from_edit(dir.path(), "m1", ORIGINAL, EDITED).unwrap();
        assert_eq!(r, Some((1, 1, 1)));
        let after = load(dir.path()).root;
        assert_eq!(after["future_field"], json!({"keep": true}));
        assert_eq!(after["rules"], json!(["r1"]));
        let ex = after["examples"].as_array().unwrap();
        assert_eq!(ex.len(), 4);
        assert_eq!(ex[0]["extra"], json!(7));
        let log = after["changelog"].as_array().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0]["by"], "user-edit");
        assert_eq!(log[0]["change"], "user-edit: 1 missed, 1 wrong, 1 corrected");
        let snaps = fs::read_dir(dir.path().join(HISTORY_DIR)).unwrap().count();
        assert_eq!(snaps, 1);
        let snap_path = fs::read_dir(dir.path().join(HISTORY_DIR)).unwrap().next().unwrap().unwrap().path();
        let snap: Value = serde_json::from_str(&fs::read_to_string(snap_path).unwrap()).unwrap();
        assert_eq!(snap, initial);

        // saving the same edit again changes nothing
        let again = learn_from_edit(dir.path(), "m1", ORIGINAL, EDITED).unwrap();
        assert_eq!(again, None);
        assert_eq!(load(dir.path()).root["examples"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn examples_are_capped_to_newest_30() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..35 {
            let edited = format!(
                "**My Action Items**\n| Task | Due | Exact quote | Time |\n|---|---|---|---|\n| Unique task {} | Friday | \"q\" | 1:00 |\n",
                i
            );
            learn_from_edit(dir.path(), &format!("m{}", i), "**My Action Items**\n", &edited).unwrap();
        }
        let ex = load(dir.path()).root["examples"].as_array().unwrap().clone();
        assert_eq!(ex.len(), 30);
        assert!(ex[29]["row"].as_str().unwrap().contains("Unique task 34"));
    }

    #[test]
    fn saved_summary_keeps_ai_original_and_learns_once() {
        let dir = tempfile::tempdir().unwrap();
        let ai = json!({"markdown": ORIGINAL});
        let first = json!({"markdown": EDITED, "summary_json": []});
        let r = learn_from_saved_summary(dir.path(), "meeting/1", Some(&ai), &first).unwrap();
        assert_eq!(r, Some((1, 1, 1)));
        // second save: the stored result is now the edited one; original comes from the file
        let second = json!({"markdown": EDITED, "summary_json": [1]});
        let r2 = learn_from_saved_summary(dir.path(), "meeting/1", Some(&first), &second).unwrap();
        assert_eq!(r2, None);
        // no markdown or no original: nothing happens
        assert_eq!(learn_from_saved_summary(dir.path(), "meeting/1", None, &json!({"summary_json": []})).unwrap(), None);
        assert_eq!(learn_from_saved_summary(dir.path(), "other", Some(&first), &second).unwrap(), None);
    }
}
