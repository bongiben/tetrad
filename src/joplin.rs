use chrono::{DateTime, Local, TimeZone, Utc};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fmt;
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct JoplinConfig {
    pub base_url: String,
    pub token: Option<String>,
    pub notebook: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SyncReport {
    pub notebook: String,
    pub added: usize,
    pub updated: usize,
    pub unlinked: usize,
}

#[derive(Debug)]
pub enum SyncError {
    Config(String),
    Upstream(String),
    Internal(String),
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SyncError::Config(m) | SyncError::Upstream(m) | SyncError::Internal(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for SyncError {}

impl JoplinConfig {
    pub fn from_env() -> Self {
        let base_url = std::env::var("JOPLIN_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "http://127.0.0.1:41184".to_string())
            .trim_end_matches('/')
            .to_string();
        let token = std::env::var("JOPLIN_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let home = std::env::var("HOME").ok()?;
                let path = std::path::PathBuf::from(home)
                    .join(".config/tetrad/joplin-token");
                std::fs::read_to_string(path)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });
        let notebook = std::env::var("JOPLIN_NOTEBOOK")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Tetrad".to_string());
        JoplinConfig {
            base_url,
            token,
            notebook,
        }
    }
}

pub fn effective_config(
    conn: &Connection,
    fallback: JoplinConfig,
    config_dir: &std::path::Path,
) -> JoplinConfig {
    let mut cfg = fallback;
    if let Ok(Some(url)) = crate::db::get_setting(conn, "joplin_url") {
        if !url.trim().is_empty() {
            cfg.base_url = url.trim().trim_end_matches('/').to_string();
        }
    }
    if let Ok(Some(notebook)) = crate::db::get_setting(conn, "joplin_notebook") {
        if !notebook.trim().is_empty() {
            cfg.notebook = notebook.trim().to_string();
        }
    }
    let token_path = config_dir.join("joplin-token");
    if let Ok(token) = std::fs::read_to_string(token_path) {
        let token = token.trim().to_string();
        if !token.is_empty() {
            cfg.token = Some(token);
        }
    }
    cfg
}

pub fn joplin_token(cfg: &JoplinConfig) -> Result<String, SyncError> {
    cfg.token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            SyncError::Config(
                "Joplin token not configured (set it in Settings → Joplin sync, JOPLIN_TOKEN or ~/.config/tetrad/joplin-token)".into(),
            )
        })
}

pub fn test_connection(cfg: &JoplinConfig) -> Result<String, SyncError> {
    let token = joplin_token(cfg)?;
    let base = cfg.base_url.trim_end_matches('/');
    let folders = get_json(&format!(
        "{base}/folders?token={token}&fields=id,title&limit=100"
    ))?;
    let found = items(&folders)
        .iter()
        .any(|f| f.get("title").and_then(|t| t.as_str()) == Some(cfg.notebook.as_str()));
    if found {
        Ok(format!("Connected. Found notebook '{}'.", cfg.notebook))
    } else {
        Err(SyncError::Config(format!(
            "Connected, but notebook '{}' was not found in Joplin.",
            cfg.notebook
        )))
    }
}

pub fn map_note_tags(tags: &[String]) -> (Option<(bool, bool)>, Vec<String>) {
    let mut quadrant = None;
    let mut rest = Vec::new();
    for raw in tags {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        match t.to_ascii_lowercase().as_str() {
            "do-now" => quadrant = Some((true, true)),
            "schedule" => quadrant = Some((false, true)),
            "batch" => quadrant = Some((true, false)),
            "drop" => quadrant = Some((false, false)),
            _ => rest.push(t.to_string()),
        }
    }
    (quadrant, rest)
}

pub fn epoch_ms_to_date(ms: f64) -> Option<String> {
    if ms <= 0.0 {
        return None;
    }
    Local
        .timestamp_opt((ms / 1000.0) as i64, 0)
        .single()
        .map(|d| d.format("%Y-%m-%d").to_string())
}

fn epoch_ms_to_iso(ms: f64) -> Option<String> {
    if ms <= 0.0 {
        return None;
    }
    DateTime::from_timestamp((ms / 1000.0) as i64, 0).map(|d| d.to_rfc3339())
}

fn int(e: impl std::fmt::Display) -> SyncError {
    SyncError::Internal(e.to_string())
}

fn get_json(url: &str) -> Result<Value, SyncError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .build();
    let resp = match agent.get(url).call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, _)) => {
            return Err(if code == 401 || code == 403 {
                SyncError::Config(format!(
                    "Joplin token rejected (HTTP {code}) — check JOPLIN_TOKEN or ~/.config/tetrad/joplin-token"
                ))
            } else {
                SyncError::Upstream(format!("Joplin API returned HTTP {code}"))
            });
        }
        Err(ureq::Error::Transport(_)) => {
            return Err(SyncError::Upstream(
                "Joplin connection failed — is Joplin running with Web Clipper enabled?".into(),
            ));
        }
    };
    if !(200..300).contains(&resp.status()) {
        return Err(SyncError::Upstream(format!(
            "Joplin API returned HTTP {}",
            resp.status()
        )));
    }
    resp.into_json::<Value>()
        .map_err(|e| SyncError::Upstream(format!("Joplin API returned invalid JSON: {e}")))
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

fn num_of(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(0.0)
}

fn items(v: &Value) -> Vec<Value> {
    if let Some(arr) = v.as_array() {
        arr.clone()
    } else if let Some(arr) = v.get("items").and_then(|x| x.as_array()) {
        arr.clone()
    } else {
        Vec::new()
    }
}

pub fn control_tag(tags: &[String]) -> Option<String> {
    for raw in tags {
        let t = raw.trim().to_ascii_lowercase();
        if matches!(t.as_str(), "do-now" | "schedule" | "batch" | "drop") {
            return Some(t);
        }
    }
    None
}

pub fn parse_subtasks(body: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for line in body.lines() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) else {
            continue;
        };
        let rest = rest.trim_start();
        let (done, after) = if let Some(r) = rest.strip_prefix("[ ]") {
            (false, r)
        } else if let Some(r) = rest
            .strip_prefix("[x]")
            .or_else(|| rest.strip_prefix("[X]"))
        {
            (true, r)
        } else {
            continue;
        };
        let title = after.trim();
        if !title.is_empty() {
            out.push((title.to_string(), done));
        }
    }
    out
}

fn replace_tags(conn: &Connection, task_id: &str, tag_names: &[String]) -> Result<(), SyncError> {
    conn.execute(
        "DELETE FROM task_tags WHERE task_id = ?1 AND source = 'joplin'",
        params![task_id],
    )
    .map_err(int)?;
    for raw in tag_names {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        let tag = crate::db::get_or_create_tag(conn, name).map_err(int)?;
        conn.execute(
            "INSERT INTO task_tags (task_id, tag_id, source) VALUES (?1, ?2, 'joplin')
             ON CONFLICT(task_id, tag_id) DO NOTHING",
            params![task_id, tag.id],
        )
        .map_err(int)?;
    }
    Ok(())
}

pub struct RemoteNote {
    id: String,
    title: String,
    body: String,
    todo_due: f64,
    todo_completed: f64,
    tags: Vec<String>,
}

pub fn sync_joplin(conn: &Connection, cfg: &JoplinConfig) -> Result<SyncReport, SyncError> {
    let notes = fetch_notes(cfg)?;
    apply_notes(conn, cfg, &notes)
}

pub fn fetch_notes(cfg: &JoplinConfig) -> Result<Vec<RemoteNote>, SyncError> {
    let token = joplin_token(cfg)?;
    let base = cfg.base_url.trim_end_matches('/');

    let folders_val = get_json(&format!(
        "{base}/folders?token={token}&fields=id,title&limit=100"
    ))?;
    let folder_id = items(&folders_val)
        .iter()
        .find(|f| f.get("title").and_then(|t| t.as_str()) == Some(cfg.notebook.as_str()))
        .and_then(|f| f.get("id").and_then(|v| v.as_str()))
        .map(str::to_string)
        .ok_or_else(|| {
            SyncError::Config(format!(
                "Joplin notebook '{}' not found — create it in Joplin first",
                cfg.notebook
            ))
        })?;

    let mut raw_notes: Vec<Value> = Vec::new();
    let mut page = 1usize;
    loop {
        let arr = get_json(&format!(
            "{base}/notes?token={token}&fields=id,parent_id,title,body,todo_due,todo_completed,updated_time&limit=100&page={page}"
        ))?;
        let page_items = items(&arr);
        let len = page_items.len();
        for n in page_items {
            if str_of(&n, "parent_id") == folder_id {
                raw_notes.push(n);
            }
        }
        if len < 100 {
            break;
        }
        page += 1;
    }

    let mut notes: Vec<RemoteNote> = Vec::new();
    for n in raw_notes {
        let id = str_of(&n, "id");
        if id.is_empty() {
            continue;
        }
        let tag_val = get_json(&format!(
            "{base}/notes/{id}/tags?token={token}&fields=id,title&limit=100"
        ))?;
        let tags = items(&tag_val)
            .iter()
            .filter_map(|t| t.get("title").and_then(|x| x.as_str()).map(str::to_string))
            .collect();
        notes.push(RemoteNote {
            id,
            title: str_of(&n, "title"),
            body: str_of(&n, "body"),
            todo_due: num_of(&n, "todo_due"),
            todo_completed: num_of(&n, "todo_completed"),
            tags,
        });
    }

    Ok(notes)
}

pub fn apply_notes(
    conn: &Connection,
    cfg: &JoplinConfig,
    notes: &[RemoteNote],
) -> Result<SyncReport, SyncError> {
    let tx = conn.unchecked_transaction().map_err(int)?;
    let ts = Utc::now().to_rfc3339();
    let linked: Vec<(String, String, Option<String>)> = {
        let mut stmt = tx
            .prepare("SELECT id, joplin_note_id, joplin_quadrant_tag FROM tasks WHERE joplin_note_id IS NOT NULL")
            .map_err(int)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
        let out = rows
            .map_err(int)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(int)?;
        out
    };

    let mut seen: HashSet<String> = HashSet::new();
    let (mut added, mut updated) = (0usize, 0usize);

    for note in notes {
        seen.insert(note.id.clone());
        let (quadrant, tag_names) = map_note_tags(&note.tags);
        let title = if note.title.trim().is_empty() {
            "(untitled)".to_string()
        } else {
            note.title.trim().to_string()
        };
        let due = epoch_ms_to_date(note.todo_due);
        let control = control_tag(&note.tags);
        let existing = linked
            .iter()
            .find(|(_, jid, _)| jid == &note.id)
            .map(|(id, _, stored)| (id.clone(), stored.clone()));
        if let Some((task_id, stored_tag)) = existing {
            tx.execute(
                "UPDATE tasks SET title = ?1, notes = ?2, due_date = ?3, updated_at = ?4 WHERE id = ?5",
                params![title, note.body, due, ts, task_id],
            )
            .map_err(int)?;
            match &control {
                Some(tag) => {
                    let same = stored_tag
                        .as_deref()
                        .map(|s| s.eq_ignore_ascii_case(tag))
                        .unwrap_or(false);
                    if !same {
                        let (urgent, important) = quadrant.unwrap_or((false, true));
                        tx.execute(
                            "UPDATE tasks SET is_urgent = ?1, is_important = ?2, joplin_quadrant_tag = ?3 WHERE id = ?4",
                            params![urgent as i64, important as i64, tag, task_id],
                        )
                        .map_err(int)?;
                    }
                }
                None => {
                    if stored_tag.is_some() {
                        tx.execute(
                            "UPDATE tasks SET joplin_quadrant_tag = NULL WHERE id = ?1",
                            params![task_id],
                        )
                        .map_err(int)?;
                    }
                }
            }
            replace_tags(&tx, &task_id, &tag_names)?;
            updated += 1;
        } else {
            let (urgent, important) = quadrant.unwrap_or((false, true));
            let id = Uuid::new_v4().to_string();
            let completed_at = if note.todo_completed > 0.0 {
                epoch_ms_to_iso(note.todo_completed).or_else(|| Some(ts.clone()))
            } else {
                None
            };
            tx.execute(
                "INSERT INTO tasks (id, title, notes, is_urgent, is_important, due_date, completed_at, created_at, updated_at, source_uuid, joplin_note_id, position, joplin_quadrant_tag)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, (SELECT COALESCE(MAX(position)+1,0) FROM tasks), ?11)",
                params![
                    id,
                    title,
                    note.body,
                    urgent as i64,
                    important as i64,
                    due,
                    completed_at,
                    ts,
                    ts,
                    note.id,
                    control.as_deref()
                ],
            )
            .map_err(int)?;
            for (pos, (stitle, sdone)) in parse_subtasks(&note.body).into_iter().enumerate() {
                let sid = Uuid::new_v4().to_string();
                let scompleted = if sdone { Some(ts.clone()) } else { None };
                tx.execute(
                    "INSERT INTO subtasks (id, task_id, title, done, position, created_at, completed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![sid, id, stitle, sdone as i64, pos as i64, ts, scompleted],
                )
                .map_err(int)?;
            }
            crate::db::log_event(&tx, &id, "created", "").map_err(int)?;
            if completed_at.is_some() {
                crate::db::log_event(&tx, &id, "completed", "").map_err(int)?;
            }
            replace_tags(&tx, &id, &tag_names)?;
            added += 1;
        }
    }

    let mut unlinked = 0usize;
    for (task_id, jid, _) in &linked {
        if !seen.contains(jid) {
            tx.execute(
                "UPDATE tasks SET joplin_note_id = NULL, updated_at = ?1 WHERE id = ?2",
                params![ts, task_id],
            )
            .map_err(int)?;
            unlinked += 1;
        }
    }

    tx.commit().map_err(int)?;
    Ok(SyncReport {
        notebook: cfg.notebook.clone(),
        added,
        updated,
        unlinked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use axum::extract::{Path as AxumPath, Query, State};
    use axum::http::Method;
    use axum::routing::{any, get};
    use axum::{Json, Router};
    use serde_json::{json, Value};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use tokio::net::TcpListener;

    #[derive(Default)]
    struct MockState {
        folders: Vec<Value>,
        notes: Vec<Value>,
        tags: HashMap<String, Vec<Value>>,
        methods: Vec<String>,
    }

    async fn mock_folders(State(state): State<Arc<Mutex<MockState>>>) -> Json<Value> {
        let mut s = state.lock().unwrap();
        s.methods.push("GET".into());
        Json(json!({"items": s.folders.clone(), "has_more": false}))
    }

    async fn mock_notes(
        State(state): State<Arc<Mutex<MockState>>>,
        Query(q): Query<HashMap<String, String>>,
    ) -> Json<Value> {
        let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
        let mut s = state.lock().unwrap();
        s.methods.push("GET".into());
        let list = if page == 1 { s.notes.clone() } else { vec![] };
        Json(json!({"items": list, "has_more": false}))
    }

    async fn mock_note_tags(
        State(state): State<Arc<Mutex<MockState>>>,
        AxumPath(id): AxumPath<String>,
    ) -> Json<Value> {
        let mut s = state.lock().unwrap();
        s.methods.push("GET".into());
        let list = s.tags.get(&id).cloned().unwrap_or_default();
        Json(json!({"items": list, "has_more": false}))
    }

    async fn mock_fallback(
        State(state): State<Arc<Mutex<MockState>>>,
        method: Method,
    ) -> (axum::http::StatusCode, &'static str) {
        state.lock().unwrap().methods.push(method.to_string());
        (axum::http::StatusCode::NOT_FOUND, "not found")
    }

    async fn start_mock(state: Arc<Mutex<MockState>>) -> String {
        let app = Router::new()
            .route("/folders", get(mock_folders))
            .route("/notes", get(mock_notes))
            .route("/notes/{id}/tags", get(mock_note_tags))
            .fallback(any(mock_fallback))
            .with_state(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }

    fn cfg(base_url: &str) -> JoplinConfig {
        JoplinConfig {
            base_url: base_url.into(),
            token: Some("test-token".into()),
            notebook: "Tetrad".into(),
        }
    }

    #[test]
    fn maps_note_tags_and_due_dates() {
        assert_eq!(
            map_note_tags(&["DO-NOW".into(), "work".into(), "Home".into()]),
            (Some((true, true)), vec!["work".to_string(), "Home".to_string()])
        );
        assert_eq!(
            map_note_tags(&["schedule".into()]),
            (Some((false, true)), vec![])
        );
        assert_eq!(
            map_note_tags(&["batch".into()]),
            (Some((true, false)), vec![])
        );
        assert_eq!(
            map_note_tags(&["drop".into()]),
            (Some((false, false)), vec![])
        );
        assert_eq!(
            map_note_tags(&["work".into()]),
            (None, vec!["work".to_string()])
        );
        assert_eq!(
            epoch_ms_to_date(1798718400000.0).as_deref(),
            Some("2026-12-31")
        );
        assert_eq!(epoch_ms_to_date(0.0), None);
    }

    #[test]
    fn parses_checkbox_subtasks() {
        let body = "Intro\n- [ ] step one\n* [x] step two\n- [X] Upper\n- normal\n  - [ ] indented";
        assert_eq!(
            parse_subtasks(body),
            vec![
                ("step one".to_string(), false),
                ("step two".to_string(), true),
                ("Upper".to_string(), true),
                ("indented".to_string(), false),
            ]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn syncs_subtasks_and_preserves_local_tags() {
        let state = Arc::new(Mutex::new(MockState {
            folders: vec![json!({"id": "f1", "title": "Tetrad"})],
            notes: vec![json!({
                "id": "N9", "parent_id": "f1", "title": "Subtasks note",
                "body": "- [ ] step one\n- [x] step two\nsome text",
                "todo_due": 0, "todo_completed": 0
            })],
            tags: HashMap::from([(
                "N9".to_string(),
                vec![json!({"id": "t1", "title": "work"})],
            )]),
            methods: vec![],
        }));
        let base = start_mock(state.clone()).await;
        let conn = Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();

        let r = sync_joplin(&conn, &cfg(&base)).unwrap();
        assert_eq!(r.added, 1);
        let tasks = db::list_tasks(&conn).unwrap();
        let t = &tasks[0];
        assert_eq!(t.subtasks.len(), 2);
        assert_eq!(t.subtasks[0].title, "step one");
        assert!(!t.subtasks[0].done);
        assert_eq!(t.subtasks[1].title, "step two");
        assert!(t.subtasks[1].done);
        assert!(t.subtasks[1].completed_at.is_some());
        assert_eq!(
            t.tags.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            vec!["work"]
        );

        db::update_subtask(&conn, &t.subtasks[0].id, None, Some(true)).unwrap();
        let local_tag = db::create_tag(&conn, "local-tag").unwrap();
        db::bulk_tag(&conn, &[t.id.clone()], &local_tag.id, true).unwrap();
        let shared_tag = db::create_tag(&conn, "home").unwrap();
        db::bulk_tag(&conn, &[t.id.clone()], &shared_tag.id, true).unwrap();

        {
            let mut s = state.lock().unwrap();
            s.notes[0]["title"] = json!("Subtasks note v2");
            s.notes[0]["body"] = json!("- [ ] changed step");
            s.tags.insert(
                "N9".into(),
                vec![json!({"id": "t2", "title": "home"})],
            );
        }
        let r2 = sync_joplin(&conn, &cfg(&base)).unwrap();
        assert_eq!(r2.updated, 1);
        let tasks = db::list_tasks(&conn).unwrap();
        let t = &tasks[0];
        assert_eq!(t.title, "Subtasks note v2");
        assert_eq!(t.subtasks.len(), 2);
        assert_eq!(t.subtasks[0].title, "step one");
        assert!(t.subtasks[0].done);
        assert_eq!(t.subtasks[1].title, "step two");
        let names: Vec<&str> = t.tags.iter().map(|g| g.name.as_str()).collect();
        assert!(names.contains(&"home"));
        assert!(names.contains(&"local-tag"));
        assert!(!names.contains(&"work"));
        let home_source: String = conn
            .query_row(
                "SELECT tt.source FROM task_tags tt JOIN tags g ON g.id = tt.tag_id
                 WHERE tt.task_id = ?1 AND g.name = 'home'",
                params![t.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(home_source, "local");

        {
            let mut s = state.lock().unwrap();
            s.tags.insert("N9".into(), vec![]);
        }
        let r3 = sync_joplin(&conn, &cfg(&base)).unwrap();
        assert_eq!(r3.updated, 1);
        let tasks = db::list_tasks(&conn).unwrap();
        let names: Vec<&str> = tasks[0].tags.iter().map(|g| g.name.as_str()).collect();
        assert!(names.contains(&"home"));
        assert!(names.contains(&"local-tag"));
        let methods = state.lock().unwrap().methods.clone();
        assert!(methods.iter().all(|m| m == "GET"));
    }

    #[test]
    fn reads_array_and_items_envelope() {
        assert_eq!(items(&json!([{"id": "a"}, {"id": "b"}])).len(), 2);
        assert_eq!(items(&json!({"items": [{"id": "a"}]})).len(), 1);
        assert!(items(&json!({})).is_empty());
    }

    #[test]
    fn missing_token_is_config_error() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();
        let c = JoplinConfig {
            base_url: "http://127.0.0.1:1".into(),
            token: None,
            notebook: "Tetrad".into(),
        };
        let err = sync_joplin(&conn, &c).unwrap_err();
        assert!(matches!(err, SyncError::Config(_)), "got {err:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn syncs_adds_updates_and_unlinks_without_writing_to_joplin() {
        let state = Arc::new(Mutex::new(MockState {
            folders: vec![json!({"id": "f1", "title": "Tetrad"})],
            notes: vec![
                json!({
                    "id": "N1", "parent_id": "f1", "title": "From Joplin",
                    "body": "body text", "todo_due": 1798718400000.0, "todo_completed": 0
                }),
                json!({
                    "id": "N2", "parent_id": "other", "title": "Ignored",
                    "body": "no", "todo_due": 0, "todo_completed": 0
                }),
            ],
            tags: HashMap::from([(
                "N1".to_string(),
                vec![json!({"id": "t1", "title": "do-now"}), json!({"id": "t2", "title": "work"})],
            )]),
            methods: vec![],
        }));
        let base = start_mock(state.clone()).await;
        let conn = Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();

        let r1 = sync_joplin(&conn, &cfg(&base)).unwrap();
        assert_eq!(
            r1,
            SyncReport { notebook: "Tetrad".into(), added: 1, updated: 0, unlinked: 0 }
        );
        let tasks = db::list_tasks(&conn).unwrap();
        assert_eq!(tasks.len(), 1);
        let t = &tasks[0];
        assert_eq!(t.title, "From Joplin");
        assert_eq!(t.notes, "body text");
        assert_eq!(t.due_date.as_deref(), Some("2026-12-31"));
        assert!(t.is_urgent && t.is_important);
        assert_eq!(
            t.tags.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            vec!["work"]
        );
        assert_eq!(t.joplin_note_id.as_deref(), Some("N1"));
        assert!(!t.completed);

        db::update_task(
            &conn,
            &t.id,
            &db::TaskPatch { completed: Some(true), ..Default::default() },
        )
        .unwrap();
        {
            let mut s = state.lock().unwrap();
            s.notes[0]["title"] = json!("From Joplin v2");
            s.tags.insert(
                "N1".into(),
                vec![
                    json!({"id": "t2", "title": "work"}),
                    json!({"id": "t3", "title": "home"}),
                ],
            );
        }
        let r2 = sync_joplin(&conn, &cfg(&base)).unwrap();
        assert_eq!(
            r2,
            SyncReport { notebook: "Tetrad".into(), added: 0, updated: 1, unlinked: 0 }
        );
        let tasks = db::list_tasks(&conn).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "From Joplin v2");
        assert!(tasks[0].completed);
        assert!(tasks[0].is_urgent && tasks[0].is_important);
        assert_eq!(
            tasks[0].tags.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            vec!["home", "work"]
        );

        state.lock().unwrap().notes.clear();
        let r3 = sync_joplin(&conn, &cfg(&base)).unwrap();
        assert_eq!(
            r3,
            SyncReport { notebook: "Tetrad".into(), added: 0, updated: 0, unlinked: 1 }
        );
        let tasks = db::list_tasks(&conn).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].joplin_note_id, None);

        let methods = state.lock().unwrap().methods.clone();
        assert!(!methods.is_empty());
        assert!(methods.iter().all(|m| m == "GET"), "non-GET calls: {methods:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rejected_token_is_config_error() {
        let app = Router::new().route(
            "/folders",
            get(|| async { (axum::http::StatusCode::UNAUTHORIZED, "unauthorized") }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let conn = Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();
        let err = sync_joplin(&conn, &cfg(&format!("http://{addr}"))).unwrap_err();
        assert!(
            matches!(&err, SyncError::Config(m) if m.contains("401")),
            "got {err:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn quadrant_sync_only_on_control_tag_change() {
        let state = Arc::new(Mutex::new(MockState {
            folders: vec![json!({"id": "f1", "title": "Tetrad"})],
            notes: vec![json!({
                "id": "NQ", "parent_id": "f1", "title": "Quadrant note",
                "body": "text", "todo_due": 0, "todo_completed": 0
            })],
            tags: HashMap::from([(
                "NQ".to_string(),
                vec![json!({"id": "t1", "title": "do-now"})],
            )]),
            methods: vec![],
        }));
        let base = start_mock(state.clone()).await;
        let conn = Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();
        sync_joplin(&conn, &cfg(&base)).unwrap();
        let t = db::list_tasks(&conn).unwrap().remove(0);
        assert!(t.is_urgent && t.is_important);
        assert_eq!(t.joplin_quadrant_tag.as_deref(), Some("do-now"));

        // Local move to Drop; unchanged Joplin tag must not overwrite
        db::update_task(
            &conn,
            &t.id,
            &db::TaskPatch {
                is_urgent: Some(false),
                is_important: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        sync_joplin(&conn, &cfg(&base)).unwrap();
        let t2 = db::list_tasks(&conn).unwrap().remove(0);
        assert!(!t2.is_urgent && !t2.is_important);

        // Joplin control tag changes to batch → applies new quadrant
        state.lock().unwrap().tags.insert(
            "NQ".into(),
            vec![json!({"id": "t3", "title": "batch"})],
        );
        sync_joplin(&conn, &cfg(&base)).unwrap();
        let t3 = db::list_tasks(&conn).unwrap().remove(0);
        assert!(t3.is_urgent && !t3.is_important);
        assert_eq!(t3.joplin_quadrant_tag.as_deref(), Some("batch"));

        // Local move to Schedule; same tag must stick
        db::update_task(
            &conn,
            &t3.id,
            &db::TaskPatch {
                is_urgent: Some(false),
                is_important: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        sync_joplin(&conn, &cfg(&base)).unwrap();
        let t4 = db::list_tasks(&conn).unwrap().remove(0);
        assert!(!t4.is_urgent && t4.is_important);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn missing_notebook_is_config_error() {
        let state = Arc::new(Mutex::new(MockState {
            folders: vec![json!({"id": "x", "title": "Other"})],
            ..Default::default()
        }));
        let base = start_mock(state).await;
        let conn = Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();
        let err = sync_joplin(&conn, &cfg(&base)).unwrap_err();
        assert!(matches!(err, SyncError::Config(_)), "got {err:?}");
    }
}
