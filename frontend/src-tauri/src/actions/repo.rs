//! Storage for the master action list. Plain runtime sqlx queries (the table is new, so the
//! offline query macros cannot be used).

use super::due::resolve_due;
use super::parse::{normalise_key, parse_action_items};
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::Serialize;
use sqlx::SqlitePool;
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize)]
pub struct ActionItemView {
    pub id: String,
    pub meeting_id: Option<String>,
    pub meeting_title: Option<String>,
    /// YYYY-MM-DD, local time
    pub meeting_date: Option<String>,
    pub mine: bool,
    pub owner: Option<String>,
    pub task: String,
    pub due_text: Option<String>,
    /// YYYY-MM-DD
    pub due_date: Option<String>,
    pub quote: Option<String>,
    pub quote_time: Option<String>,
    pub flagged: bool,
    pub source: String,
    pub status: String,
    pub done_at: Option<String>,
    pub created_at: String,
}

#[derive(sqlx::FromRow)]
struct ActionItemRow {
    id: String,
    meeting_id: Option<String>,
    meeting_title: Option<String>,
    meeting_created_at: Option<DateTime<Utc>>,
    mine: i64,
    owner: Option<String>,
    task: String,
    due_text: Option<String>,
    due_date: Option<String>,
    quote: Option<String>,
    quote_time: Option<String>,
    flagged: i64,
    source: String,
    status: String,
    done_at: Option<String>,
    created_at: String,
}

impl From<ActionItemRow> for ActionItemView {
    fn from(r: ActionItemRow) -> Self {
        ActionItemView {
            id: r.id,
            meeting_id: r.meeting_id,
            meeting_title: r.meeting_title,
            meeting_date: r.meeting_created_at.map(|d| local_date(d).format("%Y-%m-%d").to_string()),
            mine: r.mine != 0,
            owner: r.owner,
            task: r.task,
            due_text: r.due_text,
            due_date: r.due_date,
            quote: r.quote,
            quote_time: r.quote_time,
            flagged: r.flagged != 0,
            source: r.source,
            status: r.status,
            done_at: r.done_at,
            created_at: r.created_at,
        }
    }
}

pub fn local_date(utc: DateTime<Utc>) -> NaiveDate {
    utc.with_timezone(&Local).date_naive()
}

fn fmt_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn now_string() -> String {
    Utc::now().to_rfc3339()
}

fn clean_due(due_text: Option<&str>) -> Option<String> {
    due_text
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .map(|d| d.to_string())
}

/// Bring one meeting's rows in line with its notes. All in one transaction.
pub async fn sync_meeting(
    pool: &SqlitePool,
    meeting_id: &str,
    markdown: &str,
    meeting_date: NaiveDate,
) -> Result<(), sqlx::Error> {
    let items = parse_action_items(markdown);
    let now = now_string();
    let mut tx = pool.begin().await?;
    let mut keys: HashSet<String> = HashSet::new();

    for it in &items {
        keys.insert(it.item_key.clone());
        let due_date = it
            .due_text
            .as_deref()
            .and_then(|d| resolve_due(d, meeting_date))
            .map(fmt_date);
        let existing: Option<(String, i64)> = sqlx::query_as(
            "SELECT id, user_edited FROM action_items WHERE meeting_id = ? AND item_key = ?",
        )
        .bind(meeting_id)
        .bind(&it.item_key)
        .fetch_optional(&mut *tx)
        .await?;

        match existing {
            None => {
                sqlx::query(
                    "INSERT INTO action_items (id, meeting_id, item_key, mine, owner, task, due_text, due_date, quote, quote_time, flagged, source, status, in_notes, user_edited, created_at, updated_at) \
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'notes', 'open', 1, 0, ?, ?)",
                )
                .bind(uuid::Uuid::new_v4().to_string())
                .bind(meeting_id)
                .bind(&it.item_key)
                .bind(it.mine as i64)
                .bind(&it.owner)
                .bind(&it.task)
                .bind(&it.due_text)
                .bind(&due_date)
                .bind(&it.quote)
                .bind(&it.quote_time)
                .bind(it.flagged as i64)
                .bind(&now)
                .bind(&now)
                .execute(&mut *tx)
                .await?;
            }
            Some((id, user_edited)) => {
                if user_edited == 0 {
                    sqlx::query(
                        "UPDATE action_items SET mine = ?, owner = ?, task = ?, due_text = ?, due_date = ?, quote = ?, quote_time = ?, flagged = ?, in_notes = 1, updated_at = ? WHERE id = ?",
                    )
                    .bind(it.mine as i64)
                    .bind(&it.owner)
                    .bind(&it.task)
                    .bind(&it.due_text)
                    .bind(&due_date)
                    .bind(&it.quote)
                    .bind(&it.quote_time)
                    .bind(it.flagged as i64)
                    .bind(&now)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
                } else {
                    sqlx::query(
                        "UPDATE action_items SET quote = ?, quote_time = ?, flagged = ?, in_notes = 1, updated_at = ? WHERE id = ?",
                    )
                    .bind(&it.quote)
                    .bind(&it.quote_time)
                    .bind(it.flagged as i64)
                    .bind(&now)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
    }

    let current: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, item_key FROM action_items WHERE meeting_id = ? AND source = 'notes' AND in_notes = 1",
    )
    .bind(meeting_id)
    .fetch_all(&mut *tx)
    .await?;
    for (id, key) in current {
        if !keys.contains(&key) {
            sqlx::query("UPDATE action_items SET in_notes = 0, updated_at = ? WHERE id = ?")
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }
    }

    tx.commit().await?;
    Ok(())
}

/// The saved markdown of a summary result (`result` JSON text). Never the English cache.
fn markdown_of(result_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(result_json).ok()?;
    v.get("markdown")?.as_str().map(|s| s.to_string())
}

/// Sync one meeting from what is stored in the database right now.
pub async fn sync_meeting_by_id(pool: &SqlitePool, meeting_id: &str) -> Result<(), sqlx::Error> {
    let row: Option<(DateTime<Utc>, Option<String>)> = sqlx::query_as(
        "SELECT m.created_at, p.result FROM meetings m JOIN summary_processes p ON p.meeting_id = m.id WHERE m.id = ?",
    )
    .bind(meeting_id)
    .fetch_optional(pool)
    .await?;
    if let Some((created_at, Some(result))) = row {
        if let Some(markdown) = markdown_of(&result) {
            sync_meeting(pool, meeting_id, &markdown, local_date(created_at)).await?;
        }
    }
    Ok(())
}

/// Sync every meeting that has a completed summary.
pub async fn sync_all(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let rows: Vec<(String, DateTime<Utc>, String)> = sqlx::query_as(
        "SELECT m.id, m.created_at, p.result FROM meetings m JOIN summary_processes p ON p.meeting_id = m.id WHERE LOWER(p.status) = 'completed' AND p.result IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    for (id, created_at, result) in rows {
        if let Some(markdown) = markdown_of(&result) {
            if let Err(e) = sync_meeting(pool, &id, &markdown, local_date(created_at)).await {
                log::warn!("Action item sync failed for meeting {}: {}", id, e);
            }
        }
    }
    Ok(())
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<ActionItemView>, sqlx::Error> {
    let rows = sqlx::query_as::<_, ActionItemRow>(
        "SELECT a.id AS id, a.meeting_id AS meeting_id, m.title AS meeting_title, m.created_at AS meeting_created_at, \
                a.mine AS mine, a.owner AS owner, a.task AS task, a.due_text AS due_text, a.due_date AS due_date, \
                a.quote AS quote, a.quote_time AS quote_time, a.flagged AS flagged, a.source AS source, \
                a.status AS status, a.done_at AS done_at, a.created_at AS created_at \
         FROM action_items a LEFT JOIN meetings m ON m.id = a.meeting_id \
         WHERE a.status != 'dismissed' AND NOT (a.in_notes = 0 AND a.status = 'open') \
         ORDER BY a.created_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(ActionItemView::from).collect())
}

pub async fn set_status(pool: &SqlitePool, id: &str, status: &str) -> Result<bool, sqlx::Error> {
    let now = now_string();
    let done_at: Option<String> = if status == "done" { Some(now.clone()) } else { None };
    let res = sqlx::query("UPDATE action_items SET status = ?, done_at = ?, updated_at = ? WHERE id = ?")
        .bind(status)
        .bind(done_at)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() == 1)
}

/// Add Ray's own to-do. Returns the new id.
pub async fn add_manual(
    pool: &SqlitePool,
    task: &str,
    due_text: Option<&str>,
    today: NaiveDate,
) -> Result<String, sqlx::Error> {
    let task = task.trim();
    let due_text = clean_due(due_text);
    let due_date = due_text.as_deref().and_then(|d| resolve_due(d, today)).map(fmt_date);
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_string();
    sqlx::query(
        "INSERT INTO action_items (id, meeting_id, item_key, mine, owner, task, due_text, due_date, flagged, source, status, in_notes, user_edited, created_at, updated_at) \
         VALUES (?, NULL, ?, 1, 'Me', ?, ?, ?, 0, 'manual', 'open', 1, 0, ?, ?)",
    )
    .bind(&id)
    .bind(normalise_key(task))
    .bind(task)
    .bind(&due_text)
    .bind(&due_date)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(id)
}

/// Edit task / due / mine. Marks the row user_edited so later syncs leave those fields alone.
/// `due_text`: None = unchanged, Some("") = clear.
pub async fn update_item(
    pool: &SqlitePool,
    id: &str,
    task: Option<&str>,
    due_text: Option<&str>,
    mine: Option<bool>,
    today: NaiveDate,
) -> Result<bool, sqlx::Error> {
    let row: Option<(String, Option<String>, Option<String>, i64, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT a.task, a.due_text, a.due_date, a.mine, m.created_at FROM action_items a LEFT JOIN meetings m ON m.id = a.meeting_id WHERE a.id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let (cur_task, cur_due_text, cur_due_date, cur_mine, meeting_created) = match row {
        Some(r) => r,
        None => return Ok(false),
    };

    let new_task = match task.map(|t| t.trim()) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => cur_task,
    };
    let (new_due_text, new_due_date) = match due_text {
        None => (cur_due_text, cur_due_date),
        Some(raw) => {
            let cleaned = clean_due(Some(raw));
            let base = meeting_created.map(local_date).unwrap_or(today);
            let date = cleaned.as_deref().and_then(|d| resolve_due(d, base)).map(fmt_date);
            (cleaned, date)
        }
    };
    let new_mine: i64 = match mine {
        Some(m) => m as i64,
        None => cur_mine,
    };

    let res = sqlx::query(
        "UPDATE action_items SET task = ?, due_text = ?, due_date = ?, mine = ?, user_edited = 1, updated_at = ? WHERE id = ?",
    )
    .bind(&new_task)
    .bind(&new_due_text)
    .bind(&new_due_date)
    .bind(new_mine)
    .bind(now_string())
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() == 1)
}

/// Manual to-dos are deleted; items that came from notes are dismissed so a re-sync keeps them hidden.
pub async fn delete_item(pool: &SqlitePool, id: &str) -> Result<bool, sqlx::Error> {
    let deleted = sqlx::query("DELETE FROM action_items WHERE id = ? AND source = 'manual'")
        .bind(id)
        .execute(pool)
        .await?;
    if deleted.rows_affected() > 0 {
        return Ok(true);
    }
    set_status(pool, id, "dismissed").await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    const NOTES_V1: &str = "**My Action Items**\n\n| Task | Due | Exact quote | Time |\n| --- | --- | --- | --- |\n| Call the bank | Friday | I'll call the bank on Friday | 01:00 |\n| Pay the plumber | Not stated | I'll pay him | 02:00 |\n\n**Others' Action Items**\n\n| Owner | Task | Due | Exact quote | Time |\n| --- | --- | --- | --- | --- |\n| Sam | Order tiles | Tomorrow | Sam, order the tiles | 03:00 |\n";

    // Pay the plumber removed, Book the electrician added
    const NOTES_V2: &str = "**My Action Items**\n\n| Task | Due | Exact quote | Time |\n| --- | --- | --- | --- |\n| Call the bank | Friday | I'll call the bank on Friday | 01:00 |\n| Book the electrician | Monday | I'll book him | 04:00 |\n\n**Others' Action Items**\n\n| Owner | Task | Due | Exact quote | Time |\n| --- | --- | --- | --- | --- |\n| Sam | Order tiles | Tomorrow | Sam, order the tiles | 03:00 |\n";

    async fn test_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
        let now = Utc::now();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m1', 'Test meeting', ?, ?)")
            .bind(now)
            .bind(now)
            .execute(&pool)
            .await
            .unwrap();
        pool
    }

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 28).unwrap()
    }

    async fn find(pool: &SqlitePool, task: &str) -> (String, String, i64) {
        sqlx::query_as("SELECT id, status, in_notes FROM action_items WHERE task = ?")
            .bind(task)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn sync_keeps_done_and_edits() {
        let pool = test_pool().await;
        sync_meeting(&pool, "m1", NOTES_V1, date()).await.unwrap();
        let all = list(&pool).await.unwrap();
        assert_eq!(all.len(), 3);
        let bank = all.iter().find(|i| i.task == "Call the bank").unwrap();
        assert!(bank.mine);
        assert_eq!(bank.due_date.as_deref(), Some("2026-12-04"));
        assert_eq!(bank.meeting_title.as_deref(), Some("Test meeting"));
        let tiles = all.iter().find(|i| i.task == "Order tiles").unwrap();
        assert!(!tiles.mine);
        assert_eq!(tiles.owner.as_deref(), Some("Sam"));

        // tick the bank call, edit the plumber task text
        let (bank_id, _, _) = find(&pool, "Call the bank").await;
        assert!(set_status(&pool, &bank_id, "done").await.unwrap());
        let (plumber_id, _, _) = find(&pool, "Pay the plumber").await;
        assert!(update_item(&pool, &plumber_id, Some("Pay the plumber in cash"), None, None, date())
            .await
            .unwrap());
        let (tiles_id, _, _) = find(&pool, "Order tiles").await;
        assert!(update_item(&pool, &tiles_id, Some("Order the grey tiles"), None, None, date())
            .await
            .unwrap());

        sync_meeting(&pool, "m1", NOTES_V2, date()).await.unwrap();

        // done item keeps done
        let (_, status, in_notes) = find(&pool, "Call the bank").await;
        assert_eq!(status, "done");
        assert_eq!(in_notes, 1);
        // removed open item (edited text kept) is no longer in the notes
        let (_, status, in_notes) = find(&pool, "Pay the plumber in cash").await;
        assert_eq!(status, "open");
        assert_eq!(in_notes, 0);
        // new item appears
        let (_, status, in_notes) = find(&pool, "Book the electrician").await;
        assert_eq!(status, "open");
        assert_eq!(in_notes, 1);
        // user-edited task is not overwritten by the notes text
        let (_, _, in_notes) = find(&pool, "Order the grey tiles").await;
        assert_eq!(in_notes, 1);
        let originals: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM action_items WHERE task = 'Order tiles'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(originals, 0);

        // the open list hides the removed open item but keeps the done one
        let visible = list(&pool).await.unwrap();
        assert!(visible.iter().all(|i| i.task != "Pay the plumber in cash"));
        assert!(visible.iter().any(|i| i.task == "Call the bank" && i.status == "done"));
        assert!(visible.iter().any(|i| i.task == "Book the electrician"));
    }

    #[tokio::test]
    async fn manual_items_and_dismissal() {
        let pool = test_pool().await;
        let id = add_manual(&pool, "Call bank", Some("Friday"), date()).await.unwrap();
        let all = list(&pool).await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].due_date.as_deref(), Some("2026-12-04"));
        assert!(all[0].mine && all[0].source == "manual");
        assert!(delete_item(&pool, &id).await.unwrap());
        assert!(list(&pool).await.unwrap().is_empty());

        sync_meeting(&pool, "m1", NOTES_V1, date()).await.unwrap();
        let (tiles_id, _, _) = find(&pool, "Order tiles").await;
        assert!(delete_item(&pool, &tiles_id).await.unwrap());
        sync_meeting(&pool, "m1", NOTES_V1, date()).await.unwrap();
        let visible = list(&pool).await.unwrap();
        assert!(visible.iter().all(|i| i.task != "Order tiles"));
        assert!(set_status(&pool, &tiles_id, "open").await.unwrap());
        assert!(list(&pool).await.unwrap().iter().any(|i| i.task == "Order tiles"));
    }
}
