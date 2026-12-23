use super::*;
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::*,
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use std::time::Instant;
use tower::ServiceExt;

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS mcp_usage(
        operation TEXT PRIMARY KEY, calls INTEGER NOT NULL, failures INTEGER NOT NULL,
        denials INTEGER NOT NULL, total_us INTEGER NOT NULL, max_us INTEGER NOT NULL
    )",
    )?;
    for name in vault::TOOLS
        .iter()
        .map(|tool| tool.name)
        .chain(["tools/list"])
    {
        db.execute(
            "INSERT OR IGNORE INTO mcp_usage VALUES (?, 0, 0, 0, 0, 0)",
            [name],
        )?;
    }
    Ok(())
}

pub fn usage(db: &Connection) -> rusqlite::Result<Vec<V>> {
    db.prepare(
        "SELECT operation, calls, failures, denials, total_us / (1000.0 * calls),
                CASE WHEN calls > 0 THEN max_us / 1000.0 END
         FROM mcp_usage ORDER BY calls DESC, operation",
    )?
    .query_map([], |row| {
        Ok(json!({
            "operation": row.get::<_, String>(0)?, "calls": row.get::<_, i64>(1)?,
            "failures": row.get::<_, i64>(2)?, "denials": row.get::<_, i64>(3)?,
            "avgMs": row.get::<_, Option<f64>>(4)?, "maxMs": row.get::<_, Option<f64>>(5)?
        }))
    })?
    .collect()
}

fn record(db: &Connection, grant: &Grant, operation: &str, outcome: &str, start: Instant) {
    let us = start.elapsed().as_micros() as i64;
    if db
        .execute(
            "INSERT INTO mcp_usage VALUES (?1, 1, ?2, ?3, ?4, ?4)
         ON CONFLICT(operation) DO UPDATE SET calls = calls + 1,
         failures = failures + excluded.failures, denials = denials + excluded.denials,
         total_us = total_us + excluded.total_us, max_us = max(max_us, excluded.max_us)",
            params![operation, outcome == "failed", outcome == "denied", us],
        )
        .is_err()
    {
        eprintln!("Failed to update MCP usage counters");
    }
    audit(
        db,
        &format!(
            "{} · {operation} · {outcome} · {:.3} ms",
            grant.name,
            us as f64 / 1000.0
        ),
    );
}

#[derive(Clone)]
struct Client {
    app: App,
    token: String,
}
struct Grant {
    name: String,
    folder: String,
    permissions: Vec<String>,
}
impl Client {
    fn grant(&self, db: &Connection) -> Option<Grant> {
        db.query_row("SELECT name,folder,permissions FROM grants WHERE token=? AND (expires IS NULL OR expires>unixepoch())",[&self.token],|r|Ok(Grant{name:r.get(0)?,folder:r.get(1)?,permissions:serde_json::from_str(&r.get::<_,String>(2)?).unwrap_or_default()})).ok()
    }
}
impl Grant {
    fn tools(&self) -> impl Iterator<Item = &'static vault::ToolSpec> {
        vault::TOOLS.iter().filter(|tool| {
            self.permissions.iter().any(|p| p == tool.permission)
                && (tool.name != "move_note"
                    || ["read", "create", "delete"]
                        .iter()
                        .all(|required| self.permissions.iter().any(|p| p == required)))
                && (matches!(tool.permission, "read" | "search") || sync::writable())
        })
    }
}
fn denied() -> ErrorData {
    ErrorData::invalid_request("Access denied", None)
}
impl ServerHandler for Client {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let start = Instant::now();
        let db = self.app.db.lock().map_err(|_| denied())?;
        let grant = self.grant(&db).ok_or_else(denied)?;
        let result = grant
            .tools()
            .map(|tool| serde_json::from_value(tool.definition()))
            .collect::<Result<Vec<_>, _>>()
            .map(ListToolsResult::with_all_items)
            .map_err(|_| ErrorData::internal_error("Invalid tool definition", None));
        record(
            &db,
            &grant,
            "tools/list",
            if result.is_ok() { "ok" } else { "failed" },
            start,
        );
        result
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let start = Instant::now();
        let client = self.clone();
        tokio::task::spawn_blocking(move || {
            let db = client.app.db.lock().map_err(|_| denied())?;
            let grant = client.grant(&db).ok_or_else(denied)?;
            let name = request.name.as_ref();
            if !grant.tools().any(|t| t.name == name) {
                let operation = vault::TOOLS
                    .iter()
                    .find(|t| t.name == name)
                    .map_or("unknown", |t| t.name);
                record(&db, &grant, operation, "denied", start);
                return Err(denied());
            }
            let mut result = vault::call(&db, &grant.folder, name, &json!(request.arguments));
            if name == "get_vault_info"
                && let Ok(info) = &mut result
            {
                info["tools"] = V::Array(grant.tools().map(|t| V::from(t.name)).collect());
            }
            record(
                &db,
                &grant,
                name,
                if result.is_ok() { "ok" } else { "failed" },
                start,
            );
            Ok(match result {
                Ok(v) => CallToolResult::structured(v).into(),
                Err(e) => CallToolResult::structured_error(json!({"error":e})).into(),
            })
        })
        .await
        .map_err(|_| denied())?
    }
}
pub async fn handle(State(app): State<App>, request: axum::extract::Request) -> Response {
    let client = Client {
        app: app.clone(),
        token: hash(bearer(request.headers())),
    };
    if request.headers().get("authorization").is_none()
        || !app.db.lock().is_ok_and(|db| client.grant(&db).is_some())
    {
        return (
            StatusCode::UNAUTHORIZED,
            [(
                "www-authenticate",
                format!(
                    "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"",
                    app.origin
                ),
            )],
        )
            .into_response();
    }
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_stateless_protocol_metadata_required(false)
        .with_json_response(true)
        .with_allowed_hosts([app.origin.split_once("://").unwrap().1])
        .with_allowed_origins([app.origin.clone()]);
    let service: StreamableHttpService<Client, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(client.clone()), Default::default(), config);
    service.oneshot(request).await.unwrap().into_response()
}
