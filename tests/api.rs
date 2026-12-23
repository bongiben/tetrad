use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use tetrad::api::{app, AppState};
use tetrad::db;
use tetrad::joplin::JoplinConfig;
use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use tower::ServiceExt;

fn default_joplin() -> JoplinConfig {
    JoplinConfig {
        base_url: "http://127.0.0.1:1".into(),
        token: None,
        notebook: "Tetrad".into(),
    }
}

fn setup_with_joplin(joplin: JoplinConfig) -> (axum::Router, tempfile::TempDir) {
    let dir = tempdir().unwrap();
    let conn = db::open_db(&dir.path().join("test.db")).unwrap();
    let state = Arc::new(AppState {
        db: Arc::new(Mutex::new(conn)),
        joplin,
        auth_token: None,
        backup_dir: dir.path().join("backups"),
        bind_addr: "127.0.0.1:3000".into(),
        config_dir: dir.path().join("config"),
        pairing_codes: Mutex::new(std::collections::HashMap::new()),
    });
    (app(state), dir)
}

fn setup() -> (axum::Router, tempfile::TempDir) {
    setup_with_joplin(default_joplin())
}

fn setup_with_auth(token: Option<String>) -> (axum::Router, tempfile::TempDir) {
    let dir = tempdir().unwrap();
    let conn = db::open_db(&dir.path().join("test.db")).unwrap();
    let state = Arc::new(AppState {
        db: Arc::new(Mutex::new(conn)),
        joplin: default_joplin(),
        auth_token: token,
        backup_dir: dir.path().join("backups"),
        bind_addr: "0.0.0.0:3000".into(),
        config_dir: dir.path().join("config"),
        pairing_codes: Mutex::new(std::collections::HashMap::new()),
    });
    (app(state), dir)
}

async fn raw_send(
    router: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<serde_json::Value>,
    extra_headers: &[(&str, &str)],
    csrf: bool,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    if csrf {
        builder = builder.header("x-requested-with", "tetrad");
    }
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    let body = match body {
        Some(b) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let resp = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

async fn send(
    router: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, String) {
    let (status, _headers, body) = raw_send(router, method, uri, body, &[], true).await;
    (status, body)
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap()
}

#[tokio::test]
async fn task_crud_flow() {
    let (router, _dir) = setup();
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({
            "title": "A", "notes": "n", "due_date": "2026-12-31",
            "is_urgent": true, "is_important": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let created = json(&body);
    assert_eq!(created["title"], "A");
    let id = created["id"].as_str().unwrap().to_string();

    let (status, body) = send(&router, Method::GET, "/api/tasks", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body).as_array().unwrap().len(), 1);

    let (status, body) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({"title": "B", "due_date": null})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let updated = json(&body);
    assert_eq!(updated["title"], "B");
    assert!(updated["due_date"].is_null());

    let (status, _) = send(&router, Method::DELETE, &format!("/api/tasks/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = send(&router, Method::GET, "/api/tasks", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json(&body).as_array().unwrap().is_empty());
    let (status, _) = send(&router, Method::DELETE, &format!("/api/tasks/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn task_validation() {
    let (router, _dir) = setup();
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &router,
        Method::PATCH,
        "/api/tasks/nope",
        Some(serde_json::json!({"title": "x"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn tags_and_bulk() {
    let (router, _dir) = setup();
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tags",
        Some(serde_json::json!({"name": " project "})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let tag = json(&body);
    assert_eq!(tag["name"], "project");
    let tag_id = tag["id"].as_str().unwrap().to_string();

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/tags",
        Some(serde_json::json!({"name": "project"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Task"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let task_id = json(&body)["id"].as_str().unwrap().to_string();

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks/bulk_tags",
        Some(serde_json::json!({"task_ids": [task_id], "tag_id": tag_id, "action": "add"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["updated"], 1);
    let (_, body) = send(&router, Method::GET, "/api/tasks", None).await;
    assert_eq!(json(&body)[0]["tags"][0]["name"], "project");

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks/bulk_tags",
        Some(serde_json::json!({"task_ids": [task_id], "tag_id": tag_id, "action": "remove"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["updated"], 1);
    let (_, body) = send(&router, Method::GET, "/api/tasks", None).await;
    assert!(json(&body)[0]["tags"].as_array().unwrap().is_empty());

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/tasks/bulk_tags",
        Some(serde_json::json!({"task_ids": [task_id], "tag_id": "missing", "action": "add"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(
        &router,
        Method::DELETE,
        &format!("/api/tags/{tag_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn import_tasks_endpoint() {
    let (router, _dir) = setup();
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/import/tasks",
        Some(serde_json::json!({"items": [
            {"title": "A", "is_urgent": true, "is_important": true, "tags": ["project"]},
            {"title": "B", "is_important": true, "tags": []}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(json(&body)["imported"], 2);
    let (_, body) = send(&router, Method::GET, "/api/tasks", None).await;
    let tasks = json(&body);
    assert_eq!(tasks.as_array().unwrap().len(), 2);
    let a = tasks
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "A")
        .unwrap();
    assert_eq!(a["tags"][0]["name"], "project");

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/import/tasks",
        Some(serde_json::json!({"items": [{"title": "   "}]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/import/tasks",
        Some(serde_json::json!({"items": [{"title": "C", "due_date": "31/12/2026"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/import/tasks",
        Some(serde_json::json!({"items": [{"title": "D", "tags": [" "]}]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn joplin_sync_without_token() {
    let (router, _dir) = setup();
    let (status, body) = send(&router, Method::POST, "/api/joplin/sync", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("Joplin token"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn joplin_sync_with_mock() {
    let mock = axum::Router::new()
        .route(
            "/folders",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({"items": [{"id": "f1", "title": "Tetrad"}]}))
            }),
        )
        .route(
            "/notes",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({"items": [{
                    "id": "J1", "parent_id": "f1", "title": "Joplin task",
                    "body": "", "todo_due": 0, "todo_completed": 0
                }]}))
            }),
        )
        .route(
            "/notes/{id}/tags",
            axum::routing::get(|| async { axum::Json(serde_json::json!({"items": []})) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, mock).await.unwrap();
    });
    let (router, _dir) = setup_with_joplin(JoplinConfig {
        base_url: format!("http://{addr}"),
        token: Some("t".into()),
        notebook: "Tetrad".into(),
    });
    let (status, body) = send(&router, Method::POST, "/api/joplin/sync", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["added"], 1);
    let (_, body) = send(&router, Method::GET, "/api/tasks", None).await;
    assert_eq!(json(&body)[0]["title"], "Joplin task");
}

#[tokio::test]
async fn stats_endpoint() {
    let (router, _dir) = setup();
    let (status, body) = send(&router, Method::GET, "/api/stats", None).await;
    assert_eq!(status, StatusCode::OK);
    let s = json(&body);
    assert_eq!(s["open"], 0);
    assert_eq!(s["weeks"].as_array().unwrap().len(), 4);

    let _ = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Active", "is_important": true})),
    )
    .await;
    let (_, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Done", "is_important": true})),
    )
    .await;
    let done_id = json(&body)["id"].as_str().unwrap().to_string();
    let _ = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{done_id}"),
        Some(serde_json::json!({"completed": true})),
    )
    .await;

    let (status, body) = send(&router, Method::GET, "/api/stats", None).await;
    assert_eq!(status, StatusCode::OK);
    let s = json(&body);
    assert_eq!(s["open"], 1);
    assert_eq!(s["completed"], 1);
    let week = &s["weeks"][3];
    assert_eq!(week["added"], 2);
    assert_eq!(week["completed"], 1);
    assert_eq!(week["net"], 1);
    let sched = s["completed_by_quadrant"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["label"] == "Schedule")
        .unwrap();
    assert_eq!(sched["count"], 1);
    assert_eq!(s["oldest_open"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn subtasks_endpoints() {
    let (router, _dir) = setup();
    let (_, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Parent", "is_important": true})),
    )
    .await;
    let task_id = json(&body)["id"].as_str().unwrap().to_string();

    let (status, body) = send(
        &router,
        Method::POST,
        &format!("/api/tasks/{task_id}/subtasks"),
        Some(serde_json::json!({"title": " Step 1 "})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let sub = json(&body);
    assert_eq!(sub["title"], "Step 1");
    assert_eq!(sub["done"], false);
    let sid = sub["id"].as_str().unwrap().to_string();

    let (status, body) = send(
        &router,
        Method::PATCH,
        &format!("/api/subtasks/{sid}"),
        Some(serde_json::json!({"done": true, "position": 5})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let s = json(&body);
    assert_eq!(s["done"], true);
    assert_eq!(s["position"], 5);
    assert!(s["completed_at"].is_string());

    let (_, body) = send(&router, Method::GET, "/api/tasks", None).await;
    let tasks = json(&body);
    assert_eq!(tasks[0]["subtasks"].as_array().unwrap().len(), 1);
    assert_eq!(tasks[0]["subtasks"][0]["done"], true);

    let (status, _) = send(
        &router,
        Method::POST,
        &format!("/api/tasks/{task_id}/subtasks"),
        Some(serde_json::json!({"title": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/tasks/missing/subtasks",
        Some(serde_json::json!({"title": "x"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &router,
        Method::PATCH,
        "/api/subtasks/missing",
        Some(serde_json::json!({"done": true})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &router,
        Method::PATCH,
        &format!("/api/subtasks/{sid}"),
        Some(serde_json::json!({"title": "  "})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(&router, Method::DELETE, &format!("/api/subtasks/{sid}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(&router, Method::DELETE, &format!("/api/subtasks/{sid}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn due_time_and_timer_endpoints() {
    let (router, _dir) = setup();
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Timed", "due_date": "2026-12-21", "due_time": "09:30"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let t = json(&body);
    assert_eq!(t["due_time"], "09:30");
    let id = t["id"].as_str().unwrap().to_string();

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Bad", "due_time": "25:00"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Bad", "due_time": "9:30"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, body) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({"due_time": null})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(json(&body)["due_time"].is_null());

    let (status, body) = send(&router, Method::GET, "/api/timer", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json(&body).is_null());
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/timer/start",
        Some(serde_json::json!({"task_id": id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let active = json(&body);
    assert_eq!(active["task_id"], id.as_str());
    assert!(active["ended_at"].is_null());
    let started_at = active["started_at"].as_str().unwrap();
    assert!(
        !started_at.contains('.'),
        "started_at should be whole seconds: {started_at}"
    );
    let (status, body) = send(&router, Method::GET, "/api/timer", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["id"], active["id"]);
    let (status, body) = send(&router, Method::POST, "/api/timer/stop", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json(&body)["seconds"].as_i64().unwrap() >= 0);
    let (status, body) = send(&router, Method::GET, "/api/timer", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(json(&body).is_null());
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/timer/start",
        Some(serde_json::json!({"task_id": "missing"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn auth_flow_csrf_and_security_headers() {
    let (router, _dir) = setup_with_auth(Some("secret".into()));

    // Unauthenticated API → 401 with security headers
    let (status, headers, _) =
        raw_send(&router, Method::GET, "/api/tasks", None, &[], true).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        headers.get("x-content-type-options").unwrap(),
        "nosniff"
    );
    assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
    assert!(headers
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("default-src 'self'"));

    // Unauthenticated page → redirect to /login
    let (status, headers, _) = raw_send(&router, Method::GET, "/", None, &[], true).await;
    assert!(status.is_redirection());
    assert_eq!(headers.get("location").unwrap(), "/login");
    let (status, _, body) = raw_send(&router, Method::GET, "/login", None, &[], true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Access token"));

    // Wrong token → 401, no cookie
    let login_req = |token: &str| {
        Request::builder()
            .method(Method::POST)
            .uri("/login")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("token={token}")))
            .unwrap()
    };
    let resp = router.clone().oneshot(login_req("wrong")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    assert!(resp.headers().get("set-cookie").is_none());

    // Correct token → redirect + HttpOnly SameSite=Lax cookie
    let resp = router.clone().oneshot(login_req("secret")).await.unwrap();
    assert!(resp.status().is_redirection());
    let set_cookie = resp
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie.contains("fm_session="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    let cookie = set_cookie.split(';').next().unwrap().to_string();

    // Cookie unlocks GET
    let (status, _, _) = raw_send(
        &router,
        Method::GET,
        "/api/tasks",
        None,
        &[("cookie", &cookie)],
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // CSRF: POST with cookie but no header → 403; with header → 201
    let (status, _, _) = raw_send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "X"})),
        &[("cookie", &cookie)],
        false,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = raw_send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "X"})),
        &[("cookie", &cookie)],
        true,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Bearer token works
    let (status, _, _) = raw_send(
        &router,
        Method::GET,
        "/api/tasks",
        None,
        &[("authorization", "Bearer secret")],
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Logout clears cookie
    let (status, headers, _) = raw_send(
        &router,
        Method::POST,
        "/logout",
        None,
        &[("cookie", &cookie)],
        true,
    )
    .await;
    assert!(status.is_redirection());
    assert!(headers
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));
    // Logout revokes the server-side session
    let (status, _, _) = raw_send(
        &router,
        Method::GET,
        "/api/tasks",
        None,
        &[("cookie", &cookie)],
        true,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn csrf_enforced_without_auth_and_loopback_has_no_login() {
    let (router, _dir) = setup();
    let (status, _, _) = raw_send(&router, Method::GET, "/api/tasks", None, &[], true).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = raw_send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "No header"})),
        &[],
        false,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn completion_note_position_and_auto_move() {
    let (router, _dir) = setup();
    let today = chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string();
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({
            "title": "Scheduled today", "due_date": today,
            "is_urgent": false, "is_important": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = json(&body)["id"].as_str().unwrap().to_string();
    let position = json(&body)["position"].as_i64().unwrap();

    let (status, body) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({"completion_note": " finished ", "position": 77})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let t = json(&body);
    assert_eq!(t["completion_note"], "finished");
    assert_eq!(t["position"], 77);
    assert!(position <= 77);

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/auto-move",
        Some(serde_json::json!({"window_days": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["moved"], 1);
    let (_, body) = send(&router, Method::GET, "/api/tasks", None).await;
    assert_eq!(json(&body)[0]["is_urgent"], true);

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/auto-move",
        Some(serde_json::json!({"window_days": 31})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({
            "title": "Instant done", "completed": true, "completion_note": "note"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let t = json(&body);
    assert_eq!(t["completed"], true);
    assert!(t["completed_at"].is_string());
    assert_eq!(t["completion_note"], "note");
}

#[tokio::test]
async fn manual_time_entry_endpoints() {
    let (router, _dir) = setup();
    let (_, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "T"})),
    )
    .await;
    let task_id = json(&body)["id"].as_str().unwrap().to_string();

    let (status, body) = send(
        &router,
        Method::POST,
        &format!("/api/tasks/{task_id}/time"),
        Some(serde_json::json!({"seconds": 900})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let entry_id = json(&body)["id"].as_str().unwrap().to_string();
    let (status, body) = send(&router, Method::GET, "/api/time_entries", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body).as_array().unwrap().len(), 1);

    let (status, body) = send(
        &router,
        Method::PATCH,
        &format!("/api/time_entries/{entry_id}"),
        Some(serde_json::json!({"seconds": 1800})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["seconds"], 1800);

    let (status, _) = send(
        &router,
        Method::PATCH,
        &format!("/api/time_entries/{entry_id}"),
        Some(serde_json::json!({"seconds": -1})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/tasks/missing/time",
        Some(serde_json::json!({"seconds": 60})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &router,
        Method::DELETE,
        &format!("/api/time_entries/{entry_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &router,
        Method::DELETE,
        &format!("/api/time_entries/{entry_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn restore_deleted_task() {
    let (router, _dir) = setup();
    let (_, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Restore API"})),
    )
    .await;
    let id = json(&body)["id"].as_str().unwrap().to_string();
    let _ = send(
        &router,
        Method::POST,
        &format!("/api/tasks/{id}/subtasks"),
        Some(serde_json::json!({"title": "step"})),
    )
    .await;
    let (status, _) = send(&router, Method::DELETE, &format!("/api/tasks/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = send(
        &router,
        Method::POST,
        &format!("/api/tasks/{id}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let t = json(&body);
    assert_eq!(t["id"], id.as_str());
    assert_eq!(t["subtasks"].as_array().unwrap().len(), 1);
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/tasks/missing/restore",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn inbox_commit_outcome_usage_and_weekly_review() {
    let (router, _dir) = setup();
    let today = chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string();
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Capture", "is_inbox": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let t = json(&body);
    assert_eq!(t["is_inbox"], true);
    let id = t["id"].as_str().unwrap().to_string();

    let (status, body) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({
            "is_inbox": false,
            "committed_for": today,
            "completion_outcome": "blocked",
            "completed": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let t = json(&body);
    assert_eq!(t["is_inbox"], false);
    assert_eq!(t["committed_for"], today.as_str());
    assert_eq!(t["completion_outcome"], "blocked");

    let (status, _) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({"completion_outcome": "bogus"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({"committed_for": "2026/12/21"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/usage",
        Some(serde_json::json!({"event": "quick_capture"})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/usage",
        Some(serde_json::json!({"event": "bogus"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, body) = send(&router, Method::GET, "/api/stats", None).await;
    assert_eq!(status, StatusCode::OK);
    let s = json(&body);
    assert_eq!(s["usage_this_week"][0]["event"], "quick_capture");
    assert_eq!(s["usage_this_week"][0]["count"], 1);

    let (status, body) = send(&router, Method::GET, "/api/weekly-review/2026-12-21", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["state"], serde_json::json!({}));
    let (status, _) = send(
        &router,
        Method::PUT,
        "/api/weekly-review/2026-12-21",
        Some(serde_json::json!({"steps": {"process_inbox": true}, "outcomes": "x"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = send(&router, Method::GET, "/api/weekly-review/2026-12-21", None).await;
    assert_eq!(json(&body)["state"]["steps"]["process_inbox"], true);
    let (status, _) = send(&router, Method::GET, "/api/weekly-review/bad", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn work_status_notes_and_transitions() {
    let (router, _dir) = setup();
    let (_, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Status task"})),
    )
    .await;
    let id = json(&body)["id"].as_str().unwrap().to_string();

    let (status, _) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({"work_status": "paused"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, body) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({"work_status": "paused", "status_note": "Which account?"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let t = json(&body);
    assert_eq!(t["work_status"], "paused");
    assert_eq!(t["status_note"], "Which account?");

    // Completing a task automatically clears its active status/note.
    let (status, body) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{id}"),
        Some(serde_json::json!({"completed": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let t = json(&body);
    assert_eq!(t["work_status"], "");
    assert_eq!(t["completed"], true);
    assert!(t["status_note"].is_null());

    let (_, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Waiting task"})),
    )
    .await;
    let wid = json(&body)["id"].as_str().unwrap().to_string();
    let (status, _) = send(
        &router,
        Method::PATCH,
        &format!("/api/tasks/{wid}"),
        Some(serde_json::json!({"work_status": "paused", "status_note": "Waiting on Sam"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, body) = send(&router, Method::GET, "/api/stats", None).await;
    let s = json(&body);
    let paused = s["status_tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["title"] == "Waiting task")
        .unwrap();
    assert_eq!(paused["work_status"], "paused");
    assert_eq!(paused["status_note"], "Waiting on Sam");
    let outcomes = s["outcomes_this_week"].as_array().unwrap();
    assert!(outcomes
        .iter()
        .any(|o| o["outcome"] == "paused" && o["count"].as_u64().unwrap() >= 1));
}

#[tokio::test]
async fn backup_endpoint_creates_valid_sqlite_copy() {
    let (router, dir) = setup();
    let _ = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Backup task"})),
    )
    .await;
    let (status, body) = send(&router, Method::POST, "/api/backup", None).await;
    assert_eq!(status, StatusCode::OK);
    let v = json(&body);
    let path = v["path"].as_str().unwrap();
    assert!(std::path::Path::new(path).exists());
    let conn = rusqlite::Connection::open(path).unwrap();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM tasks WHERE title = 'Backup task'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
    assert!(dir.path().join("backups").exists());
    let (status, body) = send(&router, Method::GET, "/api/backups", None).await;
    assert_eq!(status, StatusCode::OK);
    let v = json(&body);
    assert_eq!(v["keep"], 14);
    assert_eq!(v["every_hours"], 12);
    let list = v["backups"].as_array().unwrap();
    assert!(list.iter().any(|b| b["filename"] == v["backups"][0]["filename"]));
    assert!(!list.is_empty());
    assert!(list[0]["size"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn static_assets_served() {
    let (router, _dir) = setup();
    let (status, body) = send(&router, Method::GET, "/", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>Tetrad</title>"));
    let (status, _) = send(&router, Method::GET, "/app.js", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(&router, Method::GET, "/style.css", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn time_totals_counts_manual_entries_and_task_filter() {
    let (router, _dir) = setup();
    let (_, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Timed A"})),
    )
    .await;
    let a = json(&body)["id"].as_str().unwrap().to_string();
    let (_, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(serde_json::json!({"title": "Timed B"})),
    )
    .await;
    let b = json(&body)["id"].as_str().unwrap().to_string();
    let (st, _) = send(
        &router,
        Method::POST,
        &format!("/api/tasks/{a}/time"),
        Some(serde_json::json!({"seconds": 600})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = send(
        &router,
        Method::POST,
        &format!("/api/tasks/{b}/time"),
        Some(serde_json::json!({"seconds": 300})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (status, body) = send(
        &router,
        Method::GET,
        &format!("/api/time_totals?task_id={a}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let v = json(&body);
    assert_eq!(v["today_seconds"], 900);
    assert_eq!(v["task_seconds"], 600);

    let (status, body) = send(&router, Method::GET, "/api/time_totals", None).await;
    assert_eq!(status, StatusCode::OK);
    let v = json(&body);
    assert_eq!(v["task_seconds"], 0);
    assert!(v["today_seconds"].as_i64().unwrap() >= 900);
}

#[tokio::test]
async fn completing_task_stops_its_active_timer() {
    let (router, _dir) = setup();
    let (_, body) = send(&router, Method::POST, "/api/tasks", Some(serde_json::json!({"title": "Timer complete"}))).await;
    let id = json(&body)["id"].as_str().unwrap().to_string();
    let (st, _) = send(&router, Method::POST, "/api/timer/start", Some(serde_json::json!({"task_id": id}))).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send(&router, Method::PATCH, &format!("/api/tasks/{id}"), Some(serde_json::json!({"completed": true}))).await;
    assert_eq!(st, StatusCode::OK);
    let (st, body) = send(&router, Method::GET, "/api/timer", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(json(&body).is_null(), "active timer should be stopped on complete");
}

#[tokio::test]
async fn deleting_task_stops_its_active_timer() {
    let (router, _dir) = setup();
    let (_, body) = send(&router, Method::POST, "/api/tasks", Some(serde_json::json!({"title": "Timer delete"}))).await;
    let id = json(&body)["id"].as_str().unwrap().to_string();
    let (st, _) = send(&router, Method::POST, "/api/timer/start", Some(serde_json::json!({"task_id": id}))).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send(&router, Method::DELETE, &format!("/api/tasks/{id}"), None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (st, body) = send(&router, Method::GET, "/api/timer", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(json(&body).is_null(), "active timer should be stopped on delete");
}

#[tokio::test]
async fn pairing_code_is_one_time_and_logs_in() {
    let dir = tempdir().unwrap();
    let conn = db::open_db(&dir.path().join("test.db")).unwrap();
    let state = Arc::new(AppState {
        db: Arc::new(Mutex::new(conn)),
        joplin: default_joplin(),
        auth_token: Some("sekret".into()),
        backup_dir: dir.path().join("backups"),
        bind_addr: "0.0.0.0:3000".into(),
        config_dir: dir.path().join("config"),
        pairing_codes: Mutex::new(std::collections::HashMap::new()),
    });
    let code = state.new_pairing_code();
    let router = app(state);
    let (status, headers, _body) =
        raw_send(&router, Method::GET, &format!("/login?pair={code}"), None, &[], false).await;
    assert!(status.is_redirection());
    let cookie = headers
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(cookie.contains("fm_session="), "missing session cookie: {cookie}");
    // Same pairing code cannot be reused
    let (status, _headers, _body) =
        raw_send(&router, Method::GET, &format!("/login?pair={code}"), None, &[], false).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _headers, _body) =
        raw_send(&router, Method::GET, "/login?pair=not-a-real-code", None, &[], false).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn onboarding_endpoint_is_local_only_and_hides_token() {
    let (router, _dir) = setup();
    let (status, body) = send(&router, Method::GET, "/api/onboarding", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["phone_enabled"], false);

    let (router, _dir) = setup_with_auth(Some("sekret".into()));
    let (status, _body) = send(&router, Method::GET, "/api/onboarding", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _headers, _body) = raw_send(
        &router,
        Method::GET,
        "/api/onboarding",
        None,
        &[("authorization", "Bearer sekret")],
        false,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn joplin_config_saves_url_notebook_and_token_without_echoing_token() {
    let (router, dir) = setup();
    let (status, body) = send(
        &router,
        Method::PUT,
        "/api/joplin/config",
        Some(serde_json::json!({
            "url": "http://127.0.0.1:41184/",
            "notebook": "MyNotes",
            "token": "joplin-secret-token"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("joplin-secret-token"), "token leaked in response: {body}");
    let v = json(&body);
    assert_eq!(v["url"], "http://127.0.0.1:41184");
    assert_eq!(v["notebook"], "MyNotes");
    assert_eq!(v["token_set"], true);
    let token_file = dir.path().join("config").join("joplin-token");
    assert_eq!(std::fs::read_to_string(&token_file).unwrap(), "joplin-secret-token");
    let (_, body) = send(&router, Method::GET, "/api/joplin/config", None).await;
    let v = json(&body);
    assert_eq!(v["notebook"], "MyNotes");
    assert_eq!(v["token_set"], true);
    assert!(!body.contains("joplin-secret-token"));
    let (status, _body) = send(
        &router,
        Method::PUT,
        "/api/joplin/config",
        Some(serde_json::json!({
            "url": "ftp://bad",
            "notebook": "x"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = send(
        &router,
        Method::PUT,
        "/api/joplin/config",
        Some(serde_json::json!({
            "url": "http://127.0.0.1:41184",
            "notebook": "MyNotes",
            "clear_token": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["token_set"], false);
    assert!(!token_file.exists());
}
