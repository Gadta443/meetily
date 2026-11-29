//! Master action list: items parsed from every meeting's notes plus Ray's own to-dos.

pub mod commands;
pub mod due;
pub mod parse;
pub mod repo;

use sqlx::SqlitePool;
use tauri::{AppHandle, Emitter, Runtime};

pub const CHANGED_EVENT: &str = "action-items-changed";

/// Tell the UI the list changed. Never fails the caller.
pub fn notify_changed<R: Runtime>(app: &AppHandle<R>) {
    if let Err(e) = app.emit(CHANGED_EVENT, ()) {
        log::warn!("Could not emit {}: {}", CHANGED_EVENT, e);
    }
}

/// Best-effort sync of one meeting after its notes changed (summary finished or edited).
pub async fn sync_after_notes_change<R: Runtime>(
    pool: &SqlitePool,
    app: &AppHandle<R>,
    meeting_id: &str,
) {
    match repo::sync_meeting_by_id(pool, meeting_id).await {
        Ok(()) => notify_changed(app),
        Err(e) => log::warn!("Action item sync skipped for meeting {}: {}", meeting_id, e),
    }
}
