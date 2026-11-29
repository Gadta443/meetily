//! Deterministic transcript checks for generated meeting notes.
//!
//! Port of the CHECKING logic of `tasks/T03-reference/guarded.py`. Takes the markdown a model
//! produced plus the transcript and removes / corrects what the transcript does not support.

use regex::Regex;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, Clone, Default)]
pub struct GuardReport {
    /// (section, item, reason)
    pub flagged: Vec<(String, String, String)>,
    pub fixes: Vec<String>,
    pub not_found: Vec<String>,
}

// ---------------------------------------------------------------------------
// Regexes (compiled once)
// ---------------------------------------------------------------------------

struct Rx {
    line: Regex,
    num_token: Regex,
    quote_split: Regex,
    commit: Regex,
    accept: Regex,
    section: Regex,
    table_sep: Regex,
    table_header: Regex,
    bullet_ts: Regex,
    numbers: Regex,
    transcript_numbers: Regex,
    short_number: Regex,
    long_timestamp: Regex,
}

fn rx() -> &'static Rx {
    static RX: OnceLock<Rx> = OnceLock::new();
    RX.get_or_init(|| Rx {
        line: Regex::new(r"^\[(\d{1,3}:\d{2}(?::\d{2})?)\]\s*(.*)$").expect("line regex"),
        num_token: Regex::new(r"^k?(\d[\d,]*(?:\.\d+)?)(?:st|nd|rd|th|k)?$").expect("num regex"),
        quote_split: Regex::new(r"\.\.\.|…").expect("split regex"),
        commit: Regex::new(
            r"\b(i'll|i will|i can|i'm going to|let me|leave (that|it) with me|i'll take|i'd be happy|on me|i'll do|i'll sort|i'll handle|i'll send|i'll make sure|mine)\b",
        )
        .expect("commit regex"),
        accept: Regex::new(
            r"^(yes|yeah|sure|okay|ok|fine|of course|no problem)\b|\b(i'll|i will|i can|let me)\b",
        )
        .expect("accept regex"),
        section: Regex::new(r"^\s*(?:\*\*(.+?)\*\*|#{2,3}\s+(.+?))\s*$").expect("section regex"),
        table_sep: Regex::new(r"^\s*\|\s*:?-{3,}").expect("sep regex"),
        table_header: Regex::new(r"\|\s*(Task|Owner)\s*\|").expect("header regex"),
        bullet_ts: Regex::new(r"\[(\d{1,3}:\d{2}(?::\d{2})?)\]").expect("bullet regex"),
        numbers: Regex::new(r"\d[\d,]*(?:\.\d+)?").expect("numbers regex"),
        transcript_numbers: Regex::new(r"\d+(?:\.\d+)?").expect("tnums regex"),
        short_number: Regex::new(r"^\d{1,2}$").expect("short regex"),
        long_timestamp: Regex::new(r"\d{3}:\d{2}(?::\d{2})?").expect("ts regex"),
    })
}

// ---------------------------------------------------------------------------
// Normalisation
// ---------------------------------------------------------------------------

const UNITS: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen",
    "nineteen",
];
const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

fn numw(w: &str) -> Option<i64> {
    if let Some(i) = UNITS.iter().position(|u| *u == w) {
        return Some(i as i64);
    }
    TENS.iter().position(|t| *t == w).map(|i| (i as i64 + 2) * 10)
}

fn ord_word(w: &str) -> Option<i64> {
    let v = match w {
        "first" => 1,
        "second" => 2,
        "third" => 3,
        "fourth" => 4,
        "fifth" => 5,
        "sixth" => 6,
        "seventh" => 7,
        "eighth" => 8,
        "ninth" => 9,
        "tenth" => 10,
        "eleventh" => 11,
        "twelfth" => 12,
        "thirteenth" => 13,
        "fourteenth" => 14,
        "fifteenth" => 15,
        "sixteenth" => 16,
        "seventeenth" => 17,
        "eighteenth" => 18,
        "nineteenth" => 19,
        "twentieth" => 20,
        "thirtieth" => 30,
        _ => return None,
    };
    Some(v)
}

fn month_full(w: &str) -> Option<&'static str> {
    let v = match w {
        "jan" => "january",
        "feb" => "february",
        "mar" => "march",
        "apr" => "april",
        "jun" => "june",
        "jul" => "july",
        "aug" => "august",
        "sep" => "september",
        "sept" => "september",
        "oct" => "october",
        "nov" => "november",
        "dec" => "december",
        _ => return None,
    };
    Some(v)
}

fn is_number_word(w: &str) -> bool {
    numw(w).is_some() || ord_word(w).is_some()
}

/// 'two hundred' -> '200', 'twenty first' -> '21', 'tenth' -> '10', '10th' -> '10', 'k18,500' -> '18500'.
fn words_to_digits(tokens: &[&str]) -> Vec<String> {
    let n = tokens.len();
    let mut out: Vec<String> = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        let w = tokens[i];
        if let Some(caps) = rx().num_token.captures(w) {
            out.push(caps[1].replace(',', ""));
            i += 1;
            continue;
        }
        if is_number_word(w) {
            let mut total: i64 = 0;
            let mut cur: i64 = 0;
            let mut j = i;
            while j < n {
                let t = tokens[j];
                if !(is_number_word(t) || t == "hundred" || t == "thousand" || t == "and") {
                    break;
                }
                if t == "and" {
                    if j + 1 < n && is_number_word(tokens[j + 1]) && cur != 0 {
                        j += 1;
                        continue;
                    }
                    break;
                }
                if t == "hundred" {
                    cur = cur.max(1).saturating_mul(100);
                } else if t == "thousand" {
                    total = total.saturating_add(cur.max(1).saturating_mul(1000));
                    cur = 0;
                } else if let Some(o) = ord_word(t) {
                    cur = cur.saturating_add(o);
                    j += 1;
                    break;
                } else {
                    cur = cur.saturating_add(numw(t).unwrap_or(0));
                }
                j += 1;
            }
            let sum = total.saturating_add(cur);
            let mut val = sum.to_string();
            if j + 3 <= n && tokens[j] == "and" && tokens[j + 1] == "a" && tokens[j + 2] == "half" {
                val = format!("{}.5", sum);
                j += 3;
            } else if j + 1 < n
                && tokens[j] == "point"
                && numw(tokens[j + 1]).map_or(false, |v| v < 10)
            {
                let mut k = j + 1;
                let mut dec = String::new();
                while k < n {
                    match numw(tokens[k]) {
                        Some(v) if v < 10 => {
                            dec.push_str(&v.to_string());
                            k += 1;
                        }
                        _ => break,
                    }
                }
                val = format!("{}.{}", sum, dec);
                j = k;
            }
            out.push(val);
            i = j;
            continue;
        }
        out.push(month_full(w).unwrap_or(w).to_string());
        i += 1;
    }
    out
}

fn norm(s: &str) -> String {
    let lowered = s
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace('\u{2018}', "'")
        .replace('-', " ");
    // keep only [a-z0-9'%., ]; anything else becomes a space
    let chars: Vec<char> = lowered
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || c == '\''
                || c == '%'
                || c == '.'
                || c == ','
                || c == ' '
            {
                c
            } else {
                ' '
            }
        })
        .collect();
    // a '.' or ',' survives only between two digits
    let mut cleaned = String::with_capacity(chars.len());
    for (k, &c) in chars.iter().enumerate() {
        if c == '.' || c == ',' {
            let prev_digit = k > 0 && chars[k - 1].is_ascii_digit();
            let next_digit = k + 1 < chars.len() && chars[k + 1].is_ascii_digit();
            cleaned.push(if prev_digit && next_digit { c } else { ' ' });
        } else {
            cleaned.push(c);
        }
    }
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    words_to_digits(&tokens).join(" ")
}

// ---------------------------------------------------------------------------
// Transcript
// ---------------------------------------------------------------------------

struct Line {
    ts: String,
    speaker: String,
}

struct Ctx {
    lines: Vec<Line>,
    nlines: Vec<String>,
    ts_index: HashMap<String, usize>,
    full: String,
}

fn split_speaker(rest: &str) -> (String, String) {
    if let Some(p) = rest.find(':') {
        let label = rest[..p].trim();
        let words = label.split_whitespace().count();
        if !label.is_empty()
            && label.chars().count() <= 30
            && words <= 3
            && label.chars().next().map_or(false, |c| c.is_alphabetic())
        {
            return (label.to_string(), rest[p + 1..].trim().to_string());
        }
    }
    (String::new(), rest.to_string())
}

fn parse_transcript(transcript: &str) -> Ctx {
    let mut lines = Vec::new();
    let mut nlines = Vec::new();
    let mut ts_index: HashMap<String, usize> = HashMap::new();
    for raw in transcript.lines() {
        let l = raw.trim();
        let caps = match rx().line.captures(l) {
            Some(c) => c,
            None => continue,
        };
        let rest = caps[2].trim();
        if rest.is_empty() {
            continue;
        }
        let ts = caps[1].to_string();
        let (speaker, text) = split_speaker(rest);
        ts_index.entry(ts.clone()).or_insert(lines.len());
        nlines.push(norm(&text));
        lines.push(Line { ts, speaker });
    }
    let full = nlines.join(" ");
    Ctx { lines, nlines, ts_index, full }
}

// ---------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------

const STOP: &[&str] = &[
    "the", "a", "an", "of", "to", "and", "or", "by", "on", "in", "at", "for", "is", "it", "this",
    "that", "be", "before", "after", "until", "next", "end",
];

fn is_stop(w: &str) -> bool {
    STOP.contains(&w)
}

/// Ok((line index, time_corrected)) or Err(reason).
fn find_quote(ctx: &Ctx, quote: &str, ts: &str) -> Result<(usize, bool), &'static str> {
    let n = ctx.lines.len();
    let stripped = quote.trim_matches(|c: char| c == '"' || c == '\u{201C}' || c == '\u{201D}' || c == ' ');
    let frags: Vec<&str> = rx()
        .quote_split
        .split(stripped)
        .filter(|f| norm(f).split_whitespace().count() >= 3)
        .collect();
    let idx = ctx.ts_index.get(ts).copied();

    if frags.len() > 1 {
        // stitched quote: every fragment verbatim, near the stated time if possible
        let locate = |f: &str, lo: usize, hi: usize| -> Option<usize> {
            let nf = norm(f);
            (lo..hi).find(|&j| ctx.nlines[j].contains(nf.as_str()))
        };
        let (lo, hi) = match idx {
            Some(i) => (i.saturating_sub(15), (i + 16).min(n)),
            None => (0, n),
        };
        let hits: Vec<Option<usize>> = frags.iter().map(|f| locate(*f, lo, hi)).collect();
        if hits.iter().all(|h| h.is_some()) {
            if let Some(Some(last)) = hits.last() {
                return Ok((*last, false));
            }
        }
        let hits2: Vec<Option<usize>> = frags.iter().map(|f| locate(*f, 0, n)).collect();
        if hits2.iter().any(|h| h.is_none()) {
            return Err("quote not found in transcript");
        }
        if let Some(Some(last)) = hits2.last() {
            return Ok((*last, true));
        }
        return Err("quote not found in transcript");
    }

    let q = norm(stripped);
    let qt: Vec<&str> = q.split_whitespace().collect();
    if qt.len() < 3 {
        return Err("quote too short");
    }
    if let Some(i) = idx {
        for j in i.saturating_sub(1)..(i + 2).min(n) {
            if ctx.nlines[j].contains(q.as_str()) {
                return Ok((j, false));
            }
        }
    }
    for (j, l) in ctx.nlines.iter().enumerate() {
        if l.contains(q.as_str()) {
            return Ok((j, true));
        }
    }
    // fuzzy: at least 85% of the quote words in one line
    let mut best = 0.0f64;
    let mut best_j: Option<usize> = None;
    for (j, l) in ctx.nlines.iter().enumerate() {
        let lt: HashSet<&str> = l.split_whitespace().collect();
        let mut hit = 0usize;
        for w in &qt {
            if lt.contains(*w) {
                hit += 1;
            }
        }
        let score = hit as f64 / qt.len() as f64;
        if score > best {
            best = score;
            best_j = Some(j);
        }
    }
    match best_j {
        Some(j) if best >= 0.85 => Ok((j, false)),
        _ => Err("quote not found in transcript"),
    }
}

fn due_ok(ctx: &Ctx, due: &str, j: usize) -> bool {
    let d = norm(due);
    if matches!(d.as_str(), "not stated" | "none" | "" | "n a" | "na") {
        return true;
    }
    let words: Vec<&str> = d.split_whitespace().filter(|w| !is_stop(w)).collect();
    if words.is_empty() {
        return true;
    }
    let lo = j.saturating_sub(6);
    let hi = (j + 7).min(ctx.nlines.len());
    let window = ctx.nlines[lo..hi].join(" ");
    let hit = words.iter().filter(|w| window.contains(**w)).count();
    hit as f64 / words.len() as f64 >= 0.6
}

fn owner_ok(ctx: &Ctx, owner: &str) -> bool {
    let o = norm(owner);
    if o == "me" || o == "unclear" {
        return true;
    }
    o.split_whitespace()
        .filter(|w| w.chars().count() > 1)
        .all(|w| ctx.full.contains(w))
}

fn is_my_commitment(ctx: &Ctx, quote: &str, j: usize) -> bool {
    let r = rx();
    let spk = ctx.lines[j].speaker.trim().to_lowercase();
    let text = r
        .quote_split
        .split(quote)
        .map(norm)
        .collect::<Vec<String>>()
        .join(" ");
    if spk == "me" {
        return r.commit.is_match(&text);
    }
    // someone else speaking: the recorder must accept within the next 2 lines
    (j + 1..(j + 3).min(ctx.lines.len())).any(|k| {
        ctx.lines[k].speaker.trim().to_lowercase() == "me" && r.accept.is_match(&ctx.nlines[k])
    })
}

pub(crate) fn split_sections(text: &str) -> Vec<(Option<String>, Vec<String>)> {
    let mut parts: Vec<(Option<String>, Vec<String>)> = Vec::new();
    let mut cur: Option<String> = None;
    let mut buf: Vec<String> = Vec::new();
    for l in text.lines() {
        if let Some(m) = rx().section.captures(l) {
            parts.push((cur.take(), std::mem::take(&mut buf)));
            let title = m
                .get(1)
                .or_else(|| m.get(2))
                .map(|x| x.as_str().trim().to_string())
                .unwrap_or_default();
            cur = Some(title);
        } else {
            buf.push(l.to_string());
        }
    }
    parts.push((cur, buf));
    parts
}

fn cells(row: &str) -> Vec<String> {
    row.trim()
        .trim_matches('|')
        .split('|')
        .map(|c| c.trim().to_string())
        .collect()
}

fn check_table(
    ctx: &Ctx,
    title: &str,
    body: &[String],
    has_owner: bool,
    rep: &mut GuardReport,
) -> Vec<String> {
    let r = rx();
    let mut out: Vec<String> = Vec::new();
    for l in body {
        if !l.trim().starts_with('|') || r.table_sep.is_match(l) || r.table_header.is_match(l) {
            out.push(l.clone());
            continue;
        }
        let c = cells(l);
        if c.iter().any(|x| x.to_lowercase().contains("none noted")) || !c.iter().any(|x| !x.trim().is_empty()) {
            continue;
        }
        let (owner, task, due, quote, ts_raw) = if has_owner && c.len() >= 5 {
            (c[0].clone(), c[1].clone(), c[2].clone(), c[3].clone(), c[4].clone())
        } else if !has_owner && c.len() >= 4 {
            ("Me".to_string(), c[0].clone(), c[1].clone(), c[2].clone(), c[3].clone())
        } else {
            rep.flagged.push((
                title.to_string(),
                l.trim().to_string(),
                "row format not recognised".to_string(),
            ));
            continue;
        };
        let ts = ts_raw.trim_matches(|ch: char| ch == '[' || ch == ']' || ch == ' ').to_string();
        let (j, corrected) = match find_quote(ctx, &quote, &ts) {
            Ok(v) => v,
            Err(reason) => {
                rep.flagged.push((
                    title.to_string(),
                    format!("{}: {} (due {}) [{}]", owner, task, due, ts),
                    reason.to_string(),
                ));
                continue;
            }
        };
        if !has_owner && !is_my_commitment(ctx, &quote, j) {
            rep.flagged.push((
                title.to_string(),
                format!("Me: {} [{}]", task, ts),
                "quote looks like a request to someone else, not your own commitment".to_string(),
            ));
            continue;
        }
        let mut new_cells = c.clone();
        if !due_ok(ctx, &due, j) {
            rep.fixes.push(format!(
                "{}: \"{}\" due date \"{}\" removed (not said in the transcript)",
                owner, task, due
            ));
            new_cells[if has_owner { 2 } else { 1 }] = "Not stated".to_string();
        }
        if has_owner && !owner_ok(ctx, &owner) {
            rep.fixes.push(format!(
                "\"{}\" owner \"{}\" changed to Unclear (name not in the transcript)",
                task, owner
            ));
            new_cells[0] = "Unclear".to_string();
        }
        if corrected {
            new_cells[if has_owner { 4 } else { 3 }] = ctx.lines[j].ts.clone();
        }
        out.push(format!("| {} |", new_cells.join(" | ")));
    }
    out
}

fn check_ts_list(ctx: &Ctx, title: &str, body: Vec<String>, rep: &mut GuardReport) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in body {
        let trimmed = l.trim();
        let bullet = trimmed.starts_with('-') || trimmed.starts_with('*');
        let found = rx().bullet_ts.captures(&l);
        if let (true, Some(m)) = (bullet, found) {
            let stamp = m.get(1).map(|g| g.as_str()).unwrap_or("");
            let start = m.get(0).map(|g| g.start()).unwrap_or(0);
            let i = match ctx.ts_index.get(stamp) {
                Some(i) => *i,
                None => {
                    rep.flagged.push((
                        title.to_string(),
                        trimmed.to_string(),
                        "timestamp not in transcript".to_string(),
                    ));
                    continue;
                }
            };
            let lo = i.saturating_sub(4);
            let hi = (i + 5).min(ctx.nlines.len());
            let window_text = ctx.nlines[lo..hi].join(" ");
            let window: HashSet<&str> = window_text.split_whitespace().collect();
            let before = norm(&l[..start]);
            let words: Vec<&str> = before
                .split_whitespace()
                .filter(|w| w.chars().count() > 3 && !is_stop(w))
                .collect();
            if !words.is_empty() {
                let mut hit = 0usize;
                for w in &words {
                    if window.contains(*w) {
                        hit += 1;
                    }
                }
                if (hit as f64 / words.len() as f64) < 0.34 {
                    rep.flagged.push((
                        title.to_string(),
                        trimmed.to_string(),
                        "not supported by the transcript near that timestamp".to_string(),
                    ));
                    continue;
                }
            }
        }
        out.push(l);
    }
    out
}

fn dictionary() -> Option<&'static HashSet<String>> {
    static DICT: OnceLock<Option<HashSet<String>>> = OnceLock::new();
    DICT.get_or_init(|| {
        std::fs::read("/usr/share/dict/words").ok().map(|bytes| {
            String::from_utf8_lossy(&bytes)
                .lines()
                .map(|w| w.trim().to_lowercase())
                .collect()
        })
    })
    .as_ref()
}

fn known_word(dict: &HashSet<String>, w: &str) -> bool {
    let l = w.to_lowercase();
    if l.len() < 3 || !l.is_ascii() {
        return dict.contains(&l);
    }
    let mut cands: Vec<String> = vec![
        l.clone(),
        l.trim_end_matches('s').to_string(),
        l[..l.len() - 1].to_string(),
    ];
    if l.ends_with("ly") {
        cands.push(l[..l.len() - 2].to_string());
    }
    if l.ends_with("ed") || l.ends_with("es") {
        cands.push(l[..l.len() - 2].to_string());
    }
    if l.ends_with("ing") {
        cands.push(l[..l.len() - 3].to_string());
    }
    cands.iter().any(|c| dict.contains(c))
}

/// Capitalised words in mid-sentence position: `(?<=[a-z,;] )[A-Z][a-z]{2,}\b` done by hand.
fn mid_sentence_capitalised(text: &str) -> BTreeSet<String> {
    let ch: Vec<char> = text.chars().collect();
    let mut set = BTreeSet::new();
    let mut p = 2usize;
    while p < ch.len() {
        if ch[p].is_ascii_uppercase()
            && ch[p - 1] == ' '
            && (ch[p - 2].is_ascii_lowercase() || ch[p - 2] == ',' || ch[p - 2] == ';')
        {
            let mut q = p + 1;
            while q < ch.len() && ch[q].is_ascii_lowercase() {
                q += 1;
            }
            let lower_run = q - p - 1;
            let boundary = q >= ch.len() || !(ch[q].is_alphanumeric() || ch[q] == '_');
            if lower_run >= 2 && boundary {
                set.insert(ch[p..q].iter().collect::<String>());
            }
        }
        p += 1;
    }
    set
}

const TEMPLATE_WORDS: &str = "summary key decisions decision me my others action items task due exact quote time owner none noted in this section not stated open questions question discussion highlights unclear title needs checking the a an monday tuesday wednesday thursday friday saturday sunday january february march april may june july august september october november december english";

/// One action-item table row, used by the meeting-memory learning code.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TableRow {
    pub section: String,
    pub task: String,
    /// Rebuilt as `"| " + cells.join(" | ") + " |"`.
    pub row: String,
}

/// Rows of the "My ..." / "... Action Items" tables. The "Corrected by transcript check" and
/// "Needs checking" sections are ignored.
pub(crate) fn action_table_rows(markdown: &str) -> Vec<TableRow> {
    let r = rx();
    let mut out: Vec<TableRow> = Vec::new();
    for (title, body) in split_sections(markdown) {
        let t = match title {
            Some(t) => t,
            None => continue,
        };
        let tl = t.to_lowercase();
        if !tl.contains("action") || tl.contains("corrected by") || tl.contains("needs checking") {
            continue;
        }
        let task_idx = if tl.starts_with("my") { 0 } else { 1 };
        for l in &body {
            if !l.trim().starts_with('|') || r.table_sep.is_match(l) || r.table_header.is_match(l) {
                continue;
            }
            let c = cells(l);
            if c.iter().any(|x| x.to_lowercase().contains("none noted"))
                || !c.iter().any(|x| !x.trim().is_empty())
            {
                continue;
            }
            let task = match c.get(task_idx) {
                Some(task) => task.trim().to_string(),
                None => continue,
            };
            out.push(TableRow { section: t.clone(), task, row: format!("| {} |", c.join(" | ")) });
        }
    }
    out
}

/// Check generated notes against the transcript. Returns the corrected markdown and a report.
/// Transcripts with fewer than 5 parseable lines are returned unchanged.
pub fn guard_summary(markdown: &str, transcript: &str) -> (String, GuardReport) {
    let mut rep = GuardReport::default();
    let ctx = parse_transcript(transcript);
    if ctx.lines.len() < 5 {
        return (markdown.to_string(), rep);
    }

    let mut out: Vec<String> = Vec::new();
    for (title, body) in split_sections(markdown) {
        let mut body = body;
        if let Some(t) = &title {
            out.push(format!("**{}**", t));
            let tl = t.to_lowercase();
            if tl.contains("action") {
                body = check_table(&ctx, t, &body, !tl.starts_with("my"), &mut rep);
            } else if tl.contains("decision") || tl.contains("question") {
                body = check_ts_list(&ctx, t, body, &mut rep);
            }
        }
        out.extend(body);
    }
    let mut final_md = out.join("\n");

    // numbers anywhere in the report must exist in the transcript
    let r = rx();
    let tnums: HashSet<&str> = r.transcript_numbers.find_iter(&ctx.full).map(|m| m.as_str()).collect();
    let scan_text = r.long_timestamp.replace_all(&final_md, " ").into_owned();
    let mut bad_set: BTreeSet<String> = BTreeSet::new();
    for m in r.numbers.find_iter(&scan_text) {
        let n = m.as_str();
        if tnums.contains(n.replace(',', "").as_str()) || r.short_number.is_match(n) {
            continue;
        }
        bad_set.insert(n.to_string());
    }
    let mut bad: Vec<String> = bad_set.into_iter().collect();

    // names / terms not in the transcript or a dictionary
    if let Some(dict) = dictionary() {
        let tl = transcript.to_lowercase();
        let template_words: HashSet<&str> = TEMPLATE_WORDS.split_whitespace().collect();
        for w in mid_sentence_capitalised(&final_md) {
            let lw = w.to_lowercase();
            if tl.contains(lw.as_str()) || template_words.contains(lw.as_str()) || known_word(dict, &w) {
                continue;
            }
            bad.push(format!("name/term '{}'", w));
        }
    }

    if !rep.fixes.is_empty() {
        final_md.push_str("\n\n**🔧 Corrected by transcript check**\n\n");
        let items: Vec<String> = rep.fixes.iter().map(|x| format!("- {}", x)).collect();
        final_md.push_str(&items.join("\n"));
    }
    if !rep.flagged.is_empty() || !bad.is_empty() {
        final_md.push_str("\n\n**⚠️ Needs checking (could not be verified against the transcript)**\n\n");
        let items: Vec<String> = rep
            .flagged
            .iter()
            .map(|(sec, item, why)| format!("- {}: {} — {}", sec, item, why))
            .collect();
        final_md.push_str(&items.join("\n"));
        if !bad.is_empty() {
            final_md.push_str("\n- Not found in the transcript: ");
            final_md.push_str(&bad.join(", "));
        }
    }
    rep.not_found = bad;
    (final_md, rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    const M1_OUT: &str = include_str!("../../../../tasks/T03-reference/fixtures/m1_model_output.md");
    const M1_TR: &str = include_str!("../../../../tasks/T03-reference/fixtures/m1_transcript.txt");
    const M1_EXP: &str = include_str!("../../../../tasks/T03-reference/fixtures/m1_expected.json");
    const M2_OUT: &str = include_str!("../../../../tasks/T03-reference/fixtures/m2_model_output.md");
    const M2_TR: &str = include_str!("../../../../tasks/T03-reference/fixtures/m2_transcript.txt");
    const M2_EXP: &str = include_str!("../../../../tasks/T03-reference/fixtures/m2_expected.json");
    const FAKE_OUT: &str = include_str!("../../../../tasks/T03-reference/fixtures/m1_fake_output.md");
    const FAKE_EXP: &str = include_str!("../../../../tasks/T03-reference/fixtures/m1fake_expected.json");

    fn strings(v: &serde_json::Value) -> Vec<String> {
        v.as_array()
            .expect("array")
            .iter()
            .map(|s| s.as_str().expect("string").to_string())
            .collect()
    }

    fn check_case(output: &str, transcript: &str, expected: &str) {
        let (_md, rep) = guard_summary(output, transcript);
        let exp: serde_json::Value = serde_json::from_str(expected).expect("valid json");
        let exp_flagged: Vec<(String, String)> = exp["flagged"]
            .as_array()
            .expect("flagged array")
            .iter()
            .map(|p| {
                (
                    p[0].as_str().expect("section").to_string(),
                    p[1].as_str().expect("reason").to_string(),
                )
            })
            .collect();
        let got_flagged: Vec<(String, String)> = rep
            .flagged
            .iter()
            .map(|(s, _, reason)| (s.clone(), reason.clone()))
            .collect();
        assert_eq!(got_flagged, exp_flagged);
        assert_eq!(rep.fixes, strings(&exp["fixes"]));
        assert_eq!(rep.not_found, strings(&exp["not_found"]));
    }

    #[test]
    fn guard_m1() {
        check_case(M1_OUT, M1_TR, M1_EXP);
    }

    #[test]
    fn guard_m2() {
        check_case(M2_OUT, M2_TR, M2_EXP);
    }

    #[test]
    fn guard_m1_fake() {
        check_case(FAKE_OUT, M1_TR, FAKE_EXP);
    }

    #[test]
    fn short_transcript_is_untouched() {
        let (md, rep) = guard_summary("**Summary**\n\nHello", "[00:01] Me: hi there");
        assert_eq!(md, "**Summary**\n\nHello");
        assert!(rep.flagged.is_empty() && rep.fixes.is_empty() && rep.not_found.is_empty());
    }

    #[test]
    fn norm_cases() {
        assert_eq!(norm("Wednesday the tenth"), "wednesday the 10");
        assert_eq!(norm("two hundred"), "200");
        assert_eq!(norm("K18,500"), "18500");
        assert_eq!(norm("two and a half percent"), "2.5 percent");
        assert_eq!(norm("twenty-one thousand"), "21000");
        assert_eq!(norm("the twenty first of Dec"), "the 21 of december");
    }

    #[test]
    fn parses_old_format_lines() {
        let ctx = parse_transcript("[105:30] Me: hello there\n[1:02:03] no speaker here\nnot a line");
        assert_eq!(ctx.lines.len(), 2);
        assert_eq!(ctx.lines[0].speaker, "Me");
        assert_eq!(ctx.lines[1].speaker, "");
        assert_eq!(ctx.lines[1].ts, "1:02:03");
    }
}
