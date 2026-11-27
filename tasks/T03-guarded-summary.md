# T03: Guarded meeting notes (new template, prompt rules, transcript checks in Rust)

Repo ~/Developer/meetily, branch `me-vs-others`. Rust app: `frontend/src-tauri/`.
Reference implementation (binding behaviour): `tasks/T03-reference/guarded.py` (Python prototype, tested on
2 meetings + a fake output with planted errors). Port its CHECKING logic to Rust exactly; you do not need its
LLM-calling, sweep, or CLI code. Fixtures and expected results: `tasks/T03-reference/fixtures/`.

## 1. Template
Replace `frontend/src-tauri/templates/standard_meeting.json` with the content of
`tasks/T03-reference/template_guarded.json` (same template id/file name, so it stays the default).

## 2. System prompt
In `src/summary/processor.rs` `build_final_report_system_prompt`, insert the block below (verbatim) between
the CRITICAL INSTRUCTIONS list and `**SECTION-SPECIFIC INSTRUCTIONS:**`, separated by blank lines. It is the
`GUARDRAILS` string in guarded.py. Keep a `const ACCURACY_RULES: &str` for it. Update the existing prompt unit
tests in processor.rs if they assert on the exact text.

```
**ACCURACY RULES (most important):**
- Every fact must come from the transcript. Never guess, infer or fill gaps. Missing information is better than wrong information.
- An action item needs someone who agreed to do it or accepted it. NOT action items: ideas that were rejected or parked, tasks someone declined, tasks cancelled later, plans that depend on a condition with no owner, tasks already done, hypotheticals, wishes.
- If a task was reassigned or its deadline changed later in the meeting, use the final owner and deadline, and quote the line where it was finalised.
- "Exact quote": copy 5 to 25 consecutive words exactly as written in ONE transcript line. No paraphrasing, no "...". "Time": that line's timestamp exactly as written.
- "Due": copy the timing words as spoken (for example "Friday the fifth", "before month end"). If no timing was said for that task, write "Not stated". Never invent or convert dates.
- Copy names, amounts and numbers exactly as they appear in the transcript.
```

## 3. New module `src/summary/guard.rs`
Public API:
```rust
pub struct GuardReport { pub flagged: Vec<(String /*section*/, String /*item*/, String /*reason*/)>,
                         pub fixes: Vec<String>, pub not_found: Vec<String> }
pub fn guard_summary(markdown: &str, transcript: &str) -> (String /*guarded markdown*/, GuardReport)
```
Port from guarded.py, same rules, thresholds and messages (tests compare reason strings):
- Transcript parsing: lines `[M:SS]`, `[MM:SS]`, `[MMM:SS]` or `[H:MM:SS]` then optional `Speaker:` then text.
  Accept minutes with 1-3 digits. Lines without a speaker label (old meetings) get speaker "". Ignore other lines.
- `norm` incl. `words_to_digits` (cardinal/ordinal words, "and a half", "point five", K-prefixed amounts, ordinal
  suffixes, month abbreviations, hyphens to spaces).
- `find_quote` incl. stitched quotes ("..."/"…": every fragment verbatim within ±15 lines of the stated time,
  else anywhere → time corrected), exact substring within ±1 line, anywhere → time corrected, fuzzy ≥ 85% of quote
  words in one line, quotes < 3 words rejected.
- `due_ok` (±6 lines window, ≥ 60% of non-stopword due words present; "Not stated"/"none"/"" always ok).
- `owner_ok`, `is_my_commitment` with the same COMMIT/ACCEPT regexes (quote text only for "Me" lines; for other
  speakers, a "Me" line accepting within the next 2 lines).
- Section splitting (`**Title**` or `##`/`###` headings), table rows (skip header, separator, empty and
  "None noted" rows), "My ..." tables have no Owner column, other "...Action Items" tables have Owner first.
- Row outcomes exactly as in guarded.py: quote not found → removed + flagged; My-row not a commitment → removed +
  flagged; due unsupported → due set to "Not stated" + fix message; owner unsupported → "Unclear" + fix message;
  time corrected → Time cell replaced. Rebuilt rows use `"| " + cells.join(" | ") + " |"`.
- Decisions / Open Questions bullets with `[MM:SS]`: timestamp must exist; content words (len > 3, not stopwords)
  ≥ 34% present within ±4 lines, else removed + flagged.
- Numbers: every number in the final markdown not present in the normalised transcript is listed (ignore 1-2 digit
  numbers). Names: mid-sentence capitalised words (regex lookbehind equivalent: preceded by `[a-z,;] `) that are not
  in the transcript, not template words, and not in `/usr/share/dict/words` (load once with `OnceLock`; if the file
  can't be read, skip the name check silently).
- Append, in this order, only when non-empty: `**🔧 Corrected by transcript check**` list of fixes, then
  `**⚠️ Needs checking (could not be verified against the transcript)**` list of flagged items and
  `- Not found in the transcript: a, b`.
- Use the `regex` crate only if it is already in Cargo.toml; otherwise implement with std. No new crates.

## 4. Wire it in
In `src/summary/processor.rs` `generate_meeting_summary`: after the final markdown is produced and after the
English normalisation step, call `guard_summary(&final_markdown, text)` when the final output language is English
(`ReturnEnglish` or `NormalizeEnglish`); skip it for `Translate`. Log the counts (flagged/fixes/not_found) with
`info!`, never the content. If the transcript has fewer than 5 parseable lines, skip the guard.

## 5. Tests (in guard.rs, `#[cfg(test)]`)
Use `include_str!` on the fixtures (path relative to guard.rs: `../../../../tasks/T03-reference/fixtures/...`;
check the depth). For each of m1 (m1_model_output.md + m1_transcript.txt), m2, and m1fake (m1_fake_output.md +
m1_transcript.txt): assert the (section, reason) pairs of `flagged` equal `*_expected.json` in order, `fixes` equal
exactly, `not_found` equal exactly (parse the JSON with serde_json, already a dependency). Plus unit tests for
`norm` on: "Wednesday the tenth" → "wednesday the 10", "two hundred" → "200", "K18,500" → "18500",
"two and a half percent" → "2.5 percent", "twenty-one thousand" → "21000", "the twenty first of Dec" →
"the 21 of december". If your port disagrees with an expected file, the Python reference is right: fix the port.
Do not edit the fixtures.

## 6. CI
In `.github/workflows/build-macos.yml`, add a step right before "Build Tauri app (unsigned)":
`cargo test --lib summary::guard` with `working-directory: frontend/src-tauri` (match how other steps set it).
Same step condition style as the surrounding steps, runs for both signed and unsigned builds.

## Rules
- You cannot compile or run cargo locally (no Rust toolchain; don't install one). CI will compile and run the
  tests. Be meticulous: borrow checker, lifetimes, `&str` vs `String`, regex escaping, UTF-8 slicing (never slice
  strings by byte index unless at a char boundary).
- You may run `python3 -I tasks/T03-reference/guarded.py ... --offline ...` to see reference outputs.
- Minimal changes outside the files named here. Commit when done with message "Guarded meeting notes: template,
  accuracy rules, transcript checks" and trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
  Do not push.

## Deliverable (reply under 400 words)
Files changed; anything in guarded.py you could not port 1:1 and why; risky compile spots.
