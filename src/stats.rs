use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};
use rusqlite::Connection;
use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
pub struct WeekStat {
    pub week_start: String,
    pub added: usize,
    pub completed: usize,
    pub net: i64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct QuadStat {
    pub label: String,
    pub count: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct TimeStat {
    pub name: String,
    pub seconds: i64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct UsageStat {
    pub event: String,
    pub count: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct OutcomeStat {
    pub outcome: String,
    pub count: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct StatusTask {
    pub id: String,
    pub title: String,
    pub work_status: String,
    pub status_note: Option<String>,
    pub due_date: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct OldOpen {
    pub title: String,
    pub created_at: String,
    pub due_date: Option<String>,
}

#[derive(Serialize, Debug, PartialEq, Default, Clone)]
pub struct InsightCounts {
    pub moved: usize,
    pub auto_moved: usize,
    pub rescheduled: usize,
    pub retitled: usize,
    pub recategorised: usize,
    pub completed: usize,
    pub added: usize,
    pub deleted: usize,
    pub status_changes: usize,
    pub step_nests: usize,
    pub step_pull_outs: usize,
    pub step_reorders: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct MovePair {
    pub from: String,
    pub to: String,
    pub count: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct StepInsights {
    pub tasks_with_steps: usize,
    pub total_steps: usize,
    pub done_steps: usize,
    pub too_big: usize,
    pub too_big_without_steps: usize,
    pub max_steps_task: Option<String>,
    pub max_steps: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct CategoryCount {
    pub name: String,
    pub count: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Stats {
    pub open: usize,
    pub completed: usize,
    pub overdue: usize,
    pub due_today: usize,
    pub stale_open: usize,
    pub avg_open_age_days: f64,
    pub weeks: Vec<WeekStat>,
    pub completed_by_quadrant: Vec<QuadStat>,
    pub oldest_open: Vec<OldOpen>,
    pub time_this_week_seconds: i64,
    pub avg_seconds_per_completed: f64,
    pub time_by_category: Vec<TimeStat>,
    pub usage_this_week: Vec<UsageStat>,
    pub outcomes_this_week: Vec<OutcomeStat>,
    pub status_tasks: Vec<StatusTask>,
    pub insights_this_week: InsightCounts,
    pub insights_last_week: InsightCounts,
    pub move_pairs_this_week: Vec<MovePair>,
    pub step_insights: StepInsights,
    pub category_counts: Vec<CategoryCount>,
}

fn local_date(ts: &str) -> Option<NaiveDate> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(ts) {
        return Some(dt.with_timezone(&Local).date_naive());
    }
    let head: String = ts.chars().take(10).collect();
    NaiveDate::parse_from_str(&head, "%Y-%m-%d").ok()
}

pub fn compute(conn: &Connection) -> rusqlite::Result<Stats> {
    let today = Local::now().date_naive();
    let today_s = today.format("%Y-%m-%d").to_string();

    let mut open = 0usize;
    let mut completed = 0usize;
    let mut overdue = 0usize;
    let mut due_today = 0usize;
    let mut stale_open = 0usize;
    let mut age_sum = 0i64;
    let mut quad_counts = [0usize; 4];
    let mut oldest_open: Vec<OldOpen> = Vec::new();
    let mut status_tasks: Vec<StatusTask> = Vec::new();

    {
        let mut stmt = conn.prepare(
            "SELECT title, is_urgent, is_important, due_date, completed_at, created_at,
                    id, work_status, status_note FROM tasks",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)? != 0,
                r.get::<_, i64>(2)? != 0,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })?;
        for row in rows {
            let (
                title,
                urgent,
                important,
                due_date,
                completed_at,
                created_at,
                id,
                work_status,
                status_note,
            ) = row?;
            if completed_at.is_some() {
                completed += 1;
                let idx = match (urgent, important) {
                    (true, true) => 0,
                    (false, true) => 1,
                    (true, false) => 2,
                    (false, false) => 3,
                };
                quad_counts[idx] += 1;
            } else if work_status == "dropped" {
                // dropped tasks are not open work
            } else {
                if work_status != "" {
                    status_tasks.push(StatusTask {
                        id,
                        title: title.clone(),
                        work_status: work_status.clone(),
                        status_note: status_note.clone(),
                        due_date: due_date.clone(),
                    });
                }
                open += 1;
                if let Some(d) = &due_date {
                    if d.as_str() < today_s.as_str() {
                        overdue += 1;
                    }
                    if d.as_str() == today_s.as_str() {
                        due_today += 1;
                    }
                }
                if let Some(created) = local_date(&created_at) {
                    let age = (today - created).num_days();
                    age_sum += age;
                    if age > 30 {
                        stale_open += 1;
                    }
                }
                oldest_open.push(OldOpen {
                    title,
                    created_at,
                    due_date,
                });
            }
        }
    }

    oldest_open.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    oldest_open.truncate(5);

    let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
    let week_starts: Vec<NaiveDate> = (0..4)
        .rev()
        .map(|w| monday - Duration::days(7 * w))
        .collect();
    let mut week_added = vec![0usize; 4];
    let mut week_completed = vec![0usize; 4];

    {
        let mut stmt = conn.prepare("SELECT event, created_at FROM task_events")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (event, created_at) = row?;
            let Some(date) = local_date(&created_at) else {
                continue;
            };
            for (i, start) in week_starts.iter().enumerate() {
                let end = *start + Duration::days(7);
                if date >= *start && date < end {
                    if event == "created" {
                        week_added[i] += 1;
                    } else if event == "completed" {
                        week_completed[i] += 1;
                    }
                }
            }
        }
    }

    let weeks = week_starts
        .iter()
        .enumerate()
        .map(|(i, start)| WeekStat {
            week_start: start.format("%Y-%m-%d").to_string(),
            added: week_added[i],
            completed: week_completed[i],
            net: week_added[i] as i64 - week_completed[i] as i64,
        })
        .collect();

    let labels = ["Do Now", "Schedule", "Batch", "Drop"];
    let completed_by_quadrant = labels
        .iter()
        .enumerate()
        .map(|(i, label)| QuadStat {
            label: label.to_string(),
            count: quad_counts[i],
        })
        .collect();

    let avg_open_age_days = if open > 0 {
        age_sum as f64 / open as f64
    } else {
        0.0
    };

    let mut total_seconds = 0i64;
    let mut time_this_week_seconds = 0i64;
    {
        let mut stmt =
            conn.prepare("SELECT ended_at, seconds FROM time_entries WHERE seconds IS NOT NULL")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<i64>>(1)?))
        })?;
        for row in rows {
            let (ended_at, seconds) = row?;
            let secs = seconds.unwrap_or(0);
            total_seconds += secs;
            if let Some(end) = ended_at {
                if let Some(date) = local_date(&end) {
                    let end_week = monday + Duration::days(7);
                    if date >= monday && date < end_week {
                        time_this_week_seconds += secs;
                    }
                }
            }
        }
    }
    let avg_seconds_per_completed = if completed > 0 {
        total_seconds as f64 / completed as f64
    } else {
        0.0
    };
    let time_by_category = {
        let mut stmt = conn.prepare(
            "SELECT g.name, SUM(te.seconds) AS total
             FROM time_entries te
             JOIN tasks t ON t.id = te.task_id
             JOIN task_tags tt ON tt.task_id = t.id
             JOIN tags g ON g.id = tt.tag_id
             WHERE te.seconds IS NOT NULL
               AND g.name IN ('admin-finance','health','home','kids','job-study','projects','garden-hobbies')
             GROUP BY g.name ORDER BY total DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TimeStat {
                name: r.get(0)?,
                seconds: r.get(1)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    let usage_this_week = {
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut stmt = conn.prepare("SELECT event, created_at FROM usage_events")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (event, created_at) = row?;
            if let Some(date) = local_date(&created_at) {
                let end_week = monday + Duration::days(7);
                if date >= monday && date < end_week {
                    *counts.entry(event).or_insert(0) += 1;
                }
            }
        }
        let mut v: Vec<UsageStat> = counts
            .into_iter()
            .map(|(event, count)| UsageStat { event, count })
            .collect();
        v.sort_by(|a, b| b.count.cmp(&a.count).then(a.event.cmp(&b.event)));
        v
    };

    let outcomes_this_week = {
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut stmt =
            conn.prepare("SELECT data, created_at FROM task_events WHERE event = 'status'")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (outcome, created_at) = row?;
            if outcome.trim().is_empty() {
                continue;
            }
            if let Some(date) = local_date(&created_at) {
                let end_week = monday + Duration::days(7);
                if date >= monday && date < end_week {
                    *counts.entry(outcome).or_insert(0) += 1;
                }
            }
        }
        let mut v: Vec<OutcomeStat> = counts
            .into_iter()
            .map(|(outcome, count)| OutcomeStat { outcome, count })
            .collect();
        v.sort_by(|a, b| b.count.cmp(&a.count).then(a.outcome.cmp(&b.outcome)));
        v
    };

    let category_names = [
        "admin-finance",
        "health",
        "home",
        "kids",
        "job-study",
        "projects",
        "garden-hobbies",
    ];
    let next_monday = monday + Duration::days(7);
    let last_monday = monday - Duration::days(7);
    let mut insights_this_week = InsightCounts::default();
    let mut insights_last_week = InsightCounts::default();
    let mut move_pair_counts: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    let quad_label = |key: &str| match key.trim() {
        "1,1" => "Do Now",
        "0,1" => "Schedule",
        "1,0" => "Batch",
        "0,0" => "Drop",
        _ => "",
    };
    {
        let mut stmt = conn.prepare("SELECT event, data, created_at FROM task_events")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (event, data, created_at) = row?;
            let Some(date) = local_date(&created_at) else {
                continue;
            };
            let is_this = date >= monday && date < next_monday;
            let is_last = date >= last_monday && date < monday;
            if !is_this && !is_last {
                continue;
            }
            let target = if is_this {
                &mut insights_this_week
            } else {
                &mut insights_last_week
            };
            match event.as_str() {
                "moved" => {
                    if data.starts_with("auto:") {
                        target.auto_moved += 1;
                    } else {
                        target.moved += 1;
                        if is_this {
                            if let Some((from_key, to_key)) = data.split_once("->") {
                                let from = quad_label(from_key);
                                let to = quad_label(to_key);
                                if !from.is_empty() && !to.is_empty() {
                                    *move_pair_counts
                                        .entry((from.to_string(), to.to_string()))
                                        .or_insert(0) += 1;
                                }
                            }
                        }
                    }
                }
                "rescheduled" => target.rescheduled += 1,
                "retitled" => target.retitled += 1,
                "tagged" => {
                    let tag = data.split_once(':').map(|(_, t)| t).unwrap_or("");
                    if category_names.contains(&tag) {
                        target.recategorised += 1
                    }
                }
                "completed" => target.completed += 1,
                "created" => target.added += 1,
                "deleted" => target.deleted += 1,
                "status" => {
                    if !data.trim().is_empty() {
                        target.status_changes += 1
                    }
                }
                _ => {}
            }
        }
    }
    {
        let mut stmt = conn.prepare("SELECT event, created_at FROM usage_events")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (event, created_at) = row?;
            let Some(date) = local_date(&created_at) else {
                continue;
            };
            let is_this = date >= monday && date < next_monday;
            let is_last = date >= last_monday && date < monday;
            if !is_this && !is_last {
                continue;
            }
            let target = if is_this {
                &mut insights_this_week
            } else {
                &mut insights_last_week
            };
            match event.as_str() {
                "nest_step" => target.step_nests += 1,
                "pull_out_step" => target.step_pull_outs += 1,
                "step_reorder" => target.step_reorders += 1,
                _ => {}
            }
        }
    }
    let mut move_pairs_this_week: Vec<MovePair> = move_pair_counts
        .into_iter()
        .map(|((from, to), count)| MovePair { from, to, count })
        .collect();
    move_pairs_this_week.sort_by(|a, b| b.count.cmp(&a.count).then(a.from.cmp(&b.from)));

    let (step_insights, category_counts) = {
        let step_row: (usize, i64, usize, usize, usize) = conn.query_row(
            "SELECT
               (SELECT COUNT(DISTINCT s.task_id) FROM subtasks s
                 JOIN tasks t ON t.id = s.task_id
                WHERE t.completed_at IS NULL AND t.work_status != 'dropped'),
               (SELECT COALESCE(SUM(done), 0) FROM subtasks s
                 JOIN tasks t ON t.id = s.task_id
                WHERE t.completed_at IS NULL AND t.work_status != 'dropped'),
               (SELECT COUNT(*) FROM subtasks s
                 JOIN tasks t ON t.id = s.task_id
                WHERE t.completed_at IS NULL AND t.work_status != 'dropped'),
               (SELECT COUNT(*) FROM tasks WHERE completed_at IS NULL AND work_status = 'too_big'),
               (SELECT COUNT(*) FROM tasks t
                WHERE completed_at IS NULL AND work_status = 'too_big'
                  AND NOT EXISTS (SELECT 1 FROM subtasks s WHERE s.task_id = t.id))",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)? as usize,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)? as usize,
                    r.get::<_, i64>(3)? as usize,
                    r.get::<_, i64>(4)? as usize,
                ))
            },
        )?;
        let max_row: Option<(String, usize)> = conn
            .query_row(
                "SELECT t.title, COUNT(s.id) AS c
                 FROM tasks t JOIN subtasks s ON s.task_id = t.id
                 WHERE t.completed_at IS NULL AND t.work_status != 'dropped'
                 GROUP BY t.id ORDER BY c DESC, t.title ASC LIMIT 1",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)),
            )
            .ok();
        let steps = StepInsights {
            tasks_with_steps: step_row.0,
            done_steps: step_row.1 as usize,
            total_steps: step_row.2,
            too_big: step_row.3,
            too_big_without_steps: step_row.4,
            max_steps_task: max_row.as_ref().map(|x| x.0.clone()),
            max_steps: max_row.map(|x| x.1).unwrap_or(0),
        };
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT g.name, COUNT(*) FROM task_tags tt
             JOIN tags g ON g.id = tt.tag_id
             JOIN tasks t ON t.id = tt.task_id
             WHERE t.completed_at IS NULL AND t.work_status != 'dropped'
               AND g.name IN ('admin-finance','health','home','kids','job-study','projects','garden-hobbies')
             GROUP BY g.name ORDER BY COUNT(*) DESC, g.name ASC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)))?;
        for row in rows {
            let (name, count) = row?;
            counts.insert(name, count);
        }
        let mut cats: Vec<CategoryCount> = counts
            .into_iter()
            .map(|(name, count)| CategoryCount { name, count })
            .collect();
        cats.sort_by(|a, b| b.count.cmp(&a.count).then(a.name.cmp(&b.name)));
        (steps, cats)
    };

    Ok(Stats {
        open,
        completed,
        overdue,
        due_today,
        stale_open,
        avg_open_age_days,
        weeks,
        completed_by_quadrant,
        oldest_open,
        time_this_week_seconds,
        avg_seconds_per_completed,
        time_by_category,
        usage_this_week,
        outcomes_this_week,
        status_tasks,
        insights_this_week,
        insights_last_week,
        move_pairs_this_week,
        step_insights,
        category_counts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{self, NewTask, TaskPatch};
    use chrono::{Duration, Local};
    use rusqlite::params;

    fn mem() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();
        conn
    }

    fn new_task(title: &str, due: Option<String>, urgent: bool, important: bool) -> NewTask {
        NewTask {
            title: title.into(),
            notes: String::new(),
            due_date: due,
            due_time: None,
            is_urgent: urgent,
            is_important: important,
            completed: false,
            completion_note: None,
            is_inbox: false,
        }
    }

    #[test]
    fn stats_counts_and_weeks() {
        let conn = mem();
        let today = Local::now().date_naive();
        let yesterday = (today - Duration::days(1)).format("%Y-%m-%d").to_string();
        let today_s = today.format("%Y-%m-%d").to_string();
        let future = (today + Duration::days(10)).format("%Y-%m-%d").to_string();

        let a =
            db::create_task(&conn, &new_task("A overdue", Some(yesterday), true, true)).unwrap();
        let _b = db::create_task(&conn, &new_task("B today", Some(today_s), false, true)).unwrap();
        let c = db::create_task(&conn, &new_task("C done", Some(future), false, true)).unwrap();
        db::update_task(
            &conn,
            &c.id,
            &TaskPatch {
                completed: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let old_ts = (today - Duration::days(45))
            .format("%Y-%m-%dT10:00:00Z")
            .to_string();
        conn.execute(
            "INSERT INTO tasks (id, title, created_at, updated_at) VALUES ('old1', 'Old open', ?1, ?1)",
            params![old_ts],
        )
        .unwrap();

        let home_tag = db::create_tag(&conn, "home").unwrap();
        db::bulk_tag(&conn, &[c.id.clone()], &home_tag.id, true).unwrap();
        let now_iso = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO time_entries (id, task_id, task_title, started_at, ended_at, seconds)
             VALUES ('te1', ?1, 'C done', ?2, ?3, 3600)",
            params![c.id, now_iso, now_iso],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO time_entries (id, task_id, task_title, started_at, ended_at, seconds)
             VALUES ('te2', ?1, 'C done', ?2, ?3, 1800)",
            params![c.id, now_iso, now_iso],
        )
        .unwrap();

        let s = compute(&conn).unwrap();
        assert_eq!(s.open, 3);
        assert_eq!(s.completed, 1);
        assert_eq!(s.overdue, 1);
        assert_eq!(s.due_today, 1);
        assert_eq!(s.stale_open, 1);
        assert!(s.avg_open_age_days >= 14.0);
        assert_eq!(s.weeks.len(), 4);
        let this_week = s.weeks.last().unwrap();
        assert_eq!(this_week.added, 3);
        assert_eq!(this_week.completed, 1);
        assert_eq!(this_week.net, 2);
        let schedule = s
            .completed_by_quadrant
            .iter()
            .find(|q| q.label == "Schedule")
            .unwrap();
        assert_eq!(schedule.count, 1);
        assert_eq!(s.oldest_open[0].title, "Old open");
        assert!(!s.oldest_open.is_empty());
        assert_eq!(s.time_this_week_seconds, 5400);
        assert_eq!(s.avg_seconds_per_completed, 5400.0);
        assert_eq!(
            s.time_by_category,
            vec![TimeStat {
                name: "home".into(),
                seconds: 5400
            }]
        );
        let _ = a;
    }
}
