use super::repo::{self, ActionItemView};
use crate::state::AppState;
use tauri::AppHandle;

fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

#[tauri::command]
pub async fn action_items_list(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<ActionItemView>, String> {
    let pool = state.db_manager.pool();
    if let Err(e) = repo::sync_all(pool).await {
        log::warn!("Action item sync failed: {}", e);
    }
    repo::list(pool).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn action_item_set_status(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    status: String,
) -> Result<(), String> {
    if !matches!(status.as_str(), "open" | "done" | "dismissed") {
        return Err(format!("Invalid status: {}", status));
    }
    let found = repo::set_status(state.db_manager.pool(), &id, &status)
        .await
        .map_err(|e| e.to_string())?;
    if !found {
        return Err("Action item not found".to_string());
    }
    super::notify_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn action_item_add(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    task: String,
    due_text: Option<String>,
) -> Result<String, String> {
    if task.trim().is_empty() {
        return Err("Task is empty".to_string());
    }
    let id = repo::add_manual(state.db_manager.pool(), &task, due_text.as_deref(), today())
        .await
        .map_err(|e| e.to_string())?;
    super::notify_changed(&app);
    Ok(id)
}

#[tauri::command]
pub async fn action_item_update(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    task: Option<String>,
    due_text: Option<String>,
    mine: Option<bool>,
) -> Result<(), String> {
    let found = repo::update_item(
        state.db_manager.pool(),
        &id,
        task.as_deref(),
        due_text.as_deref(),
        mine,
        today(),
    )
    .await
    .map_err(|e| e.to_string())?;
    if !found {
        return Err("Action item not found".to_string());
    }
    super::notify_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn action_item_delete(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    repo::delete_item(state.db_manager.pool(), &id)
        .await
        .map_err(|e| e.to_string())?;
    super::notify_changed(&app);
    Ok(())
}
