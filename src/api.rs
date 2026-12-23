use crate::auth;
use crate::db::{self, BulkTaskItem, NewTask, TaskPatch};
use crate::joplin::{self, JoplinConfig, SyncError};
use crate::stats;
use axum::extract::{Extension, Path as AxumPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{NaiveDate, NaiveTime};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    pub joplin: JoplinConfig,
    pub auth_token: Option<String>,
    pub backup_dir: PathBuf,
    pub bind_addr: String,
    pub config_dir: PathBuf,
    pub pairing_codes: Mutex<std::collections::HashMap<String, std::time::Instant>>,
}

impl AppState {
    pub fn new_pairing_code(&self) -> String {
        let mut map = self.pairing_codes.lock().unwrap();
        let now = std::time::Instant::now();
        map.retain(|_, exp| *exp > now);
        if map.len() >= 8 {
            if let Some(k) = map.keys().next().cloned() {
                map.remove(&k);
            }
        }
        let code = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        map.insert(code.clone(), now + std::time::Duration::from_secs(300));
        code
    }

    pub fn consume_pairing_code(&self, code: &str) -> bool {
        let mut map = self.pairing_codes.lock().unwrap();
        let now = std::time::Instant::now();
        match map.remove(code) {
            Some(exp) => exp > now,
            None => false,
        }
    }
}

#[derive(Deserialize)]
struct ImportTasksBody {
    items: Vec<BulkTaskItem>,
}

#[derive(Deserialize)]
struct SubtaskBody {
    title: String,
}

#[derive(Deserialize)]
struct SubtaskPatch {
    title: Option<String>,
    done: Option<bool>,
    position: Option<i64>,
}

#[derive(Deserialize)]
struct AutoMoveBody {
    window_days: Option<i64>,
}

#[derive(Deserialize)]
struct TimeBody {
    seconds: i64,
}

const MAX_TIME_SECONDS: i64 = 31 * 24 * 3600;

const OUTCOMES_ALLOWED: [&str; 6] = [
    "done",
    "blocked",
    "too_big",
    "unclear",
    "waiting",
    "not_important",
];

const USAGE_EVENTS: [&str; 20] = [
    "view_today",
    "view_matrix",
    "view_list",
    "view_work",
    "view_calendar",
    "view_review",
    "quick_capture",
    "commit_today",
    "triage",
    "work_done",
    "timer_start",
    "subtask_toggle",
    "import_tasks",
    "joplin_sync",
    "undo",
    "weekly_review",
    "edit_inline",
    "nest_step",
    "pull_out_step",
    "step_reorder",
];

#[derive(Deserialize)]
struct UsageBody {
    event: String,
}

fn clean_outcome(raw: Option<String>) -> Result<Option<String>, Response> {
    match raw {
        None => Ok(None),
        Some(v) => {
            let t = v.trim();
            if t.is_empty() {
                Ok(None)
            } else if OUTCOMES_ALLOWED.contains(&t) {
                Ok(Some(t.to_string()))
            } else {
                Err(err(StatusCode::BAD_REQUEST, "invalid completion_outcome"))
            }
        }
    }
}

fn validate_seconds(seconds: i64) -> Result<(), Response> {
    if !(0..=MAX_TIME_SECONDS).contains(&seconds) {
        Err(err(
            StatusCode::BAD_REQUEST,
            "seconds must be between 0 and 2678400",
        ))
    } else {
        Ok(())
    }
}

#[derive(Deserialize)]
struct TimerStartBody {
    task_id: String,
}

fn clean_due_time(raw: Option<String>) -> Result<Option<String>, Response> {
    match raw {
        None => Ok(None),
        Some(v) => {
            let t = v.trim();
            if t.is_empty() {
                return Ok(None);
            }
            let bytes = t.as_bytes();
            let strict = t.len() == 5
                && bytes[2] == b':'
                && bytes[..2].iter().all(u8::is_ascii_digit)
                && bytes[3..].iter().all(u8::is_ascii_digit);
            if !strict || NaiveTime::parse_from_str(t, "%H:%M").is_err() {
                return Err(err(StatusCode::BAD_REQUEST, "due_time must be HH:MM"));
            }
            Ok(Some(t.to_string()))
        }
    }
}

#[derive(Deserialize)]
struct TagBody {
    name: String,
}

#[derive(Deserialize)]
struct BulkTagBody {
    task_ids: Vec<String>,
    tag_id: String,
    action: String,
}

fn err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn internal<E: std::fmt::Display>(e: E) -> Response {
    err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string())
}

pub fn app(state: Arc<AppState>) -> Router {
    let gate_state = state.clone();
    Router::new()
        .route("/", get(index))
        .route("/app.js", get(app_js))
        .route("/style.css", get(style_css))
        .route("/login", get(auth::login_page).post(auth::login_submit))
        .route("/logout", post(auth::logout))
        .route("/api/tasks", get(list_tasks).post(create_task))
        .route("/api/tasks/bulk_tags", post(bulk_tags))
        .route("/api/tasks/{id}", patch(update_task).delete(delete_task))
        .route("/api/tags", get(list_tags).post(create_tag))
        .route("/api/tags/{id}", patch(rename_tag).delete(delete_tag))
        .route("/api/import/tasks", post(import_tasks))
        .route("/api/joplin/sync", post(joplin_sync))
        .route("/api/joplin/config", get(joplin_config_get).put(joplin_config_put))
        .route("/api/joplin/test", post(joplin_test))
        .route("/api/stats", get(stats_handler))
        .route("/api/tasks/{id}/subtasks", post(create_subtask_handler))
        .route(
            "/api/subtasks/{id}",
            patch(update_subtask_handler).delete(delete_subtask_handler),
        )
        .route("/api/timer", get(timer_get))
        .route("/api/timer/start", post(timer_start))
        .route("/api/timer/stop", post(timer_stop))
        .route("/api/auto-move", post(auto_move_handler))
        .route("/api/time_entries", get(list_time_entries_handler))
        .route("/api/tasks/{id}/time", post(add_time_handler))
        .route("/api/tasks/{id}/restore", post(restore_task_handler))
        .route("/api/usage", post(usage_handler))
        .route("/api/backup", post(backup_handler))
        .route("/api/backups", get(list_backups_handler))
        .route("/api/time_totals", get(time_totals_handler))
        .route("/api/onboarding", get(onboarding_handler))
        .route(
            "/api/weekly-review/{week_start}",
            get(weekly_review_get).put(weekly_review_put),
        )
        .route(
            "/api/time_entries/{id}",
            patch(update_time_entry_handler).delete(delete_time_entry_handler),
        )
        .with_state(state)
        .layer(axum::middleware::from_fn_with_state(gate_state, auth::gate))
        .layer(axum::middleware::from_fn(auth::security_headers))
}

async fn timer_get(State(state): State<Arc<AppState>>) -> Response {
    let conn = state.db.lock().unwrap();
    match db::active_timer(&conn) {
        Ok(entry) => Json(entry).into_response(),
        Err(e) => internal(e),
    }
}

async fn timer_start(
    State(state): State<Arc<AppState>>,
    Json(body): Json<TimerStartBody>,
) -> Response {
    let conn = state.db.lock().unwrap();
    match db::start_timer(&conn, &body.task_id) {
        Ok(Some(entry)) => Json(entry).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "task not found"),
        Err(e) => internal(e),
    }
}

async fn timer_stop(State(state): State<Arc<AppState>>) -> Response {
    let conn = state.db.lock().unwrap();
    match db::stop_timer(&conn) {
        Ok(entry) => Json(entry).into_response(),
        Err(e) => internal(e),
    }
}

async fn auto_move_handler(
    State(state): State<Arc<AppState>>,
    Json(body): Json<AutoMoveBody>,
) -> Response {
    let window = body.window_days.unwrap_or(0);
    if !(0..=30).contains(&window) {
        return err(StatusCode::BAD_REQUEST, "window_days must be 0..30");
    }
    let threshold = (chrono::Local::now().date_naive() + chrono::Duration::days(window))
        .format("%Y-%m-%d")
        .to_string();
    let conn = state.db.lock().unwrap();
    match db::auto_move_due_tasks(&conn, &threshold) {
        Ok(moved) => Json(json!({ "moved": moved })).into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct TimeTotalsQuery {
    task_id: Option<String>,
}

fn local_lan_ip() -> Option<std::net::IpAddr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    // UDP connect does not send packets; it only picks the outgoing interface.
    sock.connect("192.0.2.1:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        None
    } else {
        Some(ip)
    }
}

async fn onboarding_handler(
    State(state): State<Arc<AppState>>,
    Extension(loopback): Extension<crate::auth::DirectLoopback>,
) -> Response {
    if state.auth_token.is_none() {
        return Json(json!({
            "phone_enabled": false,
            "base_url": null,
            "pair_url": null,
            "qr_svg": null
        }))
        .into_response();
    }
    if !loopback.0 {
        return err(
            StatusCode::FORBIDDEN,
            "phone pairing is only available in Settings on the desktop",
        );
    }
    let port = state
        .bind_addr
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .unwrap_or(3000);
    let bound_loopback = state.bind_addr.starts_with("127.")
        || state.bind_addr.starts_with("[::1]")
        || state.bind_addr.starts_with("localhost");
    let ip = if bound_loopback { None } else { local_lan_ip() };
    let base_url = ip.map(|ip| format!("http://{ip}:{port}"));
    let pair_url = base_url.as_ref().map(|base| {
        let code = state.new_pairing_code();
        format!("{base}/login?pair={code}")
    });
    let qr_svg = pair_url.as_ref().and_then(|url| {
        qrcode::QrCode::new(url.as_bytes())
            .ok()
            .map(|code| {
                let raw = code
                    .render::<qrcode::render::svg::Color>()
                    .min_dimensions(180, 180)
                    .quiet_zone(true)
                    .build();
                match raw.find("<svg") {
                    Some(i) => raw[i..].to_string(),
                    None => raw,
                }
            })
    });
    Json(json!({
        "phone_enabled": true,
        "base_url": base_url,
        "pair_url": pair_url,
        "qr_svg": qr_svg
    }))
    .into_response()
}

async fn time_totals_handler(
    State(state): State<Arc<AppState>>,
    Query(q): Query<TimeTotalsQuery>,
) -> Response {
    let conn = state.db.lock().unwrap();
    match db::time_totals(&conn, q.task_id.as_deref(), chrono::Utc::now()) {
        Ok(t) => Json(t).into_response(),
        Err(e) => internal(e),
    }
}

async fn list_time_entries_handler(State(state): State<Arc<AppState>>) -> Response {
    let conn = state.db.lock().unwrap();
    match db::list_time_entries(&conn, 30) {
        Ok(entries) => Json(entries).into_response(),
        Err(e) => internal(e),
    }
}

async fn add_time_handler(
    State(state): State<Arc<AppState>>,
    AxumPath(task_id): AxumPath<String>,
    Json(body): Json<TimeBody>,
) -> Response {
    if let Err(r) = validate_seconds(body.seconds) {
        return r;
    }
    let conn = state.db.lock().unwrap();
    match db::create_manual_time(&conn, &task_id, body.seconds) {
        Ok(Some(entry)) => (StatusCode::CREATED, Json(entry)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "task not found"),
        Err(e) => internal(e),
    }
}

async fn update_time_entry_handler(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<TimeBody>,
) -> Response {
    if let Err(r) = validate_seconds(body.seconds) {
        return r;
    }
    let conn = state.db.lock().unwrap();
    match db::update_time_entry_seconds(&conn, &id, body.seconds) {
        Ok(Some(entry)) => Json(entry).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "time entry not found"),
        Err(e) => internal(e),
    }
}

async fn delete_time_entry_handler(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let conn = state.db.lock().unwrap();
    match db::delete_time_entry(&conn, &id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, "time entry not found"),
        Err(e) => internal(e),
    }
}

async fn list_backups_handler(State(state): State<Arc<AppState>>) -> Response {
    let dir = &state.backup_dir;
    let mut backups: Vec<(String, u64, u64)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let filename = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) if n.starts_with("tetrad-") && n.ends_with(".db") => n.to_string(),
                _ => continue,
            };
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            backups.push((filename, meta.len(), modified));
        }
    }
    backups.sort_by(|a, b| b.0.cmp(&a.0));
    let list: Vec<serde_json::Value> = backups
        .into_iter()
        .map(|(filename, size, modified)| {
            json!({
                "filename": filename,
                "path": dir.join(&filename).to_string_lossy(),
                "size": size,
                "modified": modified,
            })
        })
        .collect();
    let display_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
    Json(json!({
        "dir": display_dir.to_string_lossy(),
        "keep": 14,
        "every_hours": 12,
        "backups": list,
    }))
    .into_response()
}

async fn backup_handler(State(state): State<Arc<AppState>>) -> Response {
    let conn = state.db.lock().unwrap();
    match db::backup_database(&conn, &state.backup_dir, 14) {
        Ok(path) => {
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("backup.db")
                .to_string();
            Json(json!({ "path": path.to_string_lossy(), "filename": filename })).into_response()
        }
        Err(e) => internal(e),
    }
}

async fn usage_handler(
    State(state): State<Arc<AppState>>,
    Json(body): Json<UsageBody>,
) -> Response {
    let event = body.event.trim();
    if !USAGE_EVENTS.contains(&event) {
        return err(StatusCode::BAD_REQUEST, "unknown usage event");
    }
    let conn = state.db.lock().unwrap();
    match db::log_usage(&conn, event) {
        Ok(()) => (StatusCode::NO_CONTENT).into_response(),
        Err(e) => internal(e),
    }
}

async fn weekly_review_get(
    State(state): State<Arc<AppState>>,
    AxumPath(week_start): AxumPath<String>,
) -> Response {
    if NaiveDate::parse_from_str(&week_start, "%Y-%m-%d").is_err() {
        return err(StatusCode::BAD_REQUEST, "week_start must be YYYY-MM-DD");
    }
    let conn = state.db.lock().unwrap();
    match db::get_weekly_review(&conn, &week_start) {
        Ok(Some(json)) => {
            let state_val: serde_json::Value =
                serde_json::from_str(&json).unwrap_or_else(|_| json!({}));
            Json(json!({ "week_start": week_start, "state": state_val })).into_response()
        }
        Ok(None) => Json(json!({ "week_start": week_start, "state": {} })).into_response(),
        Err(e) => internal(e),
    }
}

async fn weekly_review_put(
    State(state): State<Arc<AppState>>,
    AxumPath(week_start): AxumPath<String>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    if NaiveDate::parse_from_str(&week_start, "%Y-%m-%d").is_err() {
        return err(StatusCode::BAD_REQUEST, "week_start must be YYYY-MM-DD");
    }
    if !body.is_object() {
        return err(StatusCode::BAD_REQUEST, "body must be a JSON object");
    }
    let conn = state.db.lock().unwrap();
    match db::save_weekly_review(&conn, &week_start, &body.to_string()) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => internal(e),
    }
}

async fn restore_task_handler(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let conn = state.db.lock().unwrap();
    match db::restore_task(&conn, &id) {
        Ok(Some(task)) => Json(task).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "task not found"),
        Err(e) => internal(e),
    }
}

async fn stats_handler(State(state): State<Arc<AppState>>) -> Response {
    let conn = state.db.lock().unwrap();
    match stats::compute(&conn) {
        Ok(s) => Json(s).into_response(),
        Err(e) => internal(e),
    }
}

async fn create_subtask_handler(
    State(state): State<Arc<AppState>>,
    AxumPath(task_id): AxumPath<String>,
    Json(body): Json<SubtaskBody>,
) -> Response {
    let title = body.title.trim().to_string();
    if title.is_empty() {
        return err(StatusCode::BAD_REQUEST, "title is required");
    }
    let conn = state.db.lock().unwrap();
    match db::create_subtask(&conn, &task_id, &title) {
        Ok(Some(s)) => (StatusCode::CREATED, Json(s)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "task not found"),
        Err(e) => internal(e),
    }
}

async fn update_subtask_handler(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(patch): Json<SubtaskPatch>,
) -> Response {
    let title = match patch.title {
        Some(t) => {
            let t = t.trim().to_string();
            if t.is_empty() {
                return err(StatusCode::BAD_REQUEST, "title is required");
            }
            Some(t)
        }
        None => None,
    };
    let conn = state.db.lock().unwrap();
    let mut updated = match db::update_subtask(&conn, &id, title, patch.done) {
        Ok(Some(s)) => s,
        Ok(None) => return err(StatusCode::NOT_FOUND, "subtask not found"),
        Err(e) => return internal(e),
    };
    if let Some(position) = patch.position {
        match db::set_subtask_position(&conn, &id, position) {
            Ok(Some(s)) => updated = s,
            Ok(None) => return err(StatusCode::NOT_FOUND, "subtask not found"),
            Err(e) => return internal(e),
        }
    }
    Json(updated).into_response()
}

async fn delete_subtask_handler(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let conn = state.db.lock().unwrap();
    match db::delete_subtask(&conn, &id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, "subtask not found"),
        Err(e) => internal(e),
    }
}

async fn import_tasks(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ImportTasksBody>,
) -> Response {
    let mut items = Vec::with_capacity(body.items.len());
    for mut item in body.items {
        item.title = item.title.trim().to_string();
        if item.title.is_empty() {
            return err(StatusCode::BAD_REQUEST, "task title is required");
        }
        if let Some(d) = &item.due_date {
            let d = d.trim();
            if d.is_empty() {
                item.due_date = None;
            } else if NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err() {
                return err(StatusCode::BAD_REQUEST, "due_date must be YYYY-MM-DD");
            } else {
                item.due_date = Some(d.to_string());
            }
        }
        item.due_time = match clean_due_time(item.due_time) {
            Ok(v) => v,
            Err(r) => return r,
        };
        let mut tags = Vec::with_capacity(item.tags.len());
        for tag in item.tags {
            let name = tag.trim().to_string();
            if name.is_empty() {
                return err(StatusCode::BAD_REQUEST, "tag name cannot be blank");
            }
            tags.push(name);
        }
        item.tags = tags;
        items.push(item);
    }
    let conn = state.db.lock().unwrap();
    match db::bulk_create_tasks(&conn, &items) {
        Ok(imported) => (StatusCode::CREATED, Json(json!({ "imported": imported }))).into_response(),
        Err(e) => internal(e),
    }
}

fn sync_error_response(e: SyncError) -> Response {
    match e {
        SyncError::Config(m) => err(StatusCode::BAD_REQUEST, &m),
        SyncError::Upstream(m) => err(StatusCode::BAD_GATEWAY, &m),
        SyncError::Internal(m) => internal(m),
    }
}

fn joplin_config_json(state: &AppState, conn: &Connection) -> serde_json::Value {
    let cfg = joplin::effective_config(conn, state.joplin.clone(), &state.config_dir);
    json!({
        "url": cfg.base_url,
        "notebook": cfg.notebook,
        "token_set": cfg.token.as_deref().map(|t| !t.trim().is_empty()).unwrap_or(false),
    })
}

async fn joplin_config_get(State(state): State<Arc<AppState>>) -> Response {
    let conn = state.db.lock().unwrap();
    Json(joplin_config_json(&state, &conn)).into_response()
}

#[derive(Deserialize)]
struct JoplinConfigBody {
    url: String,
    notebook: String,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    clear_token: bool,
}

async fn joplin_config_put(
    State(state): State<Arc<AppState>>,
    Json(body): Json<JoplinConfigBody>,
) -> Response {
    let url = body.url.trim().trim_end_matches('/').to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return err(StatusCode::BAD_REQUEST, "Joplin URL must start with http:// or https://");
    }
    let notebook = if body.notebook.trim().is_empty() {
        "Tetrad".to_string()
    } else {
        body.notebook.trim().to_string()
    };
    let token_path = state.config_dir.join("joplin-token");
    if body.clear_token {
        let _ = std::fs::remove_file(&token_path);
    } else if let Some(token) = body.token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        if let Err(e) = std::fs::create_dir_all(&state.config_dir) {
            return internal(e);
        }
        if let Err(e) = std::fs::write(&token_path, token) {
            return internal(e);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&token_path, std::fs::Permissions::from_mode(0o600));
        }
    }
    let conn = state.db.lock().unwrap();
    if let Err(e) = db::set_setting(&conn, "joplin_url", &url) {
        return internal(e);
    }
    if let Err(e) = db::set_setting(&conn, "joplin_notebook", &notebook) {
        return internal(e);
    }
    Json(joplin_config_json(&state, &conn)).into_response()
}

async fn joplin_test(State(state): State<Arc<AppState>>) -> Response {
    let cfg = {
        let conn = state.db.lock().unwrap();
        joplin::effective_config(&conn, state.joplin.clone(), &state.config_dir)
    };
    match tokio::task::spawn_blocking(move || joplin::test_connection(&cfg)).await {
        Ok(Ok(message)) => Json(json!({ "ok": true, "message": message })).into_response(),
        Ok(Err(e)) => sync_error_response(e),
        Err(e) => internal(e),
    }
}

async fn joplin_sync(State(state): State<Arc<AppState>>) -> Response {
    let cfg = {
        let conn = state.db.lock().unwrap();
        joplin::effective_config(&conn, state.joplin.clone(), &state.config_dir)
    };
    let fetch_cfg = cfg.clone();
    let fetched = tokio::task::spawn_blocking(move || joplin::fetch_notes(&fetch_cfg)).await;
    let notes = match fetched {
        Ok(Ok(notes)) => notes,
        Ok(Err(e)) => return sync_error_response(e),
        Err(e) => return internal(e),
    };
    let conn = state.db.lock().unwrap();
    match joplin::apply_notes(&conn, &cfg, &notes) {
        Ok(report) => Json(report).into_response(),
        Err(e) => sync_error_response(e),
    }
}

async fn index() -> Html<&'static str> {
    Html(include_str!("static/index.html"))
}

async fn app_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        include_str!("static/app.js"),
    )
}

async fn style_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("static/style.css"),
    )
}

async fn list_tasks(State(state): State<Arc<AppState>>) -> Response {
    let conn = state.db.lock().unwrap();
    match db::list_tasks(&conn) {
        Ok(tasks) => Json(tasks).into_response(),
        Err(e) => internal(e),
    }
}

async fn create_task(
    State(state): State<Arc<AppState>>,
    Json(mut new): Json<NewTask>,
) -> Response {
    new.title = new.title.trim().to_string();
    if new.title.is_empty() {
        return err(StatusCode::BAD_REQUEST, "title is required");
    }
    if let Some(d) = &new.due_date {
        let d = d.trim();
        new.due_date = if d.is_empty() { None } else { Some(d.to_string()) };
    }
    new.due_time = match clean_due_time(new.due_time) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let conn = state.db.lock().unwrap();
    match db::create_task(&conn, &new) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => internal(e),
    }
}

async fn update_task(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(mut patch): Json<TaskPatch>,
) -> Response {
    if let Some(title) = &patch.title {
        let trimmed = title.trim().to_string();
        if trimmed.is_empty() {
            return err(StatusCode::BAD_REQUEST, "title is required");
        }
        patch.title = Some(trimmed);
    }
    if let Some(Some(d)) = &patch.due_date {
        let d = d.trim();
        patch.due_date = Some(if d.is_empty() { None } else { Some(d.to_string()) });
    }
    if let Some(Some(t)) = &patch.due_time {
        match clean_due_time(Some(t.clone())) {
            Ok(cleaned) => patch.due_time = Some(cleaned),
            Err(r) => return r,
        }
    }
    if let Some(Some(note)) = &patch.completion_note {
        let trimmed = note.trim().to_string();
        patch.completion_note = Some(if trimmed.is_empty() { None } else { Some(trimmed) });
    }
    if let Some(Some(outcome)) = &patch.completion_outcome {
        match clean_outcome(Some(outcome.clone())) {
            Ok(v) => patch.completion_outcome = Some(v),
            Err(r) => return r,
        }
    }
    if let Some(Some(status)) = &patch.work_status {
        let s = status.trim();
        if s.is_empty() {
            patch.work_status = Some(None);
        } else if ["too_big", "paused", "dropped"].contains(&s) {
            patch.work_status = Some(Some(s.to_string()));
        } else {
            return err(StatusCode::BAD_REQUEST, "invalid work_status");
        }
    }
    if let Some(Some(note)) = &patch.status_note {
        let t = note.trim().to_string();
        patch.status_note = Some(if t.is_empty() { None } else { Some(t) });
    }
    if let Some(Some(date)) = &patch.committed_for {
        let d = date.trim();
        if d.is_empty() {
            patch.committed_for = Some(None);
        } else if NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err() {
            return err(StatusCode::BAD_REQUEST, "committed_for must be YYYY-MM-DD");
        } else {
            patch.committed_for = Some(Some(d.to_string()));
        }
    }
    let conn = state.db.lock().unwrap();
    let existing = match db::get_task(&conn, &id) {
        Ok(Some(t)) => t,
        Ok(None) => return err(StatusCode::NOT_FOUND, "task not found"),
        Err(e) => return internal(e),
    };
    let final_status = patch
        .work_status
        .as_ref()
        .map(|v| v.clone().unwrap_or_default())
        .unwrap_or_else(|| existing.work_status.clone());
    let final_note = patch
        .status_note
        .as_ref()
        .cloned()
        .unwrap_or_else(|| existing.status_note.clone());
    if matches!(final_status.as_str(), "paused")
        && final_note.as_deref().unwrap_or("").trim().is_empty()
    {
        return err(
            StatusCode::BAD_REQUEST,
            "status note is required for paused",
        );
    }
    if final_status.is_empty() && patch.status_note.is_none() {
        patch.status_note = Some(None);
    }
    let final_completed = patch.completed.unwrap_or(existing.completed);
    if final_completed && matches!(final_status.as_str(), "too_big" | "paused" | "dropped") {
        // Completing a task automatically clears any active work status/note.
        patch.work_status = Some(None);
        patch.status_note = Some(None);
    }
    match db::update_task(&conn, &id, &patch) {
        Ok(Some(task)) => Json(task).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "task not found"),
        Err(e) => internal(e),
    }
}

async fn delete_task(State(state): State<Arc<AppState>>, AxumPath(id): AxumPath<String>) -> Response {
    let conn = state.db.lock().unwrap();
    match db::delete_task(&conn, &id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, "task not found"),
        Err(e) => internal(e),
    }
}

async fn bulk_tags(
    State(state): State<Arc<AppState>>,
    Json(body): Json<BulkTagBody>,
) -> Response {
    let add = match body.action.as_str() {
        "add" => true,
        "remove" => false,
        _ => return err(StatusCode::BAD_REQUEST, "action must be add or remove"),
    };
    let conn = state.db.lock().unwrap();
    match db::tag_exists(&conn, &body.tag_id) {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::NOT_FOUND, "tag not found"),
        Err(e) => return internal(e),
    }
    match db::bulk_tag(&conn, &body.task_ids, &body.tag_id, add) {
        Ok(updated) => Json(json!({ "updated": updated })).into_response(),
        Err(e) => internal(e),
    }
}

async fn list_tags(State(state): State<Arc<AppState>>) -> Response {
    let conn = state.db.lock().unwrap();
    match db::list_tags(&conn) {
        Ok(tags) => Json(tags).into_response(),
        Err(e) => internal(e),
    }
}

async fn create_tag(State(state): State<Arc<AppState>>, Json(body): Json<TagBody>) -> Response {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return err(StatusCode::BAD_REQUEST, "name is required");
    }
    let conn = state.db.lock().unwrap();
    match db::create_tag(&conn, &name) {
        Ok(tag) => (StatusCode::CREATED, Json(tag)).into_response(),
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            err(StatusCode::CONFLICT, "tag already exists")
        }
        Err(e) => internal(e),
    }
}

async fn rename_tag(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<TagBody>,
) -> Response {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return err(StatusCode::BAD_REQUEST, "name is required");
    }
    let conn = state.db.lock().unwrap();
    match db::rename_tag(&conn, &id, &name) {
        Ok(Some(tag)) => Json(tag).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "tag not found"),
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            err(StatusCode::CONFLICT, "tag already exists")
        }
        Err(e) => internal(e),
    }
}

async fn delete_tag(State(state): State<Arc<AppState>>, AxumPath(id): AxumPath<String>) -> Response {
    let conn = state.db.lock().unwrap();
    match db::delete_tag(&conn, &id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, "tag not found"),
        Err(e) => internal(e),
    }
}
