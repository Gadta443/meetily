# T04: Silently auto-record Zoom / Teams / Slack huddle / Google Meet calls

Repo ~/Developer/meetily (fork of Meetily, Tauri 2: Rust in `frontend/src-tauri/src`, Next.js in `frontend/src`).
Work on branch `t04-auto-record` in the worktree you were given. macOS only (Apple Silicon, macOS 26); keep
other platforms compiling (`#[cfg(target_os = "macos")]`, no-op elsewhere).

## Behaviour (decided by the user; do not add prompts or notifications)
- When a call app starts using the microphone, start a normal Meetily recording automatically and silently,
  exactly as if the user pressed Record (same code path: transcription, Me/Others, echo cancellation, saving).
- When that app stops using the microphone, stop the recording, save the meeting exactly as the Stop button
  does, and then generate the summary automatically with the default template and the configured provider.
- No notification, sound, or window popping up. The tray icon may show recording state as it already does.
- Never auto-stop a recording the user started manually. If a manual recording is running, ignore detection.
- Never start a second recording while one is running.

## Detection (Rust, new module `src/meeting_detector.rs`, started at app setup on macOS)
- Poll every 2 s. Use Core Audio process objects via the `cidre` crate already in Cargo.toml
  (`cidre::core_audio`, macOS 14.2+ process object list; per process: PID, bundle ID, "is running input").
  Find the cidre API names at rev `a9587fa` on GitHub (https://github.com/yury/cidre) — read its source with
  `gh api` or the web; do not guess. Exclude Meetily's own PID.
- A process "is in a call" when it is running input AND its bundle ID matches:
  - Zoom: starts with `us.zoom.`
  - Teams: starts with `com.microsoft.teams` (covers `com.microsoft.teams2` and helpers)
  - Slack huddles: starts with `com.tinyspeck.slackmacgap`
  - Google Meet in a browser: bundle ID starts with one of `com.google.Chrome`, `com.apple.WebKit`,
    `com.apple.Safari`, `company.thebrowser.Browser` (Arc), `com.microsoft.edgemac`, `com.brave.Browser`
    (helpers have suffixes like `.helper`), AND a Meet tab is open: run `osascript` to read tab URLs
    (Chrome-family: `tell application id "<app bundle id>" to get URL of every tab of every window`; Safari:
    `tell application "Safari" to get URL of every tab of every window`) and look for
    `meet.google.com/` followed by a meeting code `[a-z]{3}-[a-z]{4}-[a-z]{3}`. Map helper bundle IDs to the
    parent app (Chrome helper -> `com.google.Chrome`; `com.apple.WebKit.*` -> Safari). Cache the Meet check for
    10 s. If osascript fails (Automation permission denied or app not scriptable), treat it as "not a Meet call"
    and log once at warn level. Firefox is out of scope.
- Start condition: a matching app is in a call for 2 consecutive polls (≥ 4 s).
- Stop condition: no matching app has been in a call for 20 consecutive seconds (handles brief mic releases when
  switching devices). Only stop recordings that the detector started.
- Meeting name: `"<App> call <d Mon HH:MM>"`, e.g. `Zoom call 27 Nov 14:05`, local time.
- Log transitions at info level (app name + start/stop only; never URLs or titles).

## Wiring
- Trace how the Record and Stop buttons work end to end (frontend contexts/hooks such as RecordingContext,
  useRecordingStop, TranscriptContext, RecordingPostProcessingProvider, and the Rust commands they call) and
  reuse that flow. The recording flow is frontend-driven, so the detector should emit Tauri events
  (`auto-record-start` with {app, meetingName}, `auto-record-stop`) and a frontend listener (mounted at app root,
  always alive even if no page is focused) should call the same functions the buttons call. After the meeting is
  saved, trigger summary generation the same way the meeting-details "Generate summary" action does, using the
  default template (`standard_meeting`).
- The app window may be hidden/closed: make closing the main window hide it instead of quitting (if it doesn't
  already), so the webview and listeners keep running. Quitting from the tray menu must still quit.
- Settings: `auto_record.json` in the app data dir: `{"enabled": true, "apps": {"zoom": true, "teams": true,
  "slack": true, "meet": true}}`, created with these defaults if missing. Add one toggle "Auto-record calls" in the
  existing settings UI (reuse existing components/styles). The detector re-reads the file each poll (cheap) or
  listens to a settings-changed event.

## Tests
- Unit-test the pure logic in Rust with `#[cfg(test)]`: bundle-ID matching (incl. helper suffixes and
  non-matches like `com.apple.FaceTime`), Meet URL detection, the debounce state machine (start after 2 polls, stop
  after 20 s gone, manual recordings never auto-stopped, no double start). Make the state machine a pure struct
  that takes observations + timestamps so it is testable without Core Audio.
- Add `meeting_detector` to the CI test step in `.github/workflows/build-macos.yml` ("Test transcript guard"
  step): run `cargo test --lib summary::guard meeting_detector` style — check cargo's filter syntax; cargo test
  takes one filter, so use two commands.

## Rules
- No Rust toolchain locally; don't install anything; don't run cargo/npm. CI compiles. Be meticulous with types,
  `Send`/`'static` bounds for spawned tasks, and cidre's API (verify against its source).
- Minimal changes elsewhere; no new crates or npm packages.
- Commit on your branch with message "Auto-record calls (Zoom/Teams/Slack/Meet)" and trailer
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Do not push.

## Deliverable (reply under 450 words)
Files changed; the record/stop/summary path you traced (file:line); cidre API used (with source links);
anything uncertain or untestable; risky compile spots.
