# T02: Bring in upstream echo cancellation (PR #853, includes #852) on top of T01

Repo ~/Developer/meetily, branch `me-vs-others` (has T01: separate VAD per source, "Me"/"Others" labels).
Why: without headphones the built-in mic hears the far end through the speakers, so remote speech is transcribed
twice (as "Others" and again as "Me"). Upstream PR #853 (sscarduzio, MIT) removes the speaker echo from the mic on
macOS with DTLN-aec ONNX models (no new crates; uses existing `ort`, `ndarray`, `realfft`). It contains PR #852
(mix only when both mic and system have a full, aligned window).

The PR is fetched locally as branch `pr853`. Its 5 commits on top of merge base 24f45338, in order:
d6d40099 (#852 aligned windows), aca4aa42, 4b9696b1, cd257443, 658c2430.

## Procedure
1. `git checkout me-vs-others`, then `git cherry-pick` those 5 commits in order (full SHAs via `git rev-parse`).
2. Resolve conflicts (known: `CLAUDE.md`, `frontend/src-tauri/src/audio/pipeline.rs`). For each conflicted commit:
   resolve, `git add`, `git cherry-pick --continue --no-edit`. Keep each upstream commit as its own commit.
3. After all 5, make one extra commit of your own only if needed to finish the integration (message:
   "Integrate echo cancellation with per-source VAD").

## Required end state of `audio/pipeline.rs` (AudioPipeline)
- PR behaviour kept: aligned mic/system windows (#852); on macOS `MicEchoCanceller` processes each aligned window
  with the system window as reference BEFORE mixing; EBU R128 mic normalisation moved after the canceller as the
  PR does; the 750 ms output delay and the flush/drain at stop as the PR does; `MEETILY_AEC=off` disables it.
- T01 behaviour kept: after echo cancellation, `mic_vad` runs on the CLEANED mic window and `sys_vad` on the
  system window; segments go through `dispatch_segments(segments, DeviceType::Microphone | DeviceType::System)`;
  both VADs are flushed at stop, AFTER the canceller's drained tail has been fed through them.
- The recording WAV gets the mix of the cleaned mic + system (as the PR does).
- Both VADs must receive exactly the same number of samples per window, in the same order, so their
  session-absolute timestamps stay aligned. Check this holds through the canceller's 750 ms delay and drain.
- If `MicEchoCanceller::new` fails (e.g. ONNX Runtime not initialised), log a warning and continue WITHOUT echo
  cancellation. Recording must never fail because of the canceller. Check what the PR does and fix it if it
  doesn't do this.
- Non-macOS paths: unchanged behaviour apart from what the PR itself changes.

## Checks you must do (you cannot compile)
- The PR was written against upstream `devtest`; our base is `main` (65 commits apart). For EVERY function, type,
  constant, field and module the PR's code uses (`grep` them), confirm it exists on our branch with a compatible
  signature. List any mismatch and how you fixed it.
- `audio/mod.rs` declares the new modules (`echo_cancellation`, `neural_echo`); `include_bytes!` paths to
  `frontend/src-tauri/resources/dtln-aec/model_128_{1,2}.onnx` resolve from the file's location.
- Re-read every function in pipeline.rs that you touched; check borrows (`&mut self`), moved values, imports,
  `#[cfg(target_os = "macos")]` blocks compile on both macOS and non-macOS.
- Do not run the PR's tests or any build command; no toolchain is installed. Do not install anything.

## Rules
- Work only in ~/Developer/meetily. git commands are allowed (checkout, cherry-pick, add, commit, diff, log,
  status, show). No push. Do not run any script from the repo.
- Commits you author: append the trailer line `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
  Cherry-picked commits keep their upstream author.
- Minimal changes beyond the PR; don't touch the updater, licensing, or T01's frontend/database changes.

## Deliverable (reply, under 500 words)
1. `git log --oneline -8`.
2. How each conflict was resolved (file + one line each).
3. The final per-window flow in pipeline.rs (canceller -> normalise -> mix -> VADs -> WAV), with line numbers.
4. Symbol mismatches found vs devtest and fixes.
5. Anything you are unsure compiles.
