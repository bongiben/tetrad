use crate::api::AppState;
use crate::db;
use axum::extract::{ConnectInfo, Form, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::net::SocketAddr;
use std::sync::Arc;

pub const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;

/// Marker inserted by `gate`: true only for a direct connection from 127.0.0.1
/// with no proxy headers. A same-host reverse proxy must not inherit the
/// desktop auth bypass.
#[derive(Clone, Copy, Debug)]
pub struct DirectLoopback(pub bool);

fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn has_proxy_headers(req: &Request) -> bool {
    ["forwarded", "x-forwarded-for", "x-forwarded-host", "x-real-ip"]
        .iter()
        .any(|name| req.headers().contains_key(*name))
}

fn is_https_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

fn cookie_from_headers(headers: &HeaderMap) -> Option<String> {
    let cookies = headers.get(header::COOKIE).and_then(|v| v.to_str().ok())?;
    for pair in cookies.split(';') {
        let pair = pair.trim();
        if let Some(val) = pair.strip_prefix("fm_session=") {
            return Some(val.to_string());
        }
    }
    None
}

fn session_cookie(session_id: &str, secure: bool) -> String {
    format!(
        "fm_session={session_id}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_TTL_SECS}{}",
        if secure { "; Secure" } else { "" }
    )
}

fn session_redirect(state: &AppState, secure: bool) -> Response {
    let session_id = {
        let conn = state.db.lock().unwrap();
        match db::create_session(&conn, SESSION_TTL_SECS) {
            Ok(id) => id,
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response();
            }
        }
    };
    let mut res = Redirect::to("/").into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&session_cookie(&session_id, secure)).unwrap(),
    );
    res
}

pub async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self'; img-src 'self' data:; form-action 'self'; base-uri 'none'",
        ),
    );
    // Always serve fresh HTML/JS/CSS and API data; avoids a stale tab running
    // an older frontend against a newer server after an upgrade.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

pub async fn gate(State(state): State<Arc<AppState>>, mut req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();

    let loopback = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip().is_loopback())
        .unwrap_or(false);
    let direct_loopback = loopback && !has_proxy_headers(&req);
    req.extensions_mut().insert(DirectLoopback(direct_loopback));

    let mutating = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    if (path.starts_with("/api/") && mutating) || (path == "/logout" && method == Method::POST) {
        let ok = req
            .headers()
            .get("x-requested-with")
            .and_then(|v| v.to_str().ok())
            == Some("tetrad");
        if !ok {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "missing X-Requested-With header" })),
            )
                .into_response();
        }
    }

    if path == "/login" {
        return next.run(req).await;
    }

    // Direct desktop requests on the same computer skip login when LAN mode
    // is enabled. Requests carrying proxy headers must authenticate.
    if direct_loopback {
        return next.run(req).await;
    }

    if let Some(token) = state.auth_token.as_deref() {
        let mut authorized = false;
        if let Some(auth) = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            if let Some(bearer) = auth.strip_prefix("Bearer ") {
                if constant_time_eq(bearer.trim(), token) {
                    authorized = true;
                }
            }
        }
        if !authorized {
            if let Some(session_id) = cookie_from_headers(req.headers()) {
                let conn = state.db.lock().unwrap();
                if let Ok(true) = db::session_valid(&conn, &session_id) {
                    authorized = true;
                }
            }
        }
        if !authorized {
            if path.starts_with("/api/") {
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": "authentication required" })),
                )
                    .into_response();
            }
            return Redirect::to("/login").into_response();
        }
    }
    next.run(req).await
}

#[derive(Deserialize, Default)]
pub struct LoginQuery {
    pub pair: Option<String>,
}

pub async fn login_page(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<LoginQuery>,
) -> Response {
    if let Some(code) = q.pair.as_deref() {
        if state.consume_pairing_code(code) {
            return session_redirect(&state, is_https_request(&headers));
        }
    }
    Html(include_str!("static/login.html")).into_response()
}

#[derive(Deserialize)]
pub struct LoginForm {
    pub token: String,
}

pub async fn login_submit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Form(form): Form<LoginForm>,
) -> Response {
    let Some(expected) = state.auth_token.as_deref() else {
        return Redirect::to("/").into_response();
    };
    if constant_time_eq(form.token.trim(), expected) {
        session_redirect(&state, is_https_request(&headers))
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Html("<!doctype html><html><head><title>Tetrad — login</title></head><body><h1>Tetrad</h1><p>Wrong token. <a href=\"/login\">Try again</a></p></body></html>"),
        )
            .into_response()
    }
}

pub async fn logout(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Some(session_id) = cookie_from_headers(&headers) {
        let conn = state.db.lock().unwrap();
        let _ = db::delete_session(&conn, &session_id);
    }
    let secure = is_https_request(&headers);
    let mut res = Redirect::to("/login").into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&format!(
            "fm_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{}",
            if secure { "; Secure" } else { "" }
        ))
        .unwrap(),
    );
    res
}
