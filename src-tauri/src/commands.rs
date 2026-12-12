use std::sync::{Arc, Mutex};

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::db::Db;
use crate::model::today;
use crate::remote::ApiClient;
use crate::{dock_state_for, Dock};

pub struct AppState {
    pub db: Arc<Mutex<Db>>,
    pub dock: Dock,
}

/// 广播最新视图给前端
fn emit_view(app: &AppHandle, v: &serde_json::Value) {
    let _ = app.emit("view-updated", v);
}

/// 锁库 + 执行（闭包拿到已锁定的 Db 引用）
fn with_ctx<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&Db) -> Result<T, String>,
) -> Result<T, String> {
    let db = state.db.lock().map_err(|_| "数据库忙".to_string())?;
    f(&db)
}

/// 同步拉取并缓存视图，广播前端
fn sync_view(app: &AppHandle, state: &State<'_, AppState>) -> Result<serde_json::Value, String> {
    with_ctx(state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.fetch_view()?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })
    .map(|v| {
        emit_view(app, &v);
        v
    })
}

fn empty_view() -> serde_json::Value {
    json!({ "items": [], "urgent": false, "date": today().format("%Y-%m-%d").to_string() })
}

#[tauri::command]
pub fn get_view(app: AppHandle, state: State<'_, AppState>) -> serde_json::Value {
    // 返回缓存（毫秒级），后台异步同步服务器后广播刷新
    let cached = with_ctx(&state, |db| Ok(db.cached_view())).unwrap_or(None);
    let has_cache = cached.is_some();
    if !has_cache {
        // 首次运行：同步阻塞拉一次（无缓存时给前端真实数据）
        if let Ok(v) = sync_view(&app, &state) {
            return v;
        }
        return empty_view();
    }
    let app2 = app.clone();
    std::thread::spawn(move || {
        // 后台线程里通过 AppHandle 重新获取 State（State 不能跨线程 move）
        let st = app2.state::<AppState>();
        let _ = sync_view(&app2, &st);
    });
    cached.unwrap()
}

#[tauri::command]
pub fn create_task(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    title: String,
    note: Option<String>,
    pinned: Option<bool>,
    deadline: Option<String>,
    weekly_days: Option<Vec<u8>>,
    interval_days: Option<i64>,
    daily_due_time: Option<String>,
) -> Result<i64, String> {
    let args = json!({
        "kind": kind,
        "title": title,
        "note": note,
        "pinned": pinned.unwrap_or(false),
        "deadline": deadline,
        "weekly_days": weekly_days.unwrap_or_default(),
        "interval_days": interval_days,
        "daily_due_time": daily_due_time,
    });
    let v = with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.create_task(&args)?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })?;
    emit_view(&app, &v);
    // 返回新建任务的 id（从视图标题匹配兜底；服务器 view 首条即新任务）
    v.get("items")
        .and_then(|i| i.as_array())
        .and_then(|arr| arr.last())
        .and_then(|it| it.get("id"))
        .and_then(|id| id.as_i64())
        .ok_or_else(|| "创建成功但无法确认 id".to_string())
}

#[tauri::command]
pub fn update_task(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    kind: Option<String>,
    title: Option<String>,
    note: Option<String>,
    pinned: Option<bool>,
    deadline: Option<String>,
    weekly_days: Option<Vec<u8>>,
    interval_days: Option<i64>,
    daily_due_time: Option<String>,
    paused: Option<bool>,
) -> Result<(), String> {
    let args = json!({
        "kind": kind,
        "title": title,
        "note": note,
        "pinned": pinned,
        "deadline": deadline,
        "weekly_days": weekly_days,
        "interval_days": interval_days,
        "daily_due_time": daily_due_time,
        "paused": paused,
    });
    let v = with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.update_task(id, &args)?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })?;
    emit_view(&app, &v);
    Ok(())
}

#[tauri::command]
pub fn delete_task(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let v = with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.delete_task(id)?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })?;
    emit_view(&app, &v);
    Ok(())
}

#[tauri::command]
pub fn toggle_complete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    done: bool,
) -> Result<(), String> {
    let v = with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.toggle_complete(id, done)?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })?;
    emit_view(&app, &v);
    Ok(())
}

#[tauri::command]
pub fn postpone_task(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let v = with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.postpone(id)?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })?;
    emit_view(&app, &v);
    Ok(())
}

#[tauri::command]
pub fn reschedule_task(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    deadline: String,
) -> Result<(), String> {
    let v = with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.reschedule(id, &deadline)?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })?;
    emit_view(&app, &v);
    Ok(())
}

#[tauri::command]
pub fn add_log_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    note: Option<String>,
) -> Result<(), String> {
    let v = with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.add_log(id, note.as_deref())?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })?;
    emit_view(&app, &v);
    Ok(())
}

#[tauri::command]
pub fn get_log_entries(state: State<'_, AppState>, id: i64) -> Vec<serde_json::Value> {
    with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        Ok(remote.log_entries(id)?)
    })
    .map(|v| {
        v.get("entries")
            .and_then(|e| e.as_array())
            .cloned()
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

#[tauri::command]
pub fn clear_completed_today(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let v = with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        let v = remote.clear_done()?;
        db.save_cached_view(&v).map_err(|e| e.to_string())?;
        Ok(v)
    })?;
    emit_view(&app, &v);
    Ok(())
}

// ---------- 停靠 ----------

#[tauri::command]
pub fn dock_to(app: AppHandle, state: State<'_, AppState>, target: String) {
    let s = dock_state_for(&target);
    state.dock.dock_to(&app, s);
}

/// 头部拖动：系统级拖动循环，松手后吸附最近的屏幕左右缘
#[tauri::command]
pub fn begin_header_drag(app: AppHandle, state: State<'_, AppState>) {
    state.dock.begin_drag(&app);
}

#[tauri::command]
pub fn set_dock_side(app: AppHandle, state: State<'_, AppState>, side: String) {
    state.dock.set_edge(&app, crate::dock::Edge::parse(&side));
}

#[tauri::command]
pub fn get_dock_side(state: State<'_, AppState>) -> String {
    state.dock.edge().as_str().to_string()
}

// ---------- 设置（纯本地） ----------

#[tauri::command]
pub fn get_setting(state: State<'_, AppState>, key: String) -> Option<String> {
    state.db.lock().ok().and_then(|db| db.get_setting(&key))
}

#[tauri::command]
pub fn set_setting(state: State<'_, AppState>, key: String, value: String) {
    if let Ok(db) = state.db.lock() {
        db.set_setting(&key, &value);
    }
}

// ---------- 服务器状态（前端离线指示用） ----------

#[tauri::command]
pub fn server_ping(state: State<'_, AppState>) -> bool {
    with_ctx(&state, |db| {
        let remote = ApiClient::from_settings(db);
        Ok(remote.ping().is_ok())
    })
    .unwrap_or(false)
}
