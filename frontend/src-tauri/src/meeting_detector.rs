//! Silent auto-recording of calls (Zoom / Teams / Slack huddles / Google Meet).
//!
//! The detector polls Core Audio process objects every 2 s (macOS only) and
//! emits Tauri events (`auto-record-start`, `auto-record-stop`). The frontend
//! (`useAutoRecord`) drives the real recording flow, exactly like the Record
//! and Stop buttons.
//!
//! The decision logic (bundle-ID matching, Meet URL detection and the debounce
//! state machine) is pure and unit-tested; only `list_input_bundle_ids`,
//! `query_tab_urls` and `start` touch the OS.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};

const SETTINGS_FILE: &str = "auto_record.json";

/// How often Core Audio is polled.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Consecutive in-call polls required before recording starts (>= 4 s).
pub const START_POLLS: u32 = 2;
/// A call must be gone this long before the auto-started recording stops.
pub const STOP_AFTER: Duration = Duration::from_secs(20);
/// How long the frontend may take to actually begin recording after a start
/// event (model check + device start) before the detector gives up on it.
pub const START_GRACE: Duration = Duration::from_secs(150);
/// Meet tab checks (osascript) are cached for this long.
#[cfg(target_os = "macos")]
const MEET_CACHE_TTL: Duration = Duration::from_secs(10);
#[cfg(target_os = "macos")]
const OSASCRIPT_TIMEOUT: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppToggles {
    pub zoom: bool,
    pub teams: bool,
    pub slack: bool,
    pub meet: bool,
}

impl Default for AppToggles {
    fn default() -> Self {
        Self {
            zoom: true,
            teams: true,
            slack: true,
            meet: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoRecordSettings {
    pub enabled: bool,
    pub apps: AppToggles,
}

impl Default for AutoRecordSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            apps: AppToggles::default(),
        }
    }
}

impl AutoRecordSettings {
    pub fn allows(&self, app: CallApp) -> bool {
        match app {
            CallApp::Zoom => self.apps.zoom,
            CallApp::Teams => self.apps.teams,
            CallApp::Slack => self.apps.slack,
            CallApp::Meet => self.apps.meet,
        }
    }
}

fn settings_path(dir: &Path) -> PathBuf {
    dir.join(SETTINGS_FILE)
}

pub fn save_settings(dir: &Path, settings: &AutoRecordSettings) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Failed to create settings dir: {}", e))?;
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize auto-record settings: {}", e))?;
    std::fs::write(settings_path(dir), json)
        .map_err(|e| format!("Failed to write auto-record settings: {}", e))
}

/// Reads `auto_record.json`, creating it with defaults when missing. A corrupt
/// file falls back to defaults without being overwritten.
pub fn load_settings(dir: &Path) -> AutoRecordSettings {
    match std::fs::read_to_string(settings_path(dir)) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let defaults = AutoRecordSettings::default();
            if let Err(err) = save_settings(dir, &defaults) {
                log::warn!("Auto-record: could not create default settings: {}", err);
            }
            defaults
        }
        Err(_) => AutoRecordSettings::default(),
    }
}

fn settings_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("Failed to resolve app data dir: {}", e))
}

#[tauri::command]
pub async fn get_auto_record_settings<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AutoRecordSettings, String> {
    Ok(load_settings(&settings_dir(&app)?))
}

#[tauri::command]
pub async fn set_auto_record_enabled<R: Runtime>(
    app: AppHandle<R>,
    enabled: bool,
) -> Result<AutoRecordSettings, String> {
    let dir = settings_dir(&app)?;
    let mut settings = load_settings(&dir);
    settings.enabled = enabled;
    save_settings(&dir, &settings)?;
    Ok(settings)
}

// ---------------------------------------------------------------------------
// Bundle-ID matching and Meet URL detection (pure)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallApp {
    Zoom,
    Teams,
    Slack,
    Meet,
}

impl CallApp {
    pub fn display_name(self) -> &'static str {
        match self {
            CallApp::Zoom => "Zoom",
            CallApp::Teams => "Teams",
            CallApp::Slack => "Slack",
            CallApp::Meet => "Meet",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Browser {
    Chrome,
    Safari,
    Arc,
    Edge,
    Brave,
}

impl Browser {
    /// AppleScript that lists every tab URL of every window.
    fn tab_urls_script(self) -> String {
        let bundle_id = match self {
            // Safari is addressed by name; WebKit helpers map to it.
            Browser::Safari => {
                return "tell application \"Safari\" to get URL of every tab of every window"
                    .to_string()
            }
            Browser::Chrome => "com.google.Chrome",
            Browser::Arc => "company.thebrowser.Browser",
            Browser::Edge => "com.microsoft.edgemac",
            Browser::Brave => "com.brave.Browser",
        };
        format!(
            "tell application id \"{}\" to get URL of every tab of every window",
            bundle_id
        )
    }

    fn display_name(self) -> &'static str {
        match self {
            Browser::Chrome => "Chrome",
            Browser::Safari => "Safari",
            Browser::Arc => "Arc",
            Browser::Edge => "Edge",
            Browser::Brave => "Brave",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Candidate {
    /// A dedicated call app that is capturing the microphone.
    App(CallApp),
    /// A browser (or browser helper) capturing the microphone; only counts as
    /// a call if a Meet tab is open.
    Browser(Browser),
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    let (s, p) = (s.as_bytes(), prefix.as_bytes());
    s.len() >= p.len() && s[..p.len()].eq_ignore_ascii_case(p)
}

/// Maps a Core Audio process bundle ID (including helper suffixes) to a call
/// candidate. Returns `None` for everything else (e.g. `com.apple.FaceTime`).
pub fn classify_bundle_id(bundle_id: &str) -> Option<Candidate> {
    if starts_with_ci(bundle_id, "us.zoom.") {
        return Some(Candidate::App(CallApp::Zoom));
    }
    if starts_with_ci(bundle_id, "com.microsoft.teams") {
        return Some(Candidate::App(CallApp::Teams));
    }
    if starts_with_ci(bundle_id, "com.tinyspeck.slackmacgap") {
        return Some(Candidate::App(CallApp::Slack));
    }
    if starts_with_ci(bundle_id, "com.google.Chrome") {
        return Some(Candidate::Browser(Browser::Chrome));
    }
    if starts_with_ci(bundle_id, "com.apple.WebKit") || starts_with_ci(bundle_id, "com.apple.Safari")
    {
        return Some(Candidate::Browser(Browser::Safari));
    }
    if starts_with_ci(bundle_id, "company.thebrowser.Browser") {
        return Some(Candidate::Browser(Browser::Arc));
    }
    if starts_with_ci(bundle_id, "com.microsoft.edgemac") {
        return Some(Candidate::Browser(Browser::Edge));
    }
    if starts_with_ci(bundle_id, "com.brave.Browser") {
        return Some(Candidate::Browser(Browser::Brave));
    }
    None
}

/// `abc-defg-hij` followed by end-of-text or a non-alphanumeric character.
fn is_meeting_code(b: &[u8]) -> bool {
    if b.len() < 12 {
        return false;
    }
    let letters = |range: std::ops::Range<usize>| b[range].iter().all(|c| c.is_ascii_lowercase());
    letters(0..3)
        && b[3] == b'-'
        && letters(4..8)
        && b[8] == b'-'
        && letters(9..12)
        && (b.len() == 12 || !b[12].is_ascii_alphanumeric())
}

/// True when the text (osascript tab-URL output) contains a Meet meeting URL.
pub fn contains_meet_url(text: &str) -> bool {
    const MARK: &str = "meet.google.com/";
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(MARK) {
        let start = from + pos + MARK.len();
        if is_meeting_code(&bytes[start..]) {
            return true;
        }
        from = start;
    }
    false
}

/// `"<App> call <d Mon HH:MM>"`, e.g. `Zoom call 27 Nov 14:05` (local time).
pub fn format_meeting_name(app: &str, local_time: &chrono::NaiveDateTime) -> String {
    format!("{} call {}", app, local_time.format("%-d %b %H:%M"))
}

// ---------------------------------------------------------------------------
// Debounce state machine (pure)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start(CallApp),
    Stop,
}

/// Turns per-poll observations into start/stop actions.
///
/// `now` is any monotonic offset (e.g. time since the detector started).
#[derive(Debug, Default)]
pub struct CallStateMachine {
    /// Consecutive polls with a call in progress.
    consecutive: u32,
    /// Last time a call was observed.
    last_in_call: Option<Duration>,
    /// We emitted a start and have not yet stopped / lost the recording.
    owned: bool,
    owned_since: Duration,
    owned_seen_recording: bool,
    /// We emitted a stop and the recording is still winding down.
    stopping: bool,
    /// A recording ended (or a manual one is running) during the current call:
    /// do not start again until that call is over.
    suppressed: bool,
    prev_recording: bool,
}

impl CallStateMachine {
    pub fn observe(
        &mut self,
        now: Duration,
        in_call: Option<CallApp>,
        recording: bool,
    ) -> Option<Action> {
        let was_stopping = self.stopping;
        if !recording {
            self.stopping = false;
        }
        let recording_ended = self.prev_recording && !recording;
        self.prev_recording = recording;

        match in_call {
            Some(_) => {
                self.consecutive = self.consecutive.saturating_add(1);
                self.last_in_call = Some(now);
            }
            None => self.consecutive = 0,
        }
        let call_gone = in_call.is_none()
            && self
                .last_in_call
                .map_or(true, |t| now.saturating_sub(t) >= STOP_AFTER);

        if self.owned {
            if recording {
                self.owned_seen_recording = true;
            } else if self.owned_seen_recording || now.saturating_sub(self.owned_since) > START_GRACE
            {
                // The recording ended without us (user pressed Stop) or the
                // frontend never managed to start it. Let go of it.
                self.owned = false;
                if in_call.is_some() {
                    self.suppressed = true;
                }
            }
        }

        if self.owned {
            if recording && call_gone {
                self.owned = false;
                self.stopping = true;
                return Some(Action::Stop);
            }
            return None;
        }

        // Not ours: a manual recording, or one that is winding down.
        if recording {
            if !self.stopping && in_call.is_some() {
                self.suppressed = true;
            }
            return None;
        }
        if recording_ended && !was_stopping && in_call.is_some() {
            self.suppressed = true;
        }
        if call_gone {
            self.suppressed = false;
        }
        if self.suppressed {
            return None;
        }

        if self.consecutive >= START_POLLS {
            if let Some(app) = in_call {
                self.owned = true;
                self.owned_since = now;
                self.owned_seen_recording = false;
                self.consecutive = 0;
                return Some(Action::Start(app));
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// macOS detection loop
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use cidre::core_audio as ca;
    use std::collections::HashMap;
    use std::process::Stdio;
    use std::time::Instant;
    use tauri::Emitter;

    #[derive(Debug, Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct AutoRecordStart {
        app: String,
        meeting_name: String,
    }

    /// Bundle IDs of every process (except `own_pid`) currently capturing audio input.
    fn list_input_bundle_ids(own_pid: u32) -> Vec<String> {
        let processes = match ca::System::processes() {
            Ok(processes) => processes,
            Err(_) => return Vec::new(),
        };
        let mut bundle_ids = Vec::new();
        for process in processes {
            if !process.is_running_input().unwrap_or(false) {
                continue;
            }
            if let Ok(pid) = process.pid() {
                if pid >= 0 && pid as u32 == own_pid {
                    continue;
                }
            }
            if let Ok(bundle_id) = process.bundle_id() {
                bundle_ids.push(bundle_id.to_string());
            }
        }
        bundle_ids
    }

    /// Tab URLs of every window of `browser`, or `None` when osascript fails
    /// (Automation permission denied, app not scriptable, timeout).
    async fn query_tab_urls(browser: Browser) -> Option<String> {
        let mut cmd = tokio::process::Command::new("osascript");
        cmd.arg("-e")
            .arg(browser.tab_urls_script())
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = tokio::time::timeout(OSASCRIPT_TIMEOUT, cmd.output())
            .await
            .ok()?
            .ok()?;
        if !output.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    #[derive(Default)]
    struct MeetCache {
        entries: HashMap<Browser, (Instant, bool)>,
        warned: bool,
    }

    impl MeetCache {
        async fn has_meet_tab(&mut self, browser: Browser) -> bool {
            if let Some((checked_at, value)) = self.entries.get(&browser) {
                if checked_at.elapsed() < MEET_CACHE_TTL {
                    return *value;
                }
            }
            let value = match query_tab_urls(browser).await {
                Some(text) => contains_meet_url(&text),
                None => {
                    if !self.warned {
                        self.warned = true;
                        log::warn!(
                            "Auto-record: could not read {} tabs (Automation permission denied or app not scriptable); treating as not a Meet call",
                            browser.display_name()
                        );
                    }
                    false
                }
            };
            self.entries.insert(browser, (Instant::now(), value));
            value
        }
    }

    async fn detect_call(
        settings: &AutoRecordSettings,
        own_pid: u32,
        cache: &mut MeetCache,
    ) -> Option<CallApp> {
        let bundle_ids =
            match tokio::task::spawn_blocking(move || list_input_bundle_ids(own_pid)).await {
                Ok(ids) => ids,
                Err(e) => {
                    log::debug!("Auto-record: process scan failed: {}", e);
                    return None;
                }
            };

        let mut direct: Option<CallApp> = None;
        let mut browsers: Vec<Browser> = Vec::new();
        for bundle_id in &bundle_ids {
            match classify_bundle_id(bundle_id) {
                Some(Candidate::App(app)) => {
                    if settings.allows(app) && direct.is_none() {
                        direct = Some(app);
                    }
                }
                Some(Candidate::Browser(browser)) => {
                    if !browsers.contains(&browser) {
                        browsers.push(browser);
                    }
                }
                None => {}
            }
        }
        if direct.is_some() {
            return direct;
        }
        if settings.allows(CallApp::Meet) {
            for browser in browsers {
                if cache.has_meet_tab(browser).await {
                    return Some(CallApp::Meet);
                }
            }
        }
        None
    }

    async fn run<R: Runtime>(app: AppHandle<R>) {
        let own_pid = std::process::id();
        let started = Instant::now();
        let mut machine = CallStateMachine::default();
        let mut cache = MeetCache::default();
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        log::info!("Auto-record: call detector started");

        loop {
            interval.tick().await;

            let settings = match settings_dir(&app) {
                Ok(dir) => load_settings(&dir),
                Err(_) => AutoRecordSettings::default(),
            };
            let in_call = if settings.enabled {
                detect_call(&settings, own_pid, &mut cache).await
            } else {
                None
            };
            let recording = crate::audio::recording_commands::is_recording().await;

            match machine.observe(started.elapsed(), in_call, recording) {
                Some(Action::Start(call_app)) => {
                    let name = call_app.display_name();
                    log::info!("Auto-record: {} call started, starting recording", name);
                    let payload = AutoRecordStart {
                        app: name.to_string(),
                        meeting_name: format_meeting_name(
                            name,
                            &chrono::Local::now().naive_local(),
                        ),
                    };
                    if let Err(e) = app.emit("auto-record-start", payload) {
                        log::error!("Auto-record: failed to emit start event: {}", e);
                    }
                }
                Some(Action::Stop) => {
                    log::info!("Auto-record: call ended, stopping recording");
                    if let Err(e) = app.emit("auto-record-stop", ()) {
                        log::error!("Auto-record: failed to emit stop event: {}", e);
                    }
                }
                None => {}
            }
        }
    }

    pub fn start<R: Runtime>(app: AppHandle<R>) {
        tauri::async_runtime::spawn(async move {
            run(app).await;
        });
    }
}

/// Starts the call detector (macOS); no-op elsewhere.
pub fn start<R: Runtime>(app: AppHandle<R>) {
    #[cfg(target_os = "macos")]
    mac::start(app);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn classifies_call_apps_and_helpers() {
        assert_eq!(classify_bundle_id("us.zoom.xos"), Some(Candidate::App(CallApp::Zoom)));
        assert_eq!(
            classify_bundle_id("us.zoom.xos.helper"),
            Some(Candidate::App(CallApp::Zoom))
        );
        assert_eq!(
            classify_bundle_id("com.microsoft.teams2"),
            Some(Candidate::App(CallApp::Teams))
        );
        assert_eq!(
            classify_bundle_id("com.microsoft.teams2.modulehost"),
            Some(Candidate::App(CallApp::Teams))
        );
        assert_eq!(
            classify_bundle_id("com.tinyspeck.slackmacgap.helper"),
            Some(Candidate::App(CallApp::Slack))
        );
    }

    #[test]
    fn classifies_browsers_and_helpers() {
        assert_eq!(
            classify_bundle_id("com.google.Chrome"),
            Some(Candidate::Browser(Browser::Chrome))
        );
        assert_eq!(
            classify_bundle_id("com.google.Chrome.helper"),
            Some(Candidate::Browser(Browser::Chrome))
        );
        assert_eq!(
            classify_bundle_id("com.apple.WebKit.WebContent"),
            Some(Candidate::Browser(Browser::Safari))
        );
        assert_eq!(
            classify_bundle_id("com.apple.Safari"),
            Some(Candidate::Browser(Browser::Safari))
        );
        assert_eq!(
            classify_bundle_id("company.thebrowser.Browser.helper"),
            Some(Candidate::Browser(Browser::Arc))
        );
        assert_eq!(
            classify_bundle_id("com.microsoft.edgemac.helper"),
            Some(Candidate::Browser(Browser::Edge))
        );
        assert_eq!(
            classify_bundle_id("com.brave.Browser.helper"),
            Some(Candidate::Browser(Browser::Brave))
        );
    }

    #[test]
    fn rejects_non_matching_bundle_ids() {
        assert_eq!(classify_bundle_id("com.apple.FaceTime"), None);
        assert_eq!(classify_bundle_id("com.apple.VoiceMemos"), None);
        assert_eq!(classify_bundle_id("org.mozilla.firefox"), None);
        assert_eq!(classify_bundle_id("us.zoom"), None);
        assert_eq!(classify_bundle_id("com.microsoft.Word"), None);
        assert_eq!(classify_bundle_id(""), None);
        assert_eq!(classify_bundle_id("é"), None);
    }

    #[test]
    fn detects_meet_urls() {
        assert!(contains_meet_url("https://meet.google.com/abc-defg-hij"));
        assert!(contains_meet_url(
            "https://example.com, https://meet.google.com/abc-defg-hij?authuser=0, https://x.org"
        ));
        assert!(contains_meet_url("https://MEET.google.com/abc-defg-hij"));
        // first mention is not a meeting, second is
        assert!(contains_meet_url(
            "https://meet.google.com/landing, https://meet.google.com/abc-defg-hij"
        ));
    }

    #[test]
    fn rejects_non_meeting_meet_urls() {
        assert!(!contains_meet_url(""));
        assert!(!contains_meet_url("https://meet.google.com/"));
        assert!(!contains_meet_url("https://meet.google.com/landing"));
        assert!(!contains_meet_url("https://meet.google.com/abc-defg-hi"));
        assert!(!contains_meet_url("https://meet.google.com/abc-defg-hijk"));
        assert!(!contains_meet_url("https://meet.google.com/ab1-defg-hij"));
        assert!(!contains_meet_url("https://google.com/abc-defg-hij"));
        assert!(!contains_meet_url("https://meet.google.com/é"));
    }

    #[test]
    fn meeting_name_format() {
        let when = chrono::NaiveDate::from_ymd_opt(2026, 11, 27)
            .unwrap()
            .and_hms_opt(14, 5, 0)
            .unwrap();
        assert_eq!(format_meeting_name("Zoom", &when), "Zoom call 27 Nov 14:05");
        let early = chrono::NaiveDate::from_ymd_opt(2026, 3, 4)
            .unwrap()
            .and_hms_opt(9, 7, 0)
            .unwrap();
        assert_eq!(format_meeting_name("Meet", &early), "Meet call 4 Mar 09:07");
    }

    #[test]
    fn settings_defaults_and_partial_json() {
        let d = AutoRecordSettings::default();
        assert!(d.enabled && d.apps.zoom && d.apps.teams && d.apps.slack && d.apps.meet);
        let partial: AutoRecordSettings =
            serde_json::from_str(r#"{"enabled": false, "apps": {"zoom": false}}"#).unwrap();
        assert!(!partial.enabled && !partial.apps.zoom && partial.apps.teams && partial.apps.meet);
        let empty: AutoRecordSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, d);
        assert!(!partial.allows(CallApp::Zoom));
        assert!(partial.allows(CallApp::Slack));
    }

    #[test]
    fn starts_after_two_consecutive_polls() {
        let mut m = CallStateMachine::default();
        assert_eq!(m.observe(secs(0), Some(CallApp::Zoom), false), None);
        assert_eq!(
            m.observe(secs(2), Some(CallApp::Zoom), false),
            Some(Action::Start(CallApp::Zoom))
        );
    }

    #[test]
    fn single_poll_blip_does_not_start() {
        let mut m = CallStateMachine::default();
        assert_eq!(m.observe(secs(0), Some(CallApp::Teams), false), None);
        assert_eq!(m.observe(secs(2), None, false), None);
        assert_eq!(m.observe(secs(4), Some(CallApp::Teams), false), None);
        assert_eq!(m.observe(secs(6), None, false), None);
    }

    #[test]
    fn no_double_start_while_pending_or_recording() {
        let mut m = CallStateMachine::default();
        m.observe(secs(0), Some(CallApp::Zoom), false);
        assert!(m.observe(secs(2), Some(CallApp::Zoom), false).is_some());
        // frontend still starting: backend not recording yet
        assert_eq!(m.observe(secs(4), Some(CallApp::Zoom), false), None);
        assert_eq!(m.observe(secs(6), Some(CallApp::Zoom), false), None);
        // now recording
        for t in (8..40).step_by(2) {
            assert_eq!(m.observe(secs(t), Some(CallApp::Zoom), true), None);
        }
    }

    #[test]
    fn stops_after_twenty_seconds_without_call() {
        let mut m = CallStateMachine::default();
        m.observe(secs(0), Some(CallApp::Zoom), false);
        m.observe(secs(2), Some(CallApp::Zoom), false);
        m.observe(secs(4), Some(CallApp::Zoom), true);
        assert_eq!(m.observe(secs(6), Some(CallApp::Zoom), true), None);
        // call last seen at t=6
        for t in (8..26).step_by(2) {
            assert_eq!(m.observe(secs(t), None, true), None, "t={}", t);
        }
        assert_eq!(m.observe(secs(26), None, true), Some(Action::Stop));
        // stop is emitted once
        assert_eq!(m.observe(secs(28), None, true), None);
    }

    #[test]
    fn brief_mic_release_does_not_stop() {
        let mut m = CallStateMachine::default();
        m.observe(secs(0), Some(CallApp::Teams), false);
        m.observe(secs(2), Some(CallApp::Teams), false);
        m.observe(secs(4), Some(CallApp::Teams), true);
        assert_eq!(m.observe(secs(6), None, true), None);
        assert_eq!(m.observe(secs(8), None, true), None);
        assert_eq!(m.observe(secs(10), Some(CallApp::Teams), true), None);
        for t in (12..28).step_by(2) {
            assert_eq!(m.observe(secs(t), Some(CallApp::Teams), true), None);
        }
    }

    #[test]
    fn never_stops_manual_recording() {
        let mut m = CallStateMachine::default();
        // manual recording already running when the call starts
        for t in (0..10).step_by(2) {
            assert_eq!(m.observe(secs(t), Some(CallApp::Zoom), true), None);
        }
        for t in (10..120).step_by(2) {
            assert_eq!(m.observe(secs(t), None, true), None);
        }
    }

    #[test]
    fn manual_recording_without_call_is_ignored() {
        let mut m = CallStateMachine::default();
        for t in (0..60).step_by(2) {
            assert_eq!(m.observe(secs(t), None, true), None);
        }
    }

    #[test]
    fn does_not_restart_after_manual_stop_during_same_call() {
        let mut m = CallStateMachine::default();
        m.observe(secs(0), Some(CallApp::Zoom), true);
        m.observe(secs(2), Some(CallApp::Zoom), true);
        // user presses Stop mid-call
        for t in (4..30).step_by(2) {
            assert_eq!(m.observe(secs(t), Some(CallApp::Zoom), false), None);
        }
    }

    #[test]
    fn does_not_restart_after_user_stops_auto_recording() {
        let mut m = CallStateMachine::default();
        m.observe(secs(0), Some(CallApp::Zoom), false);
        assert!(m.observe(secs(2), Some(CallApp::Zoom), false).is_some());
        m.observe(secs(4), Some(CallApp::Zoom), true);
        // user stops it manually while the call continues
        for t in (6..40).step_by(2) {
            assert_eq!(m.observe(secs(t), Some(CallApp::Zoom), false), None);
        }
        // call ends for >= 20 s, then a new call starts and is recorded
        for t in (40..70).step_by(2) {
            assert_eq!(m.observe(secs(t), None, false), None);
        }
        assert_eq!(m.observe(secs(70), Some(CallApp::Teams), false), None);
        assert_eq!(
            m.observe(secs(72), Some(CallApp::Teams), false),
            Some(Action::Start(CallApp::Teams))
        );
    }

    #[test]
    fn gives_up_when_frontend_never_starts_recording() {
        let mut m = CallStateMachine::default();
        m.observe(secs(0), Some(CallApp::Zoom), false);
        assert!(m.observe(secs(2), Some(CallApp::Zoom), false).is_some());
        // backend never reports recording (e.g. model not ready); call goes on
        for t in (4..400).step_by(2) {
            assert_eq!(m.observe(secs(t), Some(CallApp::Zoom), false), None, "t={}", t);
        }
    }

    #[test]
    fn new_call_during_stop_processing_is_recorded_afterwards() {
        let mut m = CallStateMachine::default();
        m.observe(secs(0), Some(CallApp::Zoom), false);
        m.observe(secs(2), Some(CallApp::Zoom), false);
        m.observe(secs(4), Some(CallApp::Zoom), true);
        // call last seen at t=4
        for t in (6..24).step_by(2) {
            assert_eq!(m.observe(secs(t), None, true), None);
        }
        assert_eq!(m.observe(secs(24), None, true), Some(Action::Stop));
        // new call begins while the backend is still winding the old one down
        assert_eq!(m.observe(secs(26), Some(CallApp::Slack), true), None);
        assert_eq!(m.observe(secs(28), Some(CallApp::Slack), true), None);
        // backend finished; call still on -> starts
        assert_eq!(
            m.observe(secs(30), Some(CallApp::Slack), false),
            Some(Action::Start(CallApp::Slack))
        );
    }
}
