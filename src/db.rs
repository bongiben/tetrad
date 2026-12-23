use chrono::{Local, Timelike, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Tag {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Subtask {
    pub id: String,
    pub task_id: String,
    pub title: String,
    pub done: bool,
    pub position: i64,
    pub created_at: String,
    pub completed_at: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub notes: String,
    pub is_urgent: bool,
    pub is_important: bool,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub completed: bool,
    pub completed_at: Option<String>,
    pub tags: Vec<Tag>,
    pub subtasks: Vec<Subtask>,
    pub created_at: String,
    pub updated_at: String,
    pub source_uuid: Option<String>,
    pub joplin_note_id: Option<String>,
    pub position: i64,
    pub completion_note: Option<String>,
    pub joplin_quadrant_tag: Option<String>,
    pub is_inbox: bool,
    pub committed_for: Option<String>,
    pub completion_outcome: Option<String>,
    pub work_status: String,
    pub status_note: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct BulkTaskItem {
    pub title: String,
    #[serde(default)]
    pub notes: String,
    pub due_date: Option<String>,
    #[serde(default)]
    pub due_time: Option<String>,
    #[serde(default)]
    pub is_urgent: bool,
    #[serde(default)]
    pub is_important: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Deserialize, Debug)]
pub struct NewTask {
    pub title: String,
    #[serde(default)]
    pub notes: String,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    #[serde(default)]
    pub is_urgent: bool,
    #[serde(default)]
    pub is_important: bool,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub completion_note: Option<String>,
    #[serde(default)]
    pub is_inbox: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct TimerEntry {
    pub id: String,
    pub task_id: String,
    pub task_title: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub seconds: Option<i64>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct TimeTotals {
    pub today_seconds: i64,
    pub task_seconds: i64,
}

fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Default, Deserialize, Debug)]
pub struct TaskPatch {
    pub title: Option<String>,
    pub notes: Option<String>,
    pub is_urgent: Option<bool>,
    pub is_important: Option<bool>,
    pub completed: Option<bool>,
    #[serde(default, deserialize_with = "double_option")]
    pub due_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub due_time: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub completion_note: Option<Option<String>>,
    pub position: Option<i64>,
    pub is_inbox: Option<bool>,
    #[serde(default, deserialize_with = "double_option")]
    pub committed_for: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub completion_outcome: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub work_status: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub status_note: Option<Option<String>>,
}

pub fn open_db(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    init_schema(&conn)?;
    Ok(conn)
}

fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt.query_map([], |r| r.get::<_, String>(1))?;
    for c in cols {
        if c? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    let had_events: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'task_events')",
        [],
        |r| r.get(0),
    )?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS tasks (
          id TEXT PRIMARY KEY,
          title TEXT NOT NULL,
          notes TEXT NOT NULL DEFAULT '',
          is_urgent INTEGER NOT NULL DEFAULT 0,
          is_important INTEGER NOT NULL DEFAULT 0,
          due_date TEXT,
          completed_at TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          source_uuid TEXT UNIQUE,
          joplin_note_id TEXT,
          due_time TEXT,
          position INTEGER NOT NULL DEFAULT 0,
          completion_note TEXT,
          joplin_quadrant_tag TEXT,
          is_inbox INTEGER NOT NULL DEFAULT 0,
          committed_for TEXT,
          completion_outcome TEXT,
          work_status TEXT NOT NULL DEFAULT '',
          status_note TEXT
        );
        CREATE TABLE IF NOT EXISTS tags (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL UNIQUE
        );
        CREATE TABLE IF NOT EXISTS task_tags (
          task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
          tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
          source TEXT NOT NULL DEFAULT 'local',
          PRIMARY KEY (task_id, tag_id)
        );
        CREATE TABLE IF NOT EXISTS deleted_source_uuids (
          source_uuid TEXT PRIMARY KEY
        );
        CREATE TABLE IF NOT EXISTS subtasks (
          id TEXT PRIMARY KEY,
          task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
          title TEXT NOT NULL,
          done INTEGER NOT NULL DEFAULT 0,
          position INTEGER NOT NULL DEFAULT 0,
          created_at TEXT NOT NULL,
          completed_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_subtasks_task ON subtasks(task_id);
        CREATE TABLE IF NOT EXISTS task_events (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          task_id TEXT NOT NULL,
          event TEXT NOT NULL,
          data TEXT NOT NULL DEFAULT '',
          created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_task_events_created ON task_events(created_at);
        CREATE TABLE IF NOT EXISTS time_entries (
          id TEXT PRIMARY KEY,
          task_id TEXT NOT NULL,
          task_title TEXT NOT NULL,
          started_at TEXT NOT NULL,
          ended_at TEXT,
          seconds INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_time_entries_started ON time_entries(started_at);
        CREATE TABLE IF NOT EXISTS sessions (
          id TEXT PRIMARY KEY,
          created_at TEXT NOT NULL,
          expires_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS settings (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS deleted_tasks (
          id TEXT PRIMARY KEY,
          task_json TEXT NOT NULL,
          deleted_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS usage_events (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          event TEXT NOT NULL,
          created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_usage_events_created ON usage_events(created_at);
        CREATE TABLE IF NOT EXISTS weekly_reviews (
          week_start TEXT PRIMARY KEY,
          state_json TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );",
    )?;
    if !has_column(conn, "tasks", "due_time")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN due_time TEXT;")?;
    }
    if !has_column(conn, "tasks", "position")? {
        conn.execute_batch(
            "ALTER TABLE tasks ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
             UPDATE tasks SET position = rowid;",
        )?;
    }
    if !has_column(conn, "tasks", "completion_note")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN completion_note TEXT;")?;
    }
    if !has_column(conn, "tasks", "joplin_quadrant_tag")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN joplin_quadrant_tag TEXT;")?;
    }
    if !has_column(conn, "tasks", "is_inbox")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN is_inbox INTEGER NOT NULL DEFAULT 0;")?;
    }
    if !has_column(conn, "tasks", "committed_for")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN committed_for TEXT;")?;
    }
    if !has_column(conn, "tasks", "completion_outcome")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN completion_outcome TEXT;")?;
    }
    if !has_column(conn, "tasks", "work_status")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN work_status TEXT NOT NULL DEFAULT '';")?;
    }
    if !has_column(conn, "tasks", "status_note")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN status_note TEXT;")?;
    }
    conn.execute(
        "UPDATE tasks SET work_status = 'paused' WHERE work_status IN ('unclear','waiting')",
        [],
    )?;
    if !has_column(conn, "tasks", "joplin_note_id")? {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN joplin_note_id TEXT;")?;
    }
    if !has_column(conn, "task_tags", "source")? {
        conn.execute_batch(
            "ALTER TABLE task_tags ADD COLUMN source TEXT NOT NULL DEFAULT 'local';",
        )?;
    }
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_tasks_joplin_note
           ON tasks(joplin_note_id) WHERE joplin_note_id IS NOT NULL;",
    )?;
    if !had_events {
        conn.execute_batch(
            "INSERT INTO task_events (task_id, event, data, created_at)
               SELECT id, 'created', '', created_at FROM tasks;
             INSERT INTO task_events (task_id, event, data, created_at)
               SELECT id, 'completed', '', completed_at FROM tasks
               WHERE completed_at IS NOT NULL;",
        )?;
    }
    Ok(())
}

const TASK_COLS: &str = "id, title, notes, is_urgent, is_important, due_date, completed_at, created_at, updated_at, source_uuid, joplin_note_id, due_time, position, completion_note, joplin_quadrant_tag, is_inbox, committed_for, completion_outcome, work_status, status_note";

fn map_task(row: &Row) -> rusqlite::Result<Task> {
    let completed_at: Option<String> = row.get(6)?;
    Ok(Task {
        id: row.get(0)?,
        title: row.get(1)?,
        notes: row.get(2)?,
        is_urgent: row.get::<_, i64>(3)? != 0,
        is_important: row.get::<_, i64>(4)? != 0,
        due_date: row.get(5)?,
        due_time: row.get(11)?,
        completed: completed_at.is_some(),
        completed_at,
        tags: Vec::new(),
        subtasks: Vec::new(),
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        source_uuid: row.get(9)?,
        joplin_note_id: row.get(10)?,
        position: row.get(12)?,
        completion_note: row.get(13)?,
        joplin_quadrant_tag: row.get(14)?,
        is_inbox: row.get::<_, i64>(15)? != 0,
        committed_for: row.get(16)?,
        completion_outcome: row.get(17)?,
        work_status: row.get(18)?,
        status_note: row.get(19)?,
    })
}

fn load_tags(conn: &Connection, task_id: &str) -> rusqlite::Result<Vec<Tag>> {
    let mut stmt = conn.prepare(
        "SELECT g.id, g.name FROM tags g JOIN task_tags tt ON tt.tag_id = g.id
         WHERE tt.task_id = ?1 ORDER BY g.name",
    )?;
    let rows = stmt.query_map(params![task_id], |r| {
        Ok(Tag {
            id: r.get(0)?,
            name: r.get(1)?,
        })
    })?;
    rows.collect()
}

pub fn list_subtasks(conn: &Connection, task_id: &str) -> rusqlite::Result<Vec<Subtask>> {
    let mut stmt = conn.prepare(
        "SELECT id, task_id, title, done, position, created_at, completed_at
         FROM subtasks WHERE task_id = ?1 ORDER BY position, created_at, id",
    )?;
    let rows = stmt.query_map(params![task_id], |r| {
        let done: i64 = r.get(3)?;
        Ok(Subtask {
            id: r.get(0)?,
            task_id: r.get(1)?,
            title: r.get(2)?,
            done: done != 0,
            position: r.get(4)?,
            created_at: r.get(5)?,
            completed_at: r.get(6)?,
        })
    })?;
    rows.collect()
}

fn get_subtask(conn: &Connection, id: &str) -> rusqlite::Result<Option<Subtask>> {
    conn.query_row(
        "SELECT id, task_id, title, done, position, created_at, completed_at
         FROM subtasks WHERE id = ?1",
        params![id],
        |r| {
            let done: i64 = r.get(3)?;
            Ok(Subtask {
                id: r.get(0)?,
                task_id: r.get(1)?,
                title: r.get(2)?,
                done: done != 0,
                position: r.get(4)?,
                created_at: r.get(5)?,
                completed_at: r.get(6)?,
            })
        },
    )
    .optional()
}

pub fn create_task(conn: &Connection, new: &NewTask) -> rusqlite::Result<Task> {
    let id = Uuid::new_v4().to_string();
    let ts = now();
    let completed_at = if new.completed {
        Some(ts.clone())
    } else {
        None
    };
    conn.execute(
        "INSERT INTO tasks (id, title, notes, is_urgent, is_important, due_date, due_time, completed_at, created_at, updated_at, position, completion_note, is_inbox)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, (SELECT COALESCE(MAX(position)+1,0) FROM tasks), ?11, ?12)",
        params![
            id,
            new.title,
            new.notes,
            new.is_urgent as i64,
            new.is_important as i64,
            new.due_date,
            new.due_time,
            completed_at,
            ts,
            ts,
            new.completion_note,
            new.is_inbox as i64
        ],
    )?;
    log_event(conn, &id, "created", "")?;
    if completed_at.is_some() {
        log_event(conn, &id, "completed", "")?;
    }
    get_task(conn, &id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}

pub fn list_tasks(conn: &Connection) -> rusqlite::Result<Vec<Task>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {TASK_COLS} FROM tasks ORDER BY created_at, id"
    ))?;
    let mut tasks: Vec<Task> = stmt.query_map([], map_task)?.collect::<Result<_, _>>()?;
    for t in &mut tasks {
        t.tags = load_tags(conn, &t.id)?;
        t.subtasks = list_subtasks(conn, &t.id)?;
    }
    Ok(tasks)
}

pub fn get_task(conn: &Connection, id: &str) -> rusqlite::Result<Option<Task>> {
    let mut task = conn
        .query_row(
            &format!("SELECT {TASK_COLS} FROM tasks WHERE id = ?1"),
            params![id],
            map_task,
        )
        .optional()?;
    if let Some(t) = &mut task {
        t.tags = load_tags(conn, &t.id)?;
        t.subtasks = list_subtasks(conn, &t.id)?;
    }
    Ok(task)
}

pub fn update_task(
    conn: &Connection,
    id: &str,
    patch: &TaskPatch,
) -> rusqlite::Result<Option<Task>> {
    let Some(mut t) = get_task(conn, id)? else {
        return Ok(None);
    };
    let old_title = t.title.clone();
    let old_completed = t.completed;
    let old_urgent = t.is_urgent;
    let old_important = t.is_important;
    let old_due = t.due_date.clone();
    let old_due_time = t.due_time.clone();
    let old_status = t.work_status.clone();
    if let Some(v) = &patch.title {
        t.title = v.clone();
    }
    if let Some(v) = &patch.notes {
        t.notes = v.clone();
    }
    if let Some(v) = patch.is_urgent {
        t.is_urgent = v;
    }
    if let Some(v) = patch.is_important {
        t.is_important = v;
    }
    if let Some(v) = &patch.due_date {
        t.due_date = v.clone();
    }
    if let Some(v) = &patch.due_time {
        t.due_time = v.clone();
    }
    if let Some(v) = &patch.completion_note {
        t.completion_note = v.clone();
    }
    if let Some(v) = patch.position {
        t.position = v;
    }
    if let Some(v) = patch.is_inbox {
        t.is_inbox = v;
    }
    if let Some(v) = &patch.committed_for {
        t.committed_for = v.clone();
    }
    if let Some(v) = &patch.completion_outcome {
        t.completion_outcome = v.clone();
    }
    if let Some(v) = &patch.work_status {
        t.work_status = v.clone().unwrap_or_default();
    }
    if let Some(v) = &patch.status_note {
        t.status_note = v.clone();
    }
    if let Some(done) = patch.completed {
        if done {
            if t.completed_at.is_none() {
                t.completed_at = Some(now());
            }
        } else {
            t.completed_at = None;
        }
    }
    let ts = now();
    conn.execute(
        "UPDATE tasks SET title = ?1, notes = ?2, is_urgent = ?3, is_important = ?4,
         due_date = ?5, completed_at = ?6, updated_at = ?7, due_time = ?8,
         completion_note = ?9, position = ?10, is_inbox = ?11, committed_for = ?12,
         completion_outcome = ?13, work_status = ?14, status_note = ?15 WHERE id = ?16",
        params![
            t.title,
            t.notes,
            t.is_urgent as i64,
            t.is_important as i64,
            t.due_date,
            t.completed_at,
            ts,
            t.due_time,
            t.completion_note,
            t.position,
            t.is_inbox as i64,
            t.committed_for,
            t.completion_outcome,
            t.work_status,
            t.status_note,
            id
        ],
    )?;
    if old_title != t.title {
        log_event(conn, id, "retitled", &t.title)?;
    }
    if old_status != t.work_status {
        log_event(conn, id, "status", &t.work_status)?;
    }
    let new_completed = t.completed_at.is_some();
    if new_completed {
        stop_timer_for_task(conn, id)?;
    }
    if old_completed != new_completed {
        log_event(
            conn,
            id,
            if new_completed {
                "completed"
            } else {
                "reopened"
            },
            "",
        )?;
    }
    if old_urgent != t.is_urgent || old_important != t.is_important {
        let data = format!(
            "{},{} -> {},{}",
            old_urgent as u8, old_important as u8, t.is_urgent as u8, t.is_important as u8
        );
        log_event(conn, id, "moved", &data)?;
    }
    if old_due != t.due_date || old_due_time != t.due_time {
        let fmt_due = |d: &Option<String>, tm: &Option<String>| {
            format!(
                "{} {}",
                d.as_deref().unwrap_or(""),
                tm.as_deref().unwrap_or("")
            )
            .trim()
            .to_string()
        };
        let data = format!(
            "{} -> {}",
            fmt_due(&old_due, &old_due_time),
            fmt_due(&t.due_date, &t.due_time)
        );
        log_event(conn, id, "rescheduled", &data)?;
    }
    get_task(conn, id)
}

pub fn delete_task(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    let Some(existing) = get_task(conn, id)? else {
        return Ok(false);
    };
    let snapshot = serde_json::to_string(&existing)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    conn.execute(
        "INSERT OR REPLACE INTO deleted_tasks (id, task_json, deleted_at) VALUES (?1, ?2, ?3)",
        params![id, snapshot, now()],
    )?;
    stop_timer_for_task(conn, id)?;
    let source_uuid = existing.source_uuid.clone();
    let changed = conn.execute("DELETE FROM tasks WHERE id = ?1", params![id])?;
    if changed > 0 {
        if let Some(source_uuid) = source_uuid {
            conn.execute(
                "INSERT OR IGNORE INTO deleted_source_uuids (source_uuid) VALUES (?1)",
                params![source_uuid],
            )?;
        }
        log_event(conn, id, "deleted", "")?;
    }
    Ok(changed > 0)
}

pub fn restore_task(conn: &Connection, id: &str) -> rusqlite::Result<Option<Task>> {
    if let Some(existing) = get_task(conn, id)? {
        return Ok(Some(existing));
    }
    let snapshot: Option<String> = conn
        .query_row(
            "SELECT task_json FROM deleted_tasks WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(snapshot) = snapshot else {
        return Ok(None);
    };
    let task: Task = serde_json::from_str(&snapshot)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO tasks (id, title, notes, is_urgent, is_important, due_date, due_time, completed_at,
         created_at, updated_at, source_uuid, joplin_note_id, position, completion_note, joplin_quadrant_tag,
         is_inbox, committed_for, completion_outcome, work_status, status_note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
        params![
            task.id,
            task.title,
            task.notes,
            task.is_urgent as i64,
            task.is_important as i64,
            task.due_date,
            task.due_time,
            task.completed_at,
            task.created_at,
            task.updated_at,
            task.source_uuid,
            task.joplin_note_id,
            task.position,
            task.completion_note,
            task.joplin_quadrant_tag,
            task.is_inbox as i64,
            task.committed_for,
            task.completion_outcome,
            task.work_status,
            task.status_note
        ],
    )?;
    for tag in &task.tags {
        let t = get_or_create_tag(&tx, &tag.name)?;
        tx.execute(
            "INSERT OR IGNORE INTO task_tags (task_id, tag_id, source) VALUES (?1, ?2, 'local')",
            params![task.id, t.id],
        )?;
    }
    for sub in &task.subtasks {
        tx.execute(
            "INSERT INTO subtasks (id, task_id, title, done, position, created_at, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                sub.id,
                task.id,
                sub.title,
                sub.done as i64,
                sub.position,
                sub.created_at,
                sub.completed_at
            ],
        )?;
    }
    tx.execute("DELETE FROM deleted_tasks WHERE id = ?1", params![id])?;
    log_event(&tx, id, "restored", "")?;
    tx.commit()?;
    get_task(conn, id)
}

fn clean_tag_name(name: &str) -> rusqlite::Result<String> {
    let name = name.trim();
    if name.is_empty() {
        Err(rusqlite::Error::InvalidParameterName("blank tag".into()))
    } else {
        Ok(name.to_string())
    }
}

pub fn log_event(
    conn: &Connection,
    task_id: &str,
    event: &str,
    data: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO task_events (task_id, event, data, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![task_id, event, data, now()],
    )?;
    Ok(())
}

pub fn create_subtask(
    conn: &Connection,
    task_id: &str,
    title: &str,
) -> rusqlite::Result<Option<Subtask>> {
    let title = title.trim();
    if title.is_empty() {
        return Err(rusqlite::Error::InvalidParameterName(
            "blank subtask".into(),
        ));
    }
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM tasks WHERE id = ?1)",
        params![task_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    let position: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM subtasks WHERE task_id = ?1",
        params![task_id],
        |r| r.get(0),
    )?;
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO subtasks (id, task_id, title, done, position, created_at, completed_at)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, NULL)",
        params![id, task_id, title, position, now()],
    )?;
    get_subtask(conn, &id)
}

pub fn update_subtask(
    conn: &Connection,
    id: &str,
    title: Option<String>,
    done: Option<bool>,
) -> rusqlite::Result<Option<Subtask>> {
    let Some(mut s) = get_subtask(conn, id)? else {
        return Ok(None);
    };
    if let Some(t) = title {
        let t = t.trim();
        if t.is_empty() {
            return Err(rusqlite::Error::InvalidParameterName(
                "blank subtask".into(),
            ));
        }
        s.title = t.to_string();
    }
    if let Some(d) = done {
        if d {
            if s.completed_at.is_none() {
                s.completed_at = Some(now());
            }
        } else {
            s.completed_at = None;
        }
        s.done = d;
    }
    conn.execute(
        "UPDATE subtasks SET title = ?1, done = ?2, completed_at = ?3 WHERE id = ?4",
        params![s.title, s.done as i64, s.completed_at, id],
    )?;
    get_subtask(conn, id)
}

pub fn delete_subtask(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM subtasks WHERE id = ?1", params![id])? > 0)
}

fn map_timer(row: &Row) -> rusqlite::Result<TimerEntry> {
    Ok(TimerEntry {
        id: row.get(0)?,
        task_id: row.get(1)?,
        task_title: row.get(2)?,
        started_at: row.get(3)?,
        ended_at: row.get(4)?,
        seconds: row.get(5)?,
    })
}

fn get_timer(conn: &Connection, id: &str) -> rusqlite::Result<Option<TimerEntry>> {
    conn.query_row(
        "SELECT id, task_id, task_title, started_at, ended_at, seconds FROM time_entries WHERE id = ?1",
        params![id],
        map_timer,
    )
    .optional()
}

pub fn time_totals(
    conn: &Connection,
    task_id: Option<&str>,
    now: chrono::DateTime<Utc>,
) -> rusqlite::Result<TimeTotals> {
    let local = now.with_timezone(&Local);
    let today = local.format("%Y-%m-%d").to_string();
    let mut today_seconds: i64 = conn.query_row(
        "SELECT COALESCE(SUM(seconds), 0) FROM time_entries
         WHERE seconds IS NOT NULL AND date(started_at, 'localtime') = ?1",
        params![today],
        |r| r.get(0),
    )?;
    let mut task_seconds: i64 = match task_id {
        Some(id) => conn.query_row(
            "SELECT COALESCE(SUM(seconds), 0) FROM time_entries
             WHERE task_id = ?1 AND seconds IS NOT NULL",
            params![id],
            |r| r.get(0),
        )?,
        None => 0,
    };
    if let Some(active) = active_timer(conn)? {
        if let Ok(started) = chrono::DateTime::parse_from_rfc3339(&active.started_at) {
            let started_utc = started.with_timezone(&Utc);
            let elapsed = (now - started_utc).num_seconds().max(0);
            let since_midnight = local.num_seconds_from_midnight() as i64;
            today_seconds += elapsed.min(since_midnight);
            if task_id == Some(active.task_id.as_str()) {
                task_seconds += elapsed;
            }
        }
    }
    Ok(TimeTotals {
        today_seconds,
        task_seconds,
    })
}

pub fn active_timer(conn: &Connection) -> rusqlite::Result<Option<TimerEntry>> {
    conn.query_row(
        "SELECT id, task_id, task_title, started_at, ended_at, seconds
         FROM time_entries WHERE ended_at IS NULL ORDER BY started_at DESC LIMIT 1",
        [],
        map_timer,
    )
    .optional()
}

fn close_active_timer(conn: &Connection) -> rusqlite::Result<Option<TimerEntry>> {
    let Some(active) = active_timer(conn)? else {
        return Ok(None);
    };
    let secs = chrono::DateTime::parse_from_rfc3339(&active.started_at)
        .map(|s| (Utc::now() - s.with_timezone(&Utc)).num_seconds().max(0))
        .unwrap_or(0);
    conn.execute(
        "UPDATE time_entries SET ended_at = ?1, seconds = ?2 WHERE id = ?3",
        params![now(), secs, active.id],
    )?;
    get_timer(conn, &active.id)
}

pub fn stop_timer_for_task(
    conn: &Connection,
    task_id: &str,
) -> rusqlite::Result<Option<TimerEntry>> {
    if let Some(active) = active_timer(conn)? {
        if active.task_id == task_id {
            return close_active_timer(conn);
        }
    }
    Ok(None)
}

pub fn start_timer(conn: &Connection, task_id: &str) -> rusqlite::Result<Option<TimerEntry>> {
    let title: Option<String> = conn
        .query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            params![task_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(title) = title else {
        return Ok(None);
    };
    close_active_timer(conn)?;
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO time_entries (id, task_id, task_title, started_at, ended_at, seconds)
         VALUES (?1, ?2, ?3, ?4, NULL, NULL)",
        params![id, task_id, title, now()],
    )?;
    get_timer(conn, &id)
}

pub fn stop_timer(conn: &Connection) -> rusqlite::Result<Option<TimerEntry>> {
    close_active_timer(conn)
}

pub fn create_manual_time(
    conn: &Connection,
    task_id: &str,
    seconds: i64,
) -> rusqlite::Result<Option<TimerEntry>> {
    let title: Option<String> = conn
        .query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            params![task_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(title) = title else {
        return Ok(None);
    };
    let id = Uuid::new_v4().to_string();
    let ts = now();
    conn.execute(
        "INSERT INTO time_entries (id, task_id, task_title, started_at, ended_at, seconds)
         VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
        params![id, task_id, title, ts, seconds],
    )?;
    get_timer(conn, &id)
}

pub fn list_time_entries(conn: &Connection, limit: i64) -> rusqlite::Result<Vec<TimerEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, task_id, task_title, started_at, ended_at, seconds
         FROM time_entries WHERE seconds IS NOT NULL ORDER BY started_at DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit], map_timer)?;
    rows.collect()
}

pub fn update_time_entry_seconds(
    conn: &Connection,
    id: &str,
    seconds: i64,
) -> rusqlite::Result<Option<TimerEntry>> {
    let ended_at: Option<Option<String>> = conn
        .query_row(
            "SELECT ended_at FROM time_entries WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(ended_at) = ended_at else {
        return Ok(None);
    };
    let ts = if ended_at.is_none() {
        Some(now())
    } else {
        ended_at
    };
    conn.execute(
        "UPDATE time_entries SET seconds = ?1, ended_at = ?2 WHERE id = ?3",
        params![seconds, ts, id],
    )?;
    get_timer(conn, id)
}

pub fn delete_time_entry(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM time_entries WHERE id = ?1", params![id])? > 0)
}

pub fn auto_move_due_tasks(conn: &Connection, threshold: &str) -> rusqlite::Result<usize> {
    let ids: Vec<String> = {
        let mut stmt = conn.prepare(
            "SELECT id FROM tasks WHERE completed_at IS NULL AND is_important = 1
             AND is_urgent = 0 AND is_inbox = 0 AND work_status NOT IN ('paused','dropped')
             AND due_date IS NOT NULL AND due_date <= ?1",
        )?;
        let rows = stmt.query_map(params![threshold], |r| r.get(0))?;
        let out = rows.collect::<Result<Vec<String>, _>>()?;
        out
    };
    let ts = now();
    for id in &ids {
        conn.execute(
            "UPDATE tasks SET is_urgent = 1, updated_at = ?1 WHERE id = ?2",
            params![ts, id],
        )?;
        log_event(conn, id, "moved", "auto:schedule->do-now")?;
    }
    Ok(ids.len())
}

pub fn backup_database(conn: &Connection, dir: &Path, keep: usize) -> rusqlite::Result<PathBuf> {
    std::fs::create_dir_all(dir)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let ts = Utc::now().format("%Y%m%d-%H%M%S-%3f").to_string();
    let path = dir.join(format!("tetrad-{ts}.db"));
    conn.execute(
        "VACUUM INTO ?1",
        params![path.to_string_lossy().to_string()],
    )?;
    let mut backups: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("tetrad-") && n.ends_with(".db"))
                .unwrap_or(false)
        })
        .collect();
    backups.sort();
    while backups.len() > keep {
        let old = backups.remove(0);
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

pub fn create_session(conn: &Connection, ttl_secs: i64) -> rusqlite::Result<String> {
    let id = format!(
        "{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let now = Utc::now();
    let expires = now + chrono::Duration::seconds(ttl_secs);
    conn.execute(
        "DELETE FROM sessions WHERE expires_at <= ?1",
        params![now.to_rfc3339()],
    )?;
    conn.execute(
        "INSERT INTO sessions (id, created_at, expires_at) VALUES (?1, ?2, ?3)",
        params![id, now.to_rfc3339(), expires.to_rfc3339()],
    )?;
    Ok(id)
}

pub fn session_valid(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    let now = Utc::now().to_rfc3339();
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM sessions WHERE id = ?1 AND expires_at > ?2",
            params![id, now],
            |r| r.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub fn delete_session(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
    Ok(())
}

pub fn delete_all_sessions(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sessions", [])?;
    Ok(())
}

pub fn get_setting(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        params![key],
        |r| r.get(0),
    )
    .optional()
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn log_usage(conn: &Connection, event: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO usage_events (event, created_at) VALUES (?1, ?2)",
        params![event, now()],
    )?;
    Ok(())
}

pub fn get_weekly_review(conn: &Connection, week_start: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT state_json FROM weekly_reviews WHERE week_start = ?1",
        params![week_start],
        |r| r.get(0),
    )
    .optional()
}

pub fn save_weekly_review(
    conn: &Connection,
    week_start: &str,
    state_json: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO weekly_reviews (week_start, state_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(week_start) DO UPDATE SET state_json = excluded.state_json, updated_at = excluded.updated_at",
        params![week_start, state_json, now()],
    )?;
    Ok(())
}

pub fn set_subtask_position(
    conn: &Connection,
    id: &str,
    position: i64,
) -> rusqlite::Result<Option<Subtask>> {
    let changed = conn.execute(
        "UPDATE subtasks SET position = ?1 WHERE id = ?2",
        params![position, id],
    )?;
    if changed == 0 {
        Ok(None)
    } else {
        get_subtask(conn, id)
    }
}

pub fn bulk_create_tasks(conn: &Connection, items: &[BulkTaskItem]) -> rusqlite::Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let ts = now();
    for item in items {
        let id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO tasks (id, title, notes, is_urgent, is_important, due_date, due_time, completed_at, created_at, updated_at, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, (SELECT COALESCE(MAX(position)+1,0) FROM tasks))",
            params![
                id,
                item.title,
                item.notes,
                item.is_urgent as i64,
                item.is_important as i64,
                item.due_date,
                item.due_time,
                ts,
                ts
            ],
        )?;
        for tag_name in &item.tags {
            let name = tag_name.trim();
            if name.is_empty() {
                continue;
            }
            let tag = get_or_create_tag(&tx, name)?;
            tx.execute(
                "INSERT OR IGNORE INTO task_tags (task_id, tag_id) VALUES (?1, ?2)",
                params![id, tag.id],
            )?;
        }
        log_event(&tx, &id, "created", "")?;
    }
    tx.commit()?;
    Ok(items.len())
}

pub fn get_or_create_tag(conn: &Connection, name: &str) -> rusqlite::Result<Tag> {
    let name = name.trim();
    if let Some(tag) = conn
        .query_row(
            "SELECT id, name FROM tags WHERE name = ?1",
            params![name],
            |r| {
                Ok(Tag {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            },
        )
        .optional()?
    {
        Ok(tag)
    } else {
        create_tag(conn, name)
    }
}

pub fn create_tag(conn: &Connection, name: &str) -> rusqlite::Result<Tag> {
    let name = clean_tag_name(name)?;
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO tags (id, name) VALUES (?1, ?2)",
        params![id, name],
    )?;
    Ok(Tag { id, name })
}

pub fn list_tags(conn: &Connection) -> rusqlite::Result<Vec<Tag>> {
    let mut stmt = conn.prepare("SELECT id, name FROM tags ORDER BY name")?;
    let rows = stmt.query_map([], |r| {
        Ok(Tag {
            id: r.get(0)?,
            name: r.get(1)?,
        })
    })?;
    rows.collect()
}

pub fn get_tag(conn: &Connection, id: &str) -> rusqlite::Result<Option<Tag>> {
    conn.query_row(
        "SELECT id, name FROM tags WHERE id = ?1",
        params![id],
        |r| {
            Ok(Tag {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        },
    )
    .optional()
}

pub fn rename_tag(conn: &Connection, id: &str, name: &str) -> rusqlite::Result<Option<Tag>> {
    let name = clean_tag_name(name)?;
    let changed = conn.execute("UPDATE tags SET name = ?1 WHERE id = ?2", params![name, id])?;
    if changed == 0 {
        Ok(None)
    } else {
        get_tag(conn, id)
    }
}

pub fn delete_tag(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM tags WHERE id = ?1", params![id])? > 0)
}

pub fn bulk_tag(
    conn: &Connection,
    task_ids: &[String],
    tag_id: &str,
    add: bool,
) -> rusqlite::Result<usize> {
    let tag_name: Option<String> = conn
        .query_row("SELECT name FROM tags WHERE id = ?1", params![tag_id], |r| r.get(0))
        .optional()?;
    let mut changed = 0;
    for task_id in task_ids {
        let delta = if add {
            conn.execute(
                "INSERT OR IGNORE INTO task_tags (task_id, tag_id)
                 SELECT ?1, ?2
                 WHERE EXISTS (SELECT 1 FROM tasks WHERE id = ?1)
                   AND EXISTS (SELECT 1 FROM tags WHERE id = ?2)",
                params![task_id, tag_id],
            )?
        } else {
            conn.execute(
                "DELETE FROM task_tags WHERE task_id = ?1 AND tag_id = ?2",
                params![task_id, tag_id],
            )?
        };
        changed += delta;
        if delta > 0 {
            if let Some(name) = tag_name.as_deref() {
                let data = format!("{}:{}", if add { "+" } else { "-" }, name);
                log_event(conn, task_id, "tagged", &data)?;
            }
        }
    }
    Ok(changed)
}

pub fn tag_exists(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT 1 FROM tags WHERE id = ?1", params![id], |_| Ok(()))
        .optional()
        .map(|o| o.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    fn new_task(title: &str) -> NewTask {
        NewTask {
            title: title.into(),
            notes: "some notes".into(),
            due_date: Some("2026-12-31".into()),
            due_time: None,
            is_urgent: true,
            is_important: true,
            completed: false,
            completion_note: None,
            is_inbox: false,
        }
    }

    #[test]
    fn due_time_roundtrip_and_migration() {
        let conn = mem();
        let mut nt = new_task("Timed");
        nt.due_time = Some("09:30".into());
        let t = create_task(&conn, &nt).unwrap();
        assert_eq!(t.due_time.as_deref(), Some("09:30"));
        let u = update_task(
            &conn,
            &t.id,
            &TaskPatch {
                due_time: Some(Some("14:15".into())),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(u.due_time.as_deref(), Some("14:15"));
        let c = update_task(
            &conn,
            &t.id,
            &TaskPatch {
                due_time: Some(None),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(c.due_time, None);
        assert!(has_column(&conn, "tasks", "due_time").unwrap());
    }

    #[test]
    fn timer_lifecycle() {
        let conn = mem();
        let t1 = create_task(&conn, &new_task("One")).unwrap();
        let t2 = create_task(&conn, &new_task("Two")).unwrap();
        assert!(active_timer(&conn).unwrap().is_none());
        let a = start_timer(&conn, &t1.id).unwrap().unwrap();
        assert_eq!(a.task_title, "One");
        assert!(a.ended_at.is_none());
        assert_eq!(active_timer(&conn).unwrap().unwrap().id, a.id);
        let b = start_timer(&conn, &t2.id).unwrap().unwrap();
        assert_ne!(a.id, b.id);
        let stopped_a: Option<i64> = conn
            .query_row(
                "SELECT seconds FROM time_entries WHERE id = ?1",
                params![a.id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(stopped_a.is_some());
        assert!(stopped_a.unwrap() >= 0);
        let stopped = stop_timer(&conn).unwrap().unwrap();
        assert_eq!(stopped.id, b.id);
        assert!(stopped.seconds.unwrap() >= 0);
        assert!(active_timer(&conn).unwrap().is_none());
        assert!(stop_timer(&conn).unwrap().is_none());
        assert!(start_timer(&conn, "missing").unwrap().is_none());
    }

    #[test]
    fn create_and_list_task() {
        let conn = mem();
        let t = create_task(&conn, &new_task("Dentist appointment 31 Dec")).unwrap();
        assert_eq!(t.id.len(), 36);
        assert_eq!(t.title, "Dentist appointment 31 Dec");
        assert_eq!(t.notes, "some notes");
        assert_eq!(t.due_date.as_deref(), Some("2026-12-31"));
        assert!(t.is_urgent && t.is_important);
        assert!(!t.completed);
        assert!(t.tags.is_empty());
        let all = list_tasks(&conn).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, t.id);
    }

    #[test]
    fn update_task_fields_and_clear_due_date() {
        let conn = mem();
        let t = create_task(&conn, &new_task("Old")).unwrap();
        let patch = TaskPatch {
            title: Some("New".into()),
            due_date: Some(None),
            completed: Some(true),
            ..Default::default()
        };
        let u = update_task(&conn, &t.id, &patch).unwrap().unwrap();
        assert_eq!(u.title, "New");
        assert_eq!(u.due_date, None);
        assert!(u.completed);
        assert!(u.completed_at.is_some());
        let u2 = update_task(
            &conn,
            &t.id,
            &TaskPatch {
                completed: Some(false),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert!(!u2.completed);
        assert!(u2.completed_at.is_none());
        assert_eq!(u2.notes, "some notes");
    }

    #[test]
    fn tag_crud_and_duplicate() {
        let conn = mem();
        let a = create_tag(&conn, "  project  ").unwrap();
        assert_eq!(a.name, "project");
        assert!(create_tag(&conn, "project").is_err());
        assert_eq!(list_tags(&conn).unwrap(), vec![a.clone()]);
        assert!(get_tag(&conn, &a.id).unwrap().is_some());
        let r = rename_tag(&conn, &a.id, " dec27 ").unwrap().unwrap();
        assert_eq!(r.name, "dec27");
        assert!(rename_tag(&conn, "missing", "x").unwrap().is_none());
        assert!(delete_tag(&conn, &a.id).unwrap());
        assert!(!delete_tag(&conn, &a.id).unwrap());
        assert!(list_tags(&conn).unwrap().is_empty());
    }

    #[test]
    fn bulk_tag_add_remove() {
        let conn = mem();
        let t1 = create_task(&conn, &new_task("One")).unwrap();
        let t2 = create_task(&conn, &new_task("Two")).unwrap();
        let tag = create_tag(&conn, "project").unwrap();
        let ids = vec![t1.id.clone(), t2.id.clone(), "missing".to_string()];
        assert_eq!(bulk_tag(&conn, &ids, &tag.id, true).unwrap(), 2);
        assert!(tag_exists(&conn, &tag.id).unwrap());
        assert_eq!(
            get_task(&conn, &t1.id).unwrap().unwrap().tags,
            vec![tag.clone()]
        );
        assert_eq!(bulk_tag(&conn, &ids, &tag.id, false).unwrap(), 2);
        assert!(get_task(&conn, &t1.id).unwrap().unwrap().tags.is_empty());
        assert_eq!(bulk_tag(&conn, &ids, &tag.id, true).unwrap(), 2);
        assert!(delete_tag(&conn, &tag.id).unwrap());
        assert!(get_task(&conn, &t1.id).unwrap().unwrap().tags.is_empty());
        assert_eq!(list_tasks(&conn).unwrap().len(), 2);
    }

    #[test]
    fn blank_tag_name_is_rejected() {
        let conn = mem();
        assert!(create_tag(&conn, "  ").is_err());
        let t = create_tag(&conn, "ok").unwrap();
        assert!(rename_tag(&conn, &t.id, "   ").is_err());
    }

    #[test]
    fn migrates_old_db_without_joplin_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE tasks (id TEXT PRIMARY KEY, title TEXT NOT NULL, notes TEXT NOT NULL DEFAULT '', is_urgent INTEGER NOT NULL DEFAULT 0, is_important INTEGER NOT NULL DEFAULT 0, due_date TEXT, completed_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, source_uuid TEXT UNIQUE);
                 CREATE TABLE tags (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE);
                 CREATE TABLE task_tags (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE, tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE, PRIMARY KEY (task_id, tag_id));
                 INSERT INTO tasks (id, title, created_at, updated_at) VALUES ('t1', 'Old task', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
            )
            .unwrap();
        }
        let conn = open_db(&path).unwrap();
        let tasks = list_tasks(&conn).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "Old task");
        assert_eq!(tasks[0].joplin_note_id, None);
        let mut stmt = conn.prepare("PRAGMA table_info(tasks)").unwrap();
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(cols.iter().any(|c| c == "joplin_note_id"));
    }

    #[test]
    fn bulk_create_tasks_adds_tasks_and_tags() {
        let conn = mem();
        let items = vec![
            BulkTaskItem {
                title: "A".into(),
                notes: "n".into(),
                due_date: Some("2026-12-31".into()),
                due_time: None,
                is_urgent: true,
                is_important: true,
                tags: vec!["project".into()],
            },
            BulkTaskItem {
                title: "B".into(),
                notes: String::new(),
                due_date: None,
                due_time: None,
                is_urgent: false,
                is_important: true,
                tags: vec!["project".into(), "work".into()],
            },
        ];
        assert_eq!(bulk_create_tasks(&conn, &items).unwrap(), 2);
        let tasks = list_tasks(&conn).unwrap();
        assert_eq!(tasks.len(), 2);
        let a = tasks.iter().find(|t| t.title == "A").unwrap();
        assert_eq!(
            a.tags.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            vec!["project"]
        );
        let b = tasks.iter().find(|t| t.title == "B").unwrap();
        assert_eq!(
            b.tags.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            vec!["project", "work"]
        );
        assert_eq!(list_tags(&conn).unwrap().len(), 2);
        assert_eq!(bulk_create_tasks(&conn, &items[..1]).unwrap(), 1);
        assert_eq!(list_tags(&conn).unwrap().len(), 2);
    }

    fn events_of(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT event FROM task_events ORDER BY id")
            .unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows
    }

    #[test]
    fn migrates_pass2_db_adds_subtasks_events_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pass2.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE tasks (id TEXT PRIMARY KEY, title TEXT NOT NULL, notes TEXT NOT NULL DEFAULT '', is_urgent INTEGER NOT NULL DEFAULT 0, is_important INTEGER NOT NULL DEFAULT 0, due_date TEXT, completed_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, source_uuid TEXT UNIQUE, joplin_note_id TEXT);
                 CREATE TABLE tags (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE);
                 CREATE TABLE task_tags (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE, tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE, PRIMARY KEY (task_id, tag_id));
                 CREATE TABLE deleted_source_uuids (source_uuid TEXT PRIMARY KEY);
                 INSERT INTO tasks (id, title, completed_at, created_at, updated_at) VALUES ('t1', 'Old task', '2026-12-20T10:00:00Z', '2026-12-19T09:00:00Z', '2026-12-20T10:00:00Z');
                 INSERT INTO tags (id, name) VALUES ('g1', 'project');
                 INSERT INTO task_tags (task_id, tag_id) VALUES ('t1', 'g1');",
            )
            .unwrap();
        }
        let conn = open_db(&path).unwrap();
        let tasks = list_tasks(&conn).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "Old task");
        assert!(tasks[0].subtasks.is_empty());
        assert_eq!(tasks[0].tags[0].name, "project");
        let mut stmt = conn.prepare("PRAGMA table_info(task_tags)").unwrap();
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(cols.iter().any(|c| c == "source"));
        let source: String = conn
            .query_row(
                "SELECT source FROM task_tags WHERE task_id = 't1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(source, "local");
        let events = events_of(&conn);
        assert_eq!(events, vec!["created".to_string(), "completed".to_string()]);
        drop(stmt);
        drop(conn);
        let conn = open_db(&path).unwrap();
        assert_eq!(events_of(&conn).len(), 2);
    }

    #[test]
    fn events_logged_on_lifecycle() {
        let conn = mem();
        let t = create_task(&conn, &new_task("Lifecycle")).unwrap();
        assert_eq!(events_of(&conn), vec!["created"]);
        update_task(
            &conn,
            &t.id,
            &TaskPatch {
                due_date: Some(Some("2027-01-02".into())),
                ..Default::default()
            },
        )
        .unwrap();
        update_task(
            &conn,
            &t.id,
            &TaskPatch {
                completed: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        update_task(
            &conn,
            &t.id,
            &TaskPatch {
                completed: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        update_task(
            &conn,
            &t.id,
            &TaskPatch {
                is_urgent: Some(false),
                is_important: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        delete_task(&conn, &t.id).unwrap();
        assert_eq!(
            events_of(&conn),
            vec![
                "created".to_string(),
                "rescheduled".to_string(),
                "completed".to_string(),
                "reopened".to_string(),
                "moved".to_string(),
                "deleted".to_string()
            ]
        );
    }

    #[test]
    fn subtask_crud_and_cascade() {
        let conn = mem();
        let t = create_task(&conn, &new_task("Parent")).unwrap();
        let a = create_subtask(&conn, &t.id, "Step A").unwrap().unwrap();
        let b = create_subtask(&conn, &t.id, "Step B").unwrap().unwrap();
        assert_eq!(a.position, 0);
        assert_eq!(b.position, 1);
        let list = list_subtasks(&conn, &t.id).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title, "Step A");
        let a2 = update_subtask(&conn, &a.id, None, Some(true))
            .unwrap()
            .unwrap();
        assert!(a2.done);
        assert!(a2.completed_at.is_some());
        let a3 = update_subtask(&conn, &a.id, Some("Step A2".into()), Some(false))
            .unwrap()
            .unwrap();
        assert_eq!(a3.title, "Step A2");
        assert!(!a3.done);
        assert!(a3.completed_at.is_none());
        assert!(delete_subtask(&conn, &b.id).unwrap());
        assert!(!delete_subtask(&conn, &b.id).unwrap());
        assert!(create_subtask(&conn, &t.id, "   ").is_err());
        assert!(create_subtask(&conn, "missing", "x").unwrap().is_none());
        assert!(update_subtask(&conn, "missing", None, Some(true))
            .unwrap()
            .is_none());
        assert!(update_subtask(&conn, &a.id, Some("  ".into()), None).is_err());
        let loaded = get_task(&conn, &t.id).unwrap().unwrap();
        assert_eq!(loaded.subtasks.len(), 1);
        assert!(delete_task(&conn, &t.id).unwrap());
        assert!(list_subtasks(&conn, &t.id).unwrap().is_empty());
    }

    #[test]
    fn bulk_create_tasks_logs_created() {
        let conn = mem();
        let items = vec![BulkTaskItem {
            title: "Bulk".into(),
            notes: String::new(),
            due_date: None,
            due_time: None,
            is_urgent: false,
            is_important: true,
            tags: vec![],
        }];
        bulk_create_tasks(&conn, &items).unwrap();
        assert_eq!(events_of(&conn), vec!["created"]);
    }

    #[test]
    fn pass5_columns_order_and_manual_time() {
        let conn = mem();
        let t1 = create_task(&conn, &new_task("A")).unwrap();
        let t2 = create_task(&conn, &new_task("B")).unwrap();
        assert!(t2.position > t1.position);
        let u = update_task(
            &conn,
            &t1.id,
            &TaskPatch {
                completion_note: Some(Some("done note".into())),
                position: Some(99),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(u.completion_note.as_deref(), Some("done note"));
        assert_eq!(u.position, 99);
        let c = update_task(
            &conn,
            &t1.id,
            &TaskPatch {
                completion_note: Some(None),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(c.completion_note, None);

        let e = create_manual_time(&conn, &t1.id, 900).unwrap().unwrap();
        assert_eq!(e.seconds, Some(900));
        assert!(create_manual_time(&conn, "missing", 10).unwrap().is_none());
        assert_eq!(list_time_entries(&conn, 10).unwrap().len(), 1);
        let upd = update_time_entry_seconds(&conn, &e.id, 1200)
            .unwrap()
            .unwrap();
        assert_eq!(upd.seconds, Some(1200));
        assert!(update_time_entry_seconds(&conn, "missing", 1)
            .unwrap()
            .is_none());
        assert!(delete_time_entry(&conn, &e.id).unwrap());
        assert!(!delete_time_entry(&conn, &e.id).unwrap());
        assert!(list_time_entries(&conn, 10).unwrap().is_empty());
    }

    #[test]
    fn auto_move_due_tasks_rules() {
        let conn = mem();
        let mut sched = new_task("Sched due");
        sched.due_date = Some("2026-12-21".into());
        sched.is_urgent = false;
        sched.is_important = true;
        let s = create_task(&conn, &sched).unwrap();
        let mut future = new_task("Future");
        future.due_date = Some("2026-12-25".into());
        future.is_urgent = false;
        future.is_important = true;
        let f = create_task(&conn, &future).unwrap();
        let mut batch = new_task("Batch due");
        batch.due_date = Some("2026-12-21".into());
        batch.is_urgent = true;
        batch.is_important = false;
        let b = create_task(&conn, &batch).unwrap();
        let mut done = new_task("Done due");
        done.due_date = Some("2026-12-21".into());
        done.is_urgent = false;
        done.is_important = true;
        let d = create_task(&conn, &done).unwrap();
        update_task(
            &conn,
            &d.id,
            &TaskPatch {
                completed: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(auto_move_due_tasks(&conn, "2026-12-21").unwrap(), 1);
        let got = get_task(&conn, &s.id).unwrap().unwrap();
        assert!(got.is_urgent && got.is_important);
        assert!(!get_task(&conn, &f.id).unwrap().unwrap().is_urgent);
        assert!(!get_task(&conn, &b.id).unwrap().unwrap().is_important);
        assert_eq!(get_task(&conn, &d.id).unwrap().unwrap().is_urgent, false);
        let moved_event: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_events WHERE task_id = ?1 AND event = 'moved' AND data = 'auto:schedule->do-now'",
                params![s.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(moved_event, 1);
        assert_eq!(auto_move_due_tasks(&conn, "2026-12-21").unwrap(), 0);
    }

    #[test]
    fn delete_and_restore_task_roundtrip() {
        let conn = mem();
        let t = create_task(&conn, &new_task("Restore me")).unwrap();
        let tag = create_tag(&conn, "home").unwrap();
        bulk_tag(&conn, &[t.id.clone()], &tag.id, true).unwrap();
        create_subtask(&conn, &t.id, "step").unwrap();
        assert!(delete_task(&conn, &t.id).unwrap());
        assert!(get_task(&conn, &t.id).unwrap().is_none());
        let r = restore_task(&conn, &t.id).unwrap().unwrap();
        assert_eq!(r.id, t.id);
        assert_eq!(r.title, "Restore me");
        assert_eq!(r.tags.len(), 1);
        assert_eq!(r.tags[0].name, "home");
        assert_eq!(r.subtasks.len(), 1);
        assert!(list_tasks(&conn).unwrap().iter().any(|x| x.id == t.id));
        assert!(restore_task(&conn, "missing").unwrap().is_none());
        assert!(events_of(&conn).contains(&"restored".to_string()));
    }

    #[test]
    fn delete_task_removes_it() {
        let conn = mem();
        let t = create_task(&conn, &new_task("Delete me")).unwrap();
        assert!(delete_task(&conn, &t.id).unwrap());
        assert!(!delete_task(&conn, &t.id).unwrap());
        assert!(get_task(&conn, &t.id).unwrap().is_none());
        assert!(list_tasks(&conn).unwrap().is_empty());
    }
    #[test]
    fn time_totals_includes_active_timer_and_midnight_portion() {
        use chrono::{Datelike, Local, TimeZone};
        let conn = mem();
        let a = create_task(&conn, &new_task("Timed A")).unwrap();
        let b = create_task(&conn, &new_task("Timed B")).unwrap();

        let now_local = chrono::Local::now().date_naive();
        let mid = Local.with_ymd_and_hms(now_local.year(), now_local.month(), now_local.day(), 15, 0, 0).unwrap();
        let now = mid.with_timezone(&Utc);

        // completed entry today for B (2 hours), completed old entry for A (yesterday)
        let insert = |id: &str, task: &str, started: chrono::DateTime<Utc>, ended: Option<&str>, secs: Option<i64>| {
            conn.execute(
                "INSERT INTO time_entries (id, task_id, task_title, started_at, ended_at, seconds) VALUES (?1, ?2, 't', ?3, ?4, ?5)",
                params![id, task, started.to_rfc3339(), ended, secs],
            ).unwrap();
        };
        insert("e1", &a.id, now - chrono::Duration::hours(50), Some(&now.to_rfc3339()), Some(600));
        insert("e2", &b.id, now - chrono::Duration::hours(3), Some(&(now - chrono::Duration::hours(1)).to_rfc3339()), Some(7200));
        // unfinished non-active row ignored
        insert("e3", &a.id, now - chrono::Duration::hours(1), Some(&now.to_rfc3339()), None);
        // active timer started 2h ago same day -> adds full 7200 to task and today
        insert("e4", &a.id, now - chrono::Duration::hours(2), None, None);

        let t = time_totals(&conn, Some(&a.id), now).unwrap();
        assert_eq!(t.today_seconds, 7200 + 7200);
        assert_eq!(t.task_seconds, 600 + 7200);

        // active timer started 36h ago -> only since-midnight portion counts for today
        conn.execute("DELETE FROM time_entries WHERE id = 'e4'", []).unwrap();
        insert("e5", &b.id, now - chrono::Duration::hours(36), None, None);
        let t = time_totals(&conn, Some(&b.id), now).unwrap();
        let since_midnight = 15 * 3600;
        assert_eq!(t.today_seconds, 7200 + since_midnight);
        assert_eq!(t.task_seconds, 7200 + 36 * 3600);
    }

}
