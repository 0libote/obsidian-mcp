use super::*;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use std::{io::Write, os::unix::fs::OpenOptionsExt, path::Path};

pub fn init(db: &Connection) {
    db.execute_batch("CREATE TABLE IF NOT EXISTS account(id INTEGER PRIMARY KEY CHECK(id=1), username TEXT NOT NULL, password TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS sessions(token TEXT PRIMARY KEY, expires INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS attempts(at INTEGER NOT NULL);").unwrap();
    if claimed(db) {
        if Path::new("owner").exists() {
            fs::remove_file("owner").unwrap();
        }
    } else if !Path::new("owner").exists() {
        writeln!(
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open("owner")
                .unwrap(),
            "{}",
            secret()
        )
        .unwrap();
    }
}
pub fn claimed(db: &Connection) -> bool {
    db.query_row("SELECT EXISTS(SELECT 1 FROM account)", [], |r| r.get(0))
        .unwrap()
}
fn name(app: &App) -> &'static str {
    if app.origin.starts_with("https://") {
        "__Host-om_session"
    } else {
        "om_session"
    }
}
fn token(app: &App, h: &HeaderMap) -> String {
    let cookie = h.get("cookie").and_then(|v| v.to_str().ok()).unwrap_or("");
    hash(
        cookie
            .split(';')
            .filter_map(|kv| kv.trim().split_once('='))
            .find(|(k, _)| *k == name(app))
            .map(|(_, v)| v)
            .unwrap_or(""),
    )
}
pub fn authenticated(app: &App, h: &HeaderMap) -> bool {
    app.db.lock().is_ok_and(|db| {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE token=? AND expires>unixepoch())",
            [token(app, h)],
            |r| r.get(0),
        )
        .unwrap_or(false)
    })
}
fn session(app: &App, value: &str) -> Response {
    let flags = if app.origin.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    let age = if value.is_empty() { 0 } else { 43200 };
    (
        [(
            "set-cookie",
            format!(
                "{}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{flags}",
                name(app)
            ),
        )],
        Json(json!({})),
    )
        .into_response()
}
pub fn logout(app: &App, h: &HeaderMap) -> Response {
    if app.db.lock().is_ok_and(|db| {
        db.execute("DELETE FROM sessions WHERE token=?", [token(app, h)])
            .is_ok()
    }) {
        session(app, "")
    } else {
        StatusCode::SERVICE_UNAVAILABLE.into_response()
    }
}
pub async fn login(app: App, claim: bool, input: V) -> Response {
    let result = tokio::task::spawn_blocking(move || -> Result<Response, String> {
        let username = field(&input, "username").trim();
        let password = field(&input, "password");
        if username.is_empty()
            || username.len() > 128
            || password.len() > 1024
            || password.is_empty()
        {
            return Ok(error(
                StatusCode::BAD_REQUEST,
                "Enter a username and password.",
            ));
        }
        let stored = {
            let db = app.db.lock().map_err(|_| "database")?;
            if claim {
                if claimed(&db) {
                    return Ok(error(
                        StatusCode::CONFLICT,
                        "An owner already exists. Sign in instead.",
                    ));
                }
                let key = fs::read_to_string("owner").map_err(|_| "key")?;
                if key.trim().len() < 32
                    || !bool::from(
                        key.trim()
                            .as_bytes()
                            .ct_eq(field(&input, "key").trim().as_bytes()),
                    )
                {
                    return Ok(error(StatusCode::UNAUTHORIZED, "Invalid setup key."));
                }
                if password.chars().count() < 12 || password == key.trim() {
                    return Ok(error(
                        StatusCode::BAD_REQUEST,
                        "Choose a new password of at least 12 characters.",
                    ));
                }
                None
            } else {
                if !claimed(&db) {
                    return Ok(error(
                        StatusCode::UNAUTHORIZED,
                        "Complete owner setup first.",
                    ));
                }
                db.execute("DELETE FROM attempts WHERE at<=unixepoch()-60", [])
                    .map_err(|_| "database")?;
                if db
                    .query_row("SELECT count(*) FROM attempts", [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .map_err(|_| "database")?
                    >= 10
                {
                    return Ok(error(
                        StatusCode::TOO_MANY_REQUESTS,
                        "Too many attempts. Try again in a minute.",
                    ));
                }
                db.execute("INSERT INTO attempts VALUES(unixepoch())", [])
                    .map_err(|_| "database")?;
                Some(
                    db.query_row("SELECT username,password FROM account", [], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })
                    .map_err(|_| "database")?,
                )
            }
        };
        let argon = Argon2::default();
        if let Some((user, encoded)) = stored {
            let parsed = PasswordHash::new(&encoded).map_err(|_| "password")?;
            if argon.verify_password(password.as_bytes(), &parsed).is_err() || username != user {
                return Ok(error(
                    StatusCode::UNAUTHORIZED,
                    "Incorrect username or password.",
                ));
            }
        } else {
            let salt = SaltString::encode_b64(&rand::random::<[u8; 16]>()).map_err(|_| "salt")?;
            let encoded = argon
                .hash_password(password.as_bytes(), &salt)
                .map_err(|_| "password")?
                .to_string();
            let db = app.db.lock().map_err(|_| "database")?;
            if db
                .execute(
                    "INSERT OR IGNORE INTO account VALUES(1,?,?)",
                    params![username, encoded],
                )
                .map_err(|_| "database")?
                == 0
            {
                return Ok(error(StatusCode::CONFLICT, "Owner already registered."));
            }
            if fs::remove_file("owner").is_err() {
                eprintln!("Could not remove disabled setup key file")
            }
        }
        let id = secret();
        let db = app.db.lock().map_err(|_| "database")?;
        db.execute("DELETE FROM sessions WHERE expires<=unixepoch()", [])
            .map_err(|_| "database")?;
        db.execute(
            "INSERT INTO sessions VALUES(?,unixepoch()+43200)",
            [hash(&id)],
        )
        .map_err(|_| "database")?;
        Ok(session(&app, &id))
    })
    .await;
    result.ok().and_then(Result::ok).unwrap_or_else(|| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not start a session.",
        )
    })
}
