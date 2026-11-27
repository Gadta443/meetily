# T01: Label transcript lines "Me" (mic) vs "Others" (system audio)

Repo: ~/Developer/meetily (fork of Zackriya-Solutions/meetily @ 2166bc6), branch `me-vs-others`.
App code: `frontend/` (Next.js) and `frontend/src-tauri/` (Rust, Tauri 2).

## Goal
Meetily captures the microphone and system audio as separate streams but mixes them before speech detection,
so every transcript line loses its source. Keep the sources apart for speech detection + transcription, tag every
transcript segment with `speaker = "mic"` or `"system"`, store it, show it as "Me" / "Others", and give the
summary LLM speaker-prefixed lines. Nothing else changes: the recording WAV stays mixed, engines unchanged.

## Required changes

### 1. `frontend/src-tauri/src/audio/pipeline.rs` (AudioPipeline, around lines 1000-1210)
- Replace the single `vad_processor` field with two: `mic_vad` and `sys_vad`, both
  `ContinuousVadProcessor::new(sample_rate, VAD_REDEMPTION_TIME_MS)?` (same args as today).
- `emit_mixed_window(mic_window, sys_window, timestamp)`:
  - keep `self.mixer.mix_window(...)` and send the MIXED audio to `recording_sender_for_mixed` exactly as today;
  - instead of running VAD on the mix, run `mic_vad.process_audio(mic_window)` and `sys_vad.process_audio(sys_window)`;
  - each resulting segment becomes an `AudioChunk` with `device_type: DeviceType::Microphone` for mic segments and
    `DeviceType::System` for system segments (check the exact variant name in `audio/recording_state.rs`).
    Keep the existing `>= 800` samples filter, stats and `chunk_id_counter` logic for both.
- `flush_remaining_audio`: flush BOTH processors, same tagging.
- Factor the duplicated "segments -> AudioChunk -> send" code into one private helper
  `fn dispatch_segments(&mut self, segments: Vec<SpeechSegment>, device_type: DeviceType)` used by both paths.
- Do not touch the Linux `extract_aligned` / ring buffer code, the mixer, or the flush-signal chunks in
  AudioPipelineManager.

### 2. `frontend/src-tauri/src/audio/transcription/worker.rs`
- `source` in `TranscriptUpdate` (around line 275) must be `"mic"` for `DeviceType::Microphone` and `"system"` for
  `DeviceType::System`. `chunk` is moved into `transcribe_chunk_with_provider`, so read `chunk.device_type` into a
  local before that call (next to `chunk_timestamp`).
- Search the repo for any other place that emits `transcript-update` from live recording (ignore
  `lib_old_complex.rs`, which is dead code) and apply the same rule.

### 3. Carry `speaker` through to storage
Trace the full path yourself from the `transcript-update` event to the SQLite `transcripts` table and to every
place transcripts are loaded back (Rust and TypeScript). Known stops:
- `audio/recording_commands.rs` (~lines 601 and 815): listeners build `recording_saver::TranscriptSegment`.
- `audio/recording_saver.rs:16` `TranscriptSegment` (written to a JSON file in the meeting folder).
- `frontend/src/services/transcriptService.ts`, `frontend/src/types/index.ts` (`TranscriptUpdate`, `Transcript`).
- `api/api.rs:181` `TranscriptSegment`, the save command near `api.rs:985`, and
  `database/repositories/transcript.rs` (INSERT at ~line 50 and any SELECTs that load transcripts).
Rules:
- Add an optional field `speaker` (Rust: `Option<String>` with `#[serde(default, skip_serializing_if =
  "Option::is_none")]`; TS: `speaker?: string`) to every segment struct/interface on that path, so old saved
  meetings and old JSON files still load.
- Map `TranscriptUpdate.source` -> `speaker` only when source is `"mic"` or `"system"`; anything else -> None.
- The DB column ALREADY EXISTS: `migrations/20251110000001_add_speaker_field.sql` (`speaker TEXT`). Do NOT add a
  migration. Add `speaker` to the INSERT(s) and the SELECT(s) that return segments to the frontend.
- `audio/retranscription.rs:445` re-transcribes the mixed WAV, so it cannot know the speaker: leave it writing
  no speaker (NULL). Do not change its logic.

### 4. Show it in the UI
- Wherever transcript segments are rendered (live recording view and the saved meeting view; find the components),
  show a small label before the text: "Me" for `mic`, "Others" for `system`, nothing when `speaker` is missing.
  Reuse existing styling classes (Tailwind) used for the timestamp; keep it subtle. No new dependencies.

### 5. Give the summary speaker-prefixed text
- Find where the transcript text sent to summary generation is assembled (frontend and/or
  `src-tauri/src/summary/`). When a segment has a speaker, its line becomes `Me: <text>` or `Others: <text>`;
  without a speaker, unchanged.
- In the summary system prompt(s) (`src-tauri/src/summary/`), add ONE sentence: lines may be prefixed "Me:"
  (the user who recorded the meeting) or "Others:" (all remote participants combined); use this to attribute
  action items, and treat "Others" as unknown individual people.
- If copy/export of the transcript (e.g. copy-to-clipboard or markdown export) builds text from segments, apply
  the same prefix there.

## Rules
- Minimal diff: do not reformat, rename or reorganise code you are not changing. No new crates or npm packages.
- No `unwrap()` on new code paths that can fail at runtime; follow the surrounding error-handling style.
- Keep the mixed WAV recording identical.
- You cannot compile (no Rust toolchain on this machine) and cannot run npm. Be extra careful with types,
  borrows (`&mut self` while iterating), moved values, and imports (`SpeechSegment`, `DeviceType`).
- Do not touch `lib_old_complex.rs`, `recording_saver_old.rs`, licensing code, or the updater.

## Deliverable
Edit the files in place on branch `me-vs-others`. Do NOT commit. Reply with:
1. the list of files changed with one line each on what changed;
2. the full transcript-update -> DB -> UI -> summary path you traced (file:line per hop);
3. anything ambiguous or any place you were unsure the code compiles.
