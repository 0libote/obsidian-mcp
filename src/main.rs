mod activity;
mod auth;
mod headless;
mod mcp;
mod owner;
mod timing;
use headless as sync;
mod vault;

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rand::Rng;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    sync::{Arc, Mutex},
};
use subtle::ConstantTimeEq;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct App {
    origin: String,
    timings: timing::History,
    db: Arc<Mutex<Connection>>,
    setup: Arc<tokio::sync::Mutex<()>>,
}
fn secret() -> String {
    rand::rng()
        .random::<[u8; 32]>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn hash(s: &str) -> String {
    Sha256::digest(s)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn bearer(headers: &HeaderMap) -> &str {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or("")
}
fn field<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn error(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({"error":msg}))).into_response()
}
async fn admin(
    State(app): State<App>,
    Path(op): Path<String>,
    headers: HeaderMap,
    body: Option<Json<V>>,
) -> Response {
    let input = body.map(|j| j.0).unwrap_or_default();
    if matches!(op.as_str(), "claim" | "sign-in") {
        return owner::login(app, op == "claim", input).await;
    }
    if op == "logout" {
        return owner::logout(&app, &headers);
    }
    if !owner::authenticated(&app, &headers) {
        return error(StatusCode::UNAUTHORIZED, "Sign in required.");
    }
    if matches!(op.as_str(), "login" | "connect") {
        let Ok(_guard) = app.setup.try_lock() else {
            return error(StatusCode::CONFLICT, "Setup already in progress");
        };
        let result = if op == "login" {
            sync::login(input).await
        } else {
            sync::connect(input).await
        };
        return match result {
            Ok(v) => Json(v).into_response(),
            Err(e) => error(StatusCode::BAD_REQUEST, &e),
        };
    }
    let result = tokio::task::spawn_blocking(move || -> Result<V, String> {
        let db = app.db.lock().map_err(|_| "Database unavailable")?;
        match op.as_str() {
            "status" => status(&app, &db).map_err(|_| "Status query failed".into()),
            "activity" => activity::page(&db, &input).map_err(|_| "Activity query failed".into()),
            "retention" => activity::set_retention(&db, &input),
            "grants" | "approve" => auth::grant(&app, &db, &input, op == "approve"),
            "edit" => auth::edit_grant(&db, &input),
            "revoke" => {
                let name: Option<String> = db
                    .query_row(
                        "DELETE FROM grants WHERE id=? RETURNING name",
                        [field(&input, "id")],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|_| "Revoke failed")?;
                if let Some(name) = name {
                    activity::record(&db, &name, "ok", "Access revoked");
                }
                Ok(json!({}))
            }
            "reindex" => {
                vault::reindex(&db)?;
                Ok(json!({}))
            }
            _ => Err("Unknown operation".into()),
        }
    })
    .await;
    match result {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => error(StatusCode::BAD_REQUEST, &e),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "Operation failed"),
    }
}
fn status(app: &App, db: &Connection) -> rusqlite::Result<V> {
    let mut query = db.prepare(
        "SELECT id,name,folder,permissions,kind FROM grants
         WHERE token IS NOT NULL ORDER BY rowid DESC",
    )?;
    let grants = query
        .query_map([], |r| {
            Ok(json!({
                "id":r.get::<_,String>(0)?,
                "name":r.get::<_,String>(1)?,
                "folder":r.get::<_,String>(2)?,
                "permissions":serde_json::from_str::<V>(&r.get::<_,String>(3)?).unwrap_or_default(),
                "kind":r.get::<_,String>(4)?
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({
        "origin":app.origin,
        "sync":sync::status(), "configured":sync::configured(),
        "notes":vault::count(db),
        "semantic":vault::semantic::status(db,""),
        "grants":grants,
        "events":activity::recent(db)?,
        "retention":activity::retention(db)?,
        "usage":mcp::usage(db)?,
        "mcpHttp":app.timings.recent()
    }))
}

async fn secure(State(app): State<App>, req: Request, next: axum::middleware::Next) -> Response {
    if req
        .headers()
        .get("origin")
        .is_some_and(|h| h != app.origin.as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(req).await;
    for (name, value) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        (
            "content-security-policy",
            concat!(
                "default-src 'self'; style-src 'self' 'unsafe-inline'; ",
                "img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
            ),
        ),
    ] {
        response.headers_mut().insert(name, value.parse().unwrap());
    }
    response
}

#[tokio::main]
async fn main() {
    let origin = std::env::var("PUBLIC_URL")
        .unwrap_or_else(|_| "http://localhost:8731".into())
        .trim_end_matches('/')
        .to_owned();
    let url = url::Url::parse(&origin).expect("Invalid PUBLIC_URL");
    assert!(
        url.origin().ascii_serialization() == origin
            && (url.scheme() == "https"
                || matches!(url.host_str(), Some("localhost" | "127.0.0.1")))
    );
    fs::create_dir_all("vault").unwrap();
    let db = Connection::open("state.sqlite").unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
 CREATE TABLE IF NOT EXISTS events(time TEXT,event TEXT);
 CREATE TABLE IF NOT EXISTS clients(id TEXT PRIMARY KEY, redirects TEXT, created INTEGER DEFAULT(unixepoch()));
 CREATE TABLE IF NOT EXISTS grants(id TEXT PRIMARY KEY,name TEXT,folder TEXT,permissions TEXT,kind TEXT,token TEXT UNIQUE,expires INTEGER,client TEXT,redirect TEXT,challenge TEXT,code TEXT UNIQUE,refresh TEXT UNIQUE,refresh_until INTEGER);").unwrap();
    activity::init(&db).unwrap();
    mcp::init(&db).unwrap();
    owner::init(&db);
    vault::init(&db).unwrap();
    let db = Arc::new(Mutex::new(db));
    vault::watch(db.clone());
    sync::start();
    let app = App {
        origin: origin.clone(),
        timings: Default::default(),
        db,
        setup: Default::default(),
    };
    let web = std::env::var("WEB_DIR").unwrap_or_else(|_| "/app/web".into());
    let router = Router::new()
        .route(
            "/api/setup",
            get(|State(app):State<App>| async move { Json(json!({"configured":sync::configured(),"claimed":owner::claimed(&app.db.lock().unwrap())})) }),
        )
        .route("/health", get(|| async { "ok" }))
        .route(
            "/api/status",
            get(|state: State<App>, headers: HeaderMap| {
                admin(state, Path("status".into()), headers, None)
            }),
        )
        .route("/api/{op}", post(admin))
        .route("/mcp", axum::routing::any(mcp::handle))
        .merge(auth::routes().layer(axum::extract::DefaultBodyLimit::max(32768)))
        .route_service("/authorize", ServeFile::new(format!("{web}/index.html")))
        .fallback_service(ServeDir::new(web))
        .layer(axum::middleware::from_fn_with_state(app.clone(), secure))
        .layer(axum::middleware::from_fn_with_state(app.timings.clone(), timing::track))
        .with_state(app);
    axum::serve(
        tokio::net::TcpListener::bind(
            std::env::var("LISTEN_ADDR").unwrap_or_else(|_| "0.0.0.0:8731".into()),
        )
        .await
        .unwrap(),
        router,
    )
    .await
    .unwrap();
}
