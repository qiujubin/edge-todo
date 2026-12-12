//! 边芽 EdgeSprout 服务端
//! 端口 8540；SQLite 存储于 data/disk 下的独立文件夹（默认 /data/disk/edgesprout）
//! 鉴权：Authorization: Bearer <token>（token 文件不存在则首次启动自动生成）
//! 所有写操作返回操作后的完整视图，客户端以此覆盖本地缓存。

mod db;
mod model;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde_json::json;

use model::today;

// ---------- 应用状态 ----------

struct AppState {
    db: Mutex<db::Db>,
    token: String,
}
type SharedState = Arc<AppState>;

fn state_err(e: String) -> (StatusCode, Json<serde_json::Value>) {
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e })))
}

fn bad_request(msg: &str) -> (StatusCode, Json<serde_json::Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": msg })))
}

/// 读操作/写操作统一返回：{ items, urgent, date }
fn view_payload(db: &db::Db) -> Result<serde_json::Value, (StatusCode, Json<serde_json::Value>)> {
    let d = today();
    let items = db.view(d).map_err(|e| state_err(e.to_string()))?;
    let urgent = db.urgent(d, chrono::Local::now().naive_local());
    Ok(json!({
        "items": items,
        "urgent": urgent,
        "date": d.format("%Y-%m-%d").to_string(),
    }))
}

fn view_response(db: &db::Db) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let payload = view_payload(db)?;
    Ok(Json(payload))
}

// ---------- 鉴权中间件 ----------

async fn auth(
    State(state): State<SharedState>,
    headers: HeaderMap,
    req: axum::extract::Request,
    next: Next,
) -> axum::response::Response {
    let ok = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == format!("Bearer {}", state.token))
        .unwrap_or(false);
    if !ok {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response();
    }
    next.run(req).await
}

// ---------- Handlers ----------

async fn ping() -> impl IntoResponse {
    Json(json!({ "pong": true, "name": "edgesprout-server", "version": env!("CARGO_PKG_VERSION") }))
}

#[derive(serde::Deserialize)]
struct ViewQuery {
    date: Option<String>,
}

async fn get_view(
    State(state): State<SharedState>,
    Query(q): Query<ViewQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    let d = q
        .date
        .as_deref()
        .and_then(model::parse_date)
        .unwrap_or_else(today);
    let items = db.view(d).map_err(|e| state_err(e.to_string()))?;
    let urgent = db.urgent(d, chrono::Local::now().naive_local());
    Ok(Json(json!({
        "items": items,
        "urgent": urgent,
        "date": d.format("%Y-%m-%d").to_string(),
    })))
}

#[derive(serde::Deserialize)]
struct CreateTaskReq {
    kind: String,
    title: String,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    deadline: Option<String>,
    #[serde(default)]
    weekly_days: Vec<u8>,
    #[serde(default)]
    interval_days: Option<i64>,
    #[serde(default)]
    daily_due_time: Option<String>,
}

async fn create_task(
    State(state): State<SharedState>,
    Json(req): Json<CreateTaskReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if req.title.trim().is_empty() {
        return Err(bad_request("标题不能为空"));
    }
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    db.create_task(
        str_to_kind(&req.kind),
        &req.title,
        req.note.as_deref(),
        req.pinned,
        req.deadline.as_deref(),
        &req.weekly_days,
        req.interval_days,
        req.daily_due_time.as_deref(),
    )
    .map_err(|e| state_err(e.to_string()))?;
    view_response(&db)
}

#[derive(serde::Deserialize)]
struct UpdateTaskReq {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    pinned: Option<bool>,
    #[serde(default)]
    deadline: Option<String>,
    #[serde(default)]
    weekly_days: Option<Vec<u8>>,
    #[serde(default)]
    interval_days: Option<i64>,
    #[serde(default)]
    daily_due_time: Option<String>,
    #[serde(default)]
    paused: Option<bool>,
}

async fn update_task(
    State(state): State<SharedState>,
    Path(id): Path<i64>,
    Json(req): Json<UpdateTaskReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    let sets: Vec<(String, String)> = [
        req.kind.clone().map(|v| ("kind".into(), v)),
        req.title.clone().map(|v| ("title".into(), v)),
        req.note.clone().map(|v| ("note".into(), v)),
        req.pinned.map(|v| ("pinned".into(), (v as i64).to_string())),
        req.deadline.clone().map(|v| ("deadline".into(), v)),
        req.weekly_days
            .clone()
            .map(|v| ("weekly_days".into(), v.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(","))),
        req.interval_days.map(|v| ("interval_days".into(), v.to_string())),
        req.daily_due_time.clone().map(|v| ("daily_due_time".into(), v)),
        req.paused.map(|v| ("paused".into(), (v as i64).to_string())),
    ]
    .into_iter()
    .flatten()
    .collect();
    db.update_task_fields(id, &sets).map_err(|e| state_err(e.to_string()))?;
    // 改间隔 = 锚点重置为今天（与客户端语义一致）
    if req.interval_days.is_some() {
        let t = today().format("%Y-%m-%d").to_string();
        db.update_task_fields(id, &[("interval_anchor".into(), t)])
            .map_err(|e| state_err(e.to_string()))?;
    }
    view_response(&db)
}

async fn delete_task(
    State(state): State<SharedState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    db.delete_task(id).map_err(|e| state_err(e.to_string()))?;
    view_response(&db)
}

#[derive(serde::Deserialize)]
struct CompleteReq {
    done: bool,
}

async fn complete_task(
    State(state): State<SharedState>,
    Path(id): Path<i64>,
    Json(req): Json<CompleteReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    db.toggle_complete(id, today(), req.done)
        .map_err(|e| state_err(e.to_string()))?;
    view_response(&db)
}

async fn postpone_task(
    State(state): State<SharedState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    db.postpone(id, today()).map_err(|e| state_err(e.to_string()))?;
    view_response(&db)
}

#[derive(serde::Deserialize)]
struct RescheduleReq {
    deadline: String,
}

async fn reschedule_task(
    State(state): State<SharedState>,
    Path(id): Path<i64>,
    Json(req): Json<RescheduleReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    db.reschedule(id, &req.deadline).map_err(|e| state_err(e.to_string()))?;
    view_response(&db)
}

#[derive(serde::Deserialize)]
struct LogReq {
    #[serde(default)]
    note: Option<String>,
}

async fn add_log(
    State(state): State<SharedState>,
    Path(id): Path<i64>,
    Json(req): Json<LogReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    db.add_log_entry(id, req.note.as_deref())
        .map_err(|e| state_err(e.to_string()))?;
    view_response(&db)
}

async fn get_logs(
    State(state): State<SharedState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    let rows = db.log_entries(id, 50).map_err(|e| state_err(e.to_string()))?;
    Ok(Json(json!({
        "entries": rows.into_iter().map(|(at, note)| json!({ "at": at, "note": note })).collect::<Vec<_>>()
    })))
}

async fn clear_done(
    State(state): State<SharedState>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().map_err(|_| state_err("db lock poisoned".into()))?;
    db.clear_completed_today(today())
        .map_err(|e| state_err(e.to_string()))?;
    view_response(&db)
}

fn str_to_kind(s: &str) -> model::TaskKind {
    match s {
        "daily" => model::TaskKind::Daily,
        "weekly" => model::TaskKind::Weekly,
        "interval" => model::TaskKind::Interval,
        "log" => model::TaskKind::Log,
        _ => model::TaskKind::Once,
    }
}

// ---------- token ----------

/// token 文件不存在则生成（读 /dev/urandom；非 Linux 回退时间戳）
fn ensure_token(data_dir: &PathBuf) -> String {
    let token_path = data_dir.join("token.txt");
    if let Ok(t) = std::fs::read_to_string(&token_path) {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return t;
        }
    }
    let token = gen_token();
    std::fs::write(&token_path, &token).expect("write token file");
    token
}

fn gen_token() -> String {
    use std::io::Read;
    let mut buf = [0u8; 24];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .is_ok()
    {
        buf.iter().map(|b| format!("{b:02x}")).collect()
    } else {
        // 回退：时间戳 + 地址熵（仅本地开发用）
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("dev-{:x}-{:x}", now, &now as *const _ as usize)
    }
}

// ---------- main ----------

#[tokio::main]
async fn main() {
    let data_dir = PathBuf::from(
        std::env::var("EDGE_DATA_DIR").unwrap_or_else(|_| "/data/disk/edgesprout".into()),
    );
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        eprintln!("无法创建数据目录 {}: {e}", data_dir.display());
        std::process::exit(1);
    }
    let database = match db::Db::open(&data_dir) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("无法打开数据库 {}: {e}", data_dir.join("edge.db").display());
            std::process::exit(1);
        }
    };
    let token = ensure_token(&data_dir);

    let bind = std::env::var("EDGE_BIND").unwrap_or_else(|_| "0.0.0.0:8540".into());
    let addr: SocketAddr = bind.parse().expect("EDGE_BIND 地址无效");

    let state = Arc::new(AppState {
        db: Mutex::new(database),
        token,
    });

    // 业务路由：全部要求 Bearer token
    let protected = Router::new()
        .route("/api/view", get(get_view))
        .route("/api/tasks", post(create_task))
        .route("/api/tasks/:id", axum::routing::put(update_task).delete(delete_task))
        .route("/api/tasks/:id/complete", post(complete_task))
        .route("/api/tasks/:id/postpone", post(postpone_task))
        .route("/api/tasks/:id/reschedule", post(reschedule_task))
        .route("/api/tasks/:id/log", post(add_log))
        .route("/api/tasks/:id/logs", get(get_logs))
        .route("/api/done/clear", post(clear_done))
        .layer(middleware::from_fn_with_state(state.clone(), auth))
        .with_state(state.clone());
    // ping 免鉴权（探活）
    let app = Router::new()
        .route("/api/ping", get(ping))
        .merge(protected)
        .with_state(state);

    eprintln!(
        "edgesprout-server listening on {bind}, data dir {}",
        data_dir.display()
    );
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    axum::serve(listener, app).await.expect("serve");
}
