use super::*;
use axum::Form;
use oauth2::{PkceCodeChallenge, PkceCodeVerifier};
use std::collections::HashMap;
use url::Url;

type Fields = HashMap<String, String>;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/.well-known/oauth-protected-resource/mcp", get(resource))
        .route("/.well-known/oauth-protected-resource", get(resource))
        .route("/.well-known/oauth-authorization-server", get(metadata))
        .route("/register", post(register))
        .route("/token", post(token))
}
async fn resource(State(a): State<App>) -> Json<V> {
    Json(
        json!({"resource":format!("{}/mcp",a.origin),"authorization_servers":[a.origin],"bearer_methods_supported":["header"],"scopes_supported":["mcp"]}),
    )
}
async fn metadata(State(a): State<App>) -> Json<V> {
    let o = a.origin;
    Json(
        json!({"issuer":o,"authorization_endpoint":format!("{o}/authorize"),"registration_endpoint":format!("{o}/register"),"token_endpoint":format!("{o}/token"),"response_types_supported":["code"],"grant_types_supported":["authorization_code","refresh_token"],"token_endpoint_auth_methods_supported":["none"],"code_challenge_methods_supported":["S256"],"scopes_supported":["mcp"]}),
    )
}
fn valid_redirect(uri: &str) -> bool {
    Url::parse(uri).is_ok_and(|u| {
        u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.fragment().is_none()
            && (u.scheme() == "https"
                || (u.scheme() == "http"
                    && matches!(u.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))))
    })
}
async fn register(State(a): State<App>, Json(input): Json<V>) -> Response {
    let Some(uris) = input["redirect_uris"].as_array().filter(|u| {
        !u.is_empty()
            && u.len() <= 8
            && u.iter().all(|v| {
                v.as_str()
                    .is_some_and(|s| s.len() < 2048 && valid_redirect(s))
            })
    }) else {
        return error(StatusCode::BAD_REQUEST, "invalid_redirect_uri");
    };
    let id = secret();
    let Ok(db) = a.db.lock() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let _ = db.execute(
        "DELETE FROM grants WHERE token IS NULL AND expires < unixepoch()",
        [],
    );
    let _ = db.execute(
        "DELETE FROM clients WHERE created<unixepoch()-86400
         AND id NOT IN (SELECT client FROM grants WHERE client IS NOT NULL)",
        [],
    );
    if db.execute(
        "INSERT INTO clients(id,redirects) SELECT ?,? WHERE (SELECT count(*) FROM clients)<1024 AND (SELECT count(*) FROM clients WHERE created>unixepoch()-60)<20",
        params![id, input["redirect_uris"].to_string()],
    ) != Ok(1)
    {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    (StatusCode::CREATED,Json(json!({"client_id":id,"redirect_uris":uris,"token_endpoint_auth_method":"none","grant_types":["authorization_code","refresh_token"],"response_types":["code"]}))).into_response()
}
fn access(input: &V) -> Result<(&str, String), String> {
    let folder = input["folder"]
        .as_str()
        .ok_or("Missing folder")?
        .trim_matches('/');
    if !folder.is_empty()
        && folder
            .split('/')
            .any(|s| s.is_empty() || s.starts_with('.') || s.contains(['\\', '\0']))
    {
        return Err("Invalid folder".into());
    }
    let perms = input["permissions"]
        .as_array()
        .filter(|p| {
            !p.is_empty()
                && p.iter().all(|v| {
                    matches!(
                        v.as_str(),
                        Some("read" | "search" | "create" | "edit" | "append" | "delete")
                    )
                })
        })
        .ok_or("Select permissions")?;
    Ok((folder, json!(perms).to_string()))
}
fn grant_name(input: &V) -> Result<&str, String> {
    let name = field(input, "name").trim();
    if name.is_empty() || name.len() > 100 {
        return Err("Enter a short name".into());
    }
    Ok(name)
}
pub fn edit_grant(db: &Connection, input: &V) -> Result<V, String> {
    let (folder, permissions) = access(input)?;
    let id = field(input, "id");
    let (kind, current): (String, String) = db
        .query_row(
            "SELECT kind,name FROM grants WHERE id=? AND token IS NOT NULL",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| "Client access no longer exists")?;
    let name = if kind == "API key" {
        Some(grant_name(input)?)
    } else {
        None
    };
    db.execute(
        "UPDATE grants SET name=coalesce(?,name),folder=?,permissions=? WHERE id=?",
        params![name, folder, permissions, id],
    )
    .map_err(|_| "Cannot update access")?;
    activity::record(db, name.unwrap_or(&current), "ok", "Client access updated");
    Ok(json!({}))
}
pub fn grant(a: &App, db: &Connection, input: &V, oauth: bool) -> Result<V, String> {
    let (folder, permissions) = access(input)?;
    let id = secret();
    let key = secret();
    if !oauth {
        let name = grant_name(input)?;
        db.execute(
            "INSERT INTO grants(id,name,folder,permissions,kind,token) VALUES(?,?,?,?,'API key',?)",
            params![id, name, folder, permissions, hash(&key)],
        )
        .map_err(|_| "Cannot save key")?;
        activity::record(db, name, "ok", "API key issued");
        return Ok(json!({"key":key}));
    }
    let mut q = Fields::new();
    for (k, v) in
        url::form_urlencoded::parse(field(input, "query").trim_start_matches('?').as_bytes())
    {
        if q.insert(k.into_owned(), v.into_owned()).is_some() {
            return Err("Duplicate parameter".into());
        }
    }
    let value = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
    let client = value("client_id");
    let redirect = value("redirect_uri");
    let challenge = value("code_challenge");
    if value("response_type") != "code"
        || value("code_challenge_method") != "S256"
        || challenge.len() != 43
        || !challenge
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        || (!value("resource").is_empty() && value("resource") != format!("{}/mcp", a.origin))
        || !matches!(value("scope"), "" | "mcp")
    {
        return Err("Invalid OAuth request".into());
    }
    let registered: String = db
        .query_row("SELECT redirects FROM clients WHERE id=?", [client], |r| {
            r.get(0)
        })
        .map_err(|_| "Unknown client")?;
    if !serde_json::from_str::<Vec<String>>(&registered)
        .unwrap_or_default()
        .iter()
        .any(|v| v == redirect)
    {
        return Err("Unregistered redirect".into());
    }
    let mut url = Url::parse(redirect).map_err(|_| "Invalid redirect")?;
    let name = if field(input, "name").trim().is_empty() {
        url.origin().ascii_serialization()
    } else {
        grant_name(input)?.to_owned()
    };
    db.execute("INSERT INTO grants(id,name,folder,permissions,kind,client,redirect,challenge,code,expires) VALUES(?,?,?,?,'OAuth',?,?,?,?,unixepoch()+120)",params![id,name,folder,permissions,client,redirect,challenge,hash(&key)]).map_err(|_|"Cannot authorize")?;
    url.query_pairs_mut()
        .append_pair("code", &key)
        .append_pair("state", value("state"))
        .append_pair("iss", &a.origin);
    Ok(json!({"redirect":url.as_str()}))
}
async fn token(State(a): State<App>, Form(q): Form<Fields>) -> Response {
    let value = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
    let invalid = || error(StatusCode::BAD_REQUEST, "invalid_grant");
    if !value("resource").is_empty() && value("resource") != format!("{}/mcp", a.origin) {
        return invalid();
    }
    let Ok(db) = a.db.lock() else {
        return invalid();
    };
    let access = secret();
    let refresh = secret();
    let client = value("client_id");
    let set = "UPDATE grants SET token=?1,refresh=?2,expires=unixepoch()+3600,refresh_until=unixepoch()+2592000,code=NULL WHERE client=?3 AND ";
    let name = match value("grant_type") {
        "authorization_code" => {
            let verifier = value("code_verifier");
            if !(43..=128).contains(&verifier.len())
                || !verifier
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-._~".contains(&c))
            {
                return invalid();
            }
            let challenge = PkceCodeChallenge::from_code_verifier_sha256(&PkceCodeVerifier::new(
                verifier.into(),
            ));
            db.query_row(
                &format!("{set} code=?4 AND redirect=?5 AND challenge=?6 AND expires>unixepoch() RETURNING name"),
                params![
                    hash(&access),
                    hash(&refresh),
                    client,
                    hash(value("code")),
                    value("redirect_uri"),
                    challenge.as_str()
                ], |r| r.get::<_, String>(0),
            )
        }
        "refresh_token" => db.query_row(
            &format!("{set} refresh=?4 AND refresh_until>unixepoch() RETURNING name"),
            params![
                hash(&access),
                hash(&refresh),
                client,
                hash(value("refresh_token"))
            ],
            |r| r.get::<_, String>(0),
        ),
        _ => return invalid(),
    };
    let Ok(name) = name else {
        return invalid();
    };
    let event = if value("grant_type") == "refresh_token" {
        "OAuth token refreshed"
    } else {
        "OAuth sign-in"
    };
    activity::record(&db, &name, "ok", event);
    Json(json!({"access_token":access,"refresh_token":refresh,"token_type":"Bearer","expires_in":3600,"scope":"mcp"})).into_response()
}
