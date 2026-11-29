//! Parse the action-item tables (and "Needs checking" bullets) out of generated or edited notes.

use crate::summary::guard::split_sections;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedItem {
    pub item_key: String,
    pub mine: bool,
    pub owner: String,
    pub task: String,
    pub due_text: Option<String>,
    pub quote: Option<String>,
    pub quote_time: Option<String>,
    pub flagged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Col {
    Owner,
    Task,
    Due,
    Quote,
    Time,
    Other,
}

const MY_COLUMNS: [Col; 4] = [Col::Task, Col::Due, Col::Quote, Col::Time];
const OTHERS_COLUMNS: [Col; 5] = [Col::Owner, Col::Task, Col::Due, Col::Quote, Col::Time];

struct ParseRx {
    flagged_item: Regex,
}

fn prx() -> &'static ParseRx {
    static RX: OnceLock<ParseRx> = OnceLock::new();
    RX.get_or_init(|| ParseRx {
        flagged_item: Regex::new(r"^(?P<owner>[^:]+?):\s*(?P<task>.+?)(?:\s*\(due\s+(?P<due>.*)\))?(?:\s*\[(?P<ts>[^\]]*)\])?\s*$")
            .expect("flagged item regex"),
    })
}

/// Lowercase, alphanumeric words separated by single spaces.
pub fn normalise_key(task: &str) -> String {
    let mapped: String = task
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    mapped.split_whitespace().collect::<Vec<&str>>().join(" ")
}

/// Remove markdown escapes and emphasis around a cell.
fn clean_cell(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek() {
                Some(n) if n.is_ascii_punctuation() => {
                    out.push(*n);
                    chars.next();
                }
                _ => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    let t = out.replace("<br>", " ").replace("<br/>", " ").replace("<br />", " ");
    let t = t.trim();
    let t = t
        .strip_prefix("**")
        .and_then(|x| x.strip_suffix("**"))
        .unwrap_or(t);
    t.trim().to_string()
}

/// Split a table row into cells; `\|` stays inside a cell.
fn split_cells(row: &str) -> Vec<String> {
    let mut cells: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut chars = row.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            cur.push_str("\\|");
            chars.next();
        } else if c == '|' {
            cells.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    cells.push(cur);
    // the row starts and ends with a pipe: drop the empty first and last pieces
    if cells.first().map_or(false, |c| c.trim().is_empty()) {
        cells.remove(0);
    }
    if cells.last().map_or(false, |c| c.trim().is_empty()) {
        cells.pop();
    }
    cells.iter().map(|c| clean_cell(c)).collect()
}

fn is_separator(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' '))
}

fn col_of(name: &str) -> Col {
    let n = name.to_lowercase();
    let n = n.trim();
    if n == "owner" {
        Col::Owner
    } else if n == "task" {
        Col::Task
    } else if n == "due" || n.starts_with("due ") {
        Col::Due
    } else if n.contains("quote") {
        Col::Quote
    } else if n == "time" || n == "timestamp" {
        Col::Time
    } else {
        Col::Other
    }
}

fn is_header(cells: &[String]) -> bool {
    cells.iter().any(|c| c.eq_ignore_ascii_case("task"))
}

fn not_stated(s: &str) -> bool {
    let n = normalise_key(s);
    matches!(n.as_str(), "" | "not stated" | "none" | "n a" | "na" | "unclear" | "tbd" | "no date")
}

fn strip_quote(s: &str) -> String {
    s.trim()
        .trim_matches(|c: char| c == '"' || c == '\u{201C}' || c == '\u{201D}' || c == ' ')
        .to_string()
}

fn opt(s: String) -> Option<String> {
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

fn is_me(owner: &str) -> bool {
    let o = owner.trim().to_lowercase();
    o == "me" || o == "ray"
}

/// Strip leading emoji/punctuation and markers so "⚠️ Needs checking (...)" can be tested.
fn title_lower(title: &str) -> String {
    title
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn cell_for<'a>(cells: &'a [String], columns: &[Col], want: Col) -> Option<&'a String> {
    columns.iter().position(|c| *c == want).and_then(|i| cells.get(i))
}

fn build_item(
    cells: &[String],
    columns: &[Col],
    my_section: bool,
    flagged: bool,
) -> Option<ParsedItem> {
    let get = |want: Col| cell_for(cells, columns, want);
    let task = get(Col::Task).map(|t| t.trim().to_string()).unwrap_or_default();
    let item_key = normalise_key(&task);
    if task.is_empty() || item_key.is_empty() {
        return None;
    }
    let owner_raw = if my_section {
        "Me".to_string()
    } else {
        get(Col::Owner).map(|o| o.trim().to_string()).unwrap_or_default()
    };
    let owner = if owner_raw.is_empty() { "Unclear".to_string() } else { owner_raw };
    let mine = my_section || is_me(&owner);
    let owner = if is_me(&owner) { "Me".to_string() } else { owner };
    let due_text = get(Col::Due)
        .map(|d| d.trim().to_string())
        .filter(|d| !not_stated(d));
    let quote = get(Col::Quote).map(|q| strip_quote(q)).and_then(opt);
    let quote_time = get(Col::Time)
        .map(|t| t.trim_matches(|c: char| c == '[' || c == ']' || c == ' ').to_string())
        .and_then(opt);
    Some(ParsedItem { item_key, mine, owner, task, due_text, quote, quote_time, flagged })
}

fn parse_flagged_line(line: &str) -> Option<ParsedItem> {
    let l = line.trim();
    let l = l.strip_prefix("- ").or_else(|| l.strip_prefix("* "))?.trim();
    // "<section>: <item> — <why>"
    let (section, rest) = l.split_once(": ")?;
    let sl = title_lower(&clean_cell(section));
    if !sl.contains("action") {
        return None;
    }
    let my_section = sl.starts_with("my");
    let item = match rest.rfind(" \u{2014} ") {
        Some(p) => rest[..p].trim(),
        None => rest.trim(),
    };
    if item.starts_with('|') {
        let cells = split_cells(item);
        let columns: &[Col] = if my_section { &MY_COLUMNS } else { &OTHERS_COLUMNS };
        return build_item(&cells, columns, my_section, true);
    }
    let caps = prx().flagged_item.captures(item)?;
    let owner = caps.name("owner").map(|m| m.as_str().trim().to_string()).unwrap_or_default();
    let task = caps.name("task").map(|m| m.as_str().trim().to_string()).unwrap_or_default();
    let due = caps.name("due").map(|m| m.as_str().trim().to_string()).unwrap_or_default();
    let ts = caps.name("ts").map(|m| m.as_str().trim().to_string()).unwrap_or_default();
    let cells = vec![owner, task, due, String::new(), ts];
    let mut parsed = build_item(&cells, &OTHERS_COLUMNS, false, true)?;
    if my_section {
        parsed.mine = true;
        parsed.owner = "Me".to_string();
    }
    Some(parsed)
}

/// All action items in the notes: both tables plus action lines from "Needs checking".
pub fn parse_action_items(markdown: &str) -> Vec<ParsedItem> {
    let mut items: Vec<ParsedItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut flagged_lines: Vec<String> = Vec::new();

    for (title, body) in split_sections(markdown) {
        let t = match title {
            Some(t) => t,
            None => continue,
        };
        let tl = title_lower(&clean_cell(&t));
        if tl.contains("needs checking") {
            flagged_lines.extend(body.into_iter());
            continue;
        }
        if !tl.contains("action") || tl.contains("corrected by") {
            continue;
        }
        let my_section = tl.starts_with("my");
        let mut columns: Vec<Col> = if my_section { MY_COLUMNS.to_vec() } else { OTHERS_COLUMNS.to_vec() };
        for l in &body {
            if !l.trim().starts_with('|') {
                continue;
            }
            let cells = split_cells(l);
            if cells.is_empty() || is_separator(&cells) {
                continue;
            }
            if is_header(&cells) {
                columns = cells.iter().map(|c| col_of(c)).collect();
                continue;
            }
            if cells.iter().any(|c| c.to_lowercase().contains("none noted"))
                || cells.iter().all(|c| c.trim().is_empty())
            {
                continue;
            }
            if let Some(item) = build_item(&cells, &columns, my_section, false) {
                if seen.insert(item.item_key.clone()) {
                    items.push(item);
                }
            }
        }
    }

    for l in &flagged_lines {
        if let Some(item) = parse_flagged_line(l) {
            if seen.insert(item.item_key.clone()) {
                items.push(item);
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    const TESTCALL: &str = include_str!("../../../../tasks/T07-reference/testcall_notes.md");
    const M1: &str = include_str!("../../../../tasks/T03-reference/fixtures/m1_guarded_reference.md");
    const M2: &str = include_str!("../../../../tasks/T03-reference/fixtures/m2_guarded_reference.md");

    #[test]
    fn testcall_notes_have_four_others_items() {
        let items = parse_action_items(TESTCALL);
        assert_eq!(items.len(), 4);
        assert!(items.iter().all(|i| !i.mine && i.owner == "Unclear" && !i.flagged));
        assert_eq!(items[0].task, "Send the email");
        assert_eq!(items[0].due_text.as_deref(), Some("Today"));
        assert_eq!(items[0].quote.as_deref(), Some("Send the email today, alright?"));
        assert_eq!(items[0].quote_time.as_deref(), Some("00:32"));
        assert_eq!(items[1].task, "Ensure test is ready for December 17th");
        assert_eq!(items[1].due_text.as_deref(), Some("December 17th"));
        assert_eq!(items[1].quote_time.as_deref(), Some("00:37"));
        assert_eq!(items[2].due_text.as_deref(), Some("Before January 31st"));
        assert_eq!(items[3].task, "Include two split tests in all testing");
        assert_eq!(items[3].due_text, None);
        assert_eq!(items[3].quote_time.as_deref(), Some("00:57"));
        assert_eq!(items[0].item_key, "send the email");
    }

    #[test]
    fn m1_rows() {
        let items = parse_action_items(M1);
        assert_eq!(items.len(), 13);
        let mine: Vec<&ParsedItem> = items.iter().filter(|i| i.mine).collect();
        assert_eq!(mine.len(), 6);
        assert!(mine.iter().all(|i| i.owner == "Me" && !i.flagged));
        assert_eq!(mine[0].task, "Chase PayLink for production credentials once Kondwani sends documents");
        assert_eq!(mine[0].due_text, None);
        assert_eq!(mine[2].due_text.as_deref(), Some("Wednesday the third"));
        assert_eq!(mine[0].quote_time.as_deref(), Some("07:05"));
        assert!(mine[0].quote.as_deref().unwrap().starts_with("I'll take that one."));
        let others: Vec<&ParsedItem> = items.iter().filter(|i| !i.mine).collect();
        assert_eq!(others.len(), 7);
        assert_eq!(others[0].owner, "Chanda");
        assert_eq!(others[6].owner, "Mwila");
        // the Corrected-by section is not parsed as action items
        assert!(items.iter().all(|i| !i.task.contains("due date")));
    }

    #[test]
    fn m2_rows_and_flagged_items() {
        let items = parse_action_items(M2);
        let table: Vec<&ParsedItem> = items.iter().filter(|i| !i.flagged).collect();
        assert_eq!(table.len(), 9);
        assert_eq!(table.iter().filter(|i| i.mine).count(), 3);
        assert_eq!(table[0].quote_time.as_deref(), Some("06:41"));
        let flagged: Vec<&ParsedItem> = items.iter().filter(|i| i.flagged).collect();
        assert_eq!(flagged.len(), 3);
        assert!(flagged.iter().all(|i| i.mine && i.owner == "Me"));
        assert_eq!(flagged[0].task, "Call insurance broker to get renewal quote for both flats");
        assert_eq!(flagged[0].quote_time.as_deref(), Some("09:58"));
        assert_eq!(flagged[0].due_text, None);
        assert_eq!(flagged[1].task, "Send formal demand letter to Mr. Zulu regarding unpaid rent");
        assert_eq!(flagged[1].due_text.as_deref(), Some("Before December 10th"));
        assert_eq!(flagged[1].quote_time.as_deref(), Some("25:14"));
        assert_eq!(flagged[2].task, "Forward electrician's K650 cash payment receipt to Chilufya");
        // the Open Questions line is not an action item
        assert_eq!(items.len(), 12);
    }

    #[test]
    fn none_noted_gives_no_items() {
        let md = "**My Action Items**\n\n| Task | Due | Exact quote | Time |\n| --- | --- | --- | --- |\n| None noted in this section. | | | |\n\n**Others' Action Items**\nNone noted in this section.\n";
        assert!(parse_action_items(md).is_empty());
    }

    #[test]
    fn heading_styles_and_missing_columns() {
        let md = "## My Action Items\n\n| Task | Due |\n|---|---|\n|  Call the bank  |  Friday  |\n| Pay rent \\| deposit | Not stated |\n|  | |\n\n### Others' Action Items\n| Owner | Task |\n| --- | --- |\n| ray | Fix the door |\n| Sam | Order tiles |\n";
        let items = parse_action_items(md);
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].task, "Call the bank");
        assert_eq!(items[0].due_text.as_deref(), Some("Friday"));
        assert_eq!(items[0].quote, None);
        assert_eq!(items[1].task, "Pay rent | deposit");
        assert_eq!(items[1].due_text, None);
        assert!(items[2].mine && items[2].owner == "Me");
        assert!(!items[3].mine && items[3].owner == "Sam");
    }

    /// What the editor's markdown export looks like after Ray edits the notes: ATX headings,
    /// bold-wrapped header cells, escaped characters and no alignment row colons.
    #[test]
    fn blocknote_style_variant() {
        let md = "## Summary\n\nThe meeting involved testing.\n\n## Key Decisions\n\nNone noted in this section.\n\n## My Action Items\n\nNone noted in this section.\n\n## Others' Action Items\n\n| **Owner** | **Task** | **Due** | **Exact quote** | **Time** |\n| --- | --- | --- | --- | --- |\n| Unclear | Send the email | Today | Send the email today, alright? | 00:32 |\n| Unclear | Ensure test is ready for December 17th | December 17th | make sure the test is ready for the seventeenth of december | 00:37 |\n| Unclear | Complete five home tests before January 31st | Before January 31st | make sure that you have all five home tests done before the thirty first of January | 00:37 |\n| Unclear | Include two split tests in all testing | Not stated | We have two split tests included in all that testing as well | 00:57 |\n\n## Open Questions\n\nNone noted in this section.\n";
        let items = parse_action_items(md);
        assert_eq!(items.len(), 4);
        let original = parse_action_items(TESTCALL);
        assert_eq!(
            items.iter().map(|i| i.item_key.clone()).collect::<Vec<_>>(),
            original.iter().map(|i| i.item_key.clone()).collect::<Vec<_>>()
        );
        assert_eq!(items[3].due_text, None);
        assert_eq!(items[0].quote_time.as_deref(), Some("00:32"));
    }

    #[test]
    fn key_is_normalised() {
        assert_eq!(normalise_key("  Send   the Email!! "), "send the email");
    }
}
