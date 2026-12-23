use super::*;
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::*,
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use tower::ServiceExt;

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
    fn tools(&self) -> impl Iterator<Item = &'static V> {
        static TOOLS: std::sync::LazyLock<Vec<(&str, V)>> = std::sync::LazyLock::new(vault::tools);
        TOOLS
            .iter()
            .filter(|(permission, tool)| {
                self.permissions.iter().any(|p| p == permission)
                    && (field(tool, "name") != "move_note"
                        || ["read", "create", "delete"]
                            .iter()
                            .all(|required| self.permissions.iter().any(|p| p == required)))
                    && (matches!(*permission, "read" | "search") || sync::writable())
            })
            .map(|(_, tool)| tool)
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
        let db = self.app.db.lock().map_err(|_| denied())?;
        let grant = self.grant(&db).ok_or_else(denied)?;
        serde_json::from_value(json!({"tools":grant.tools().collect::<Vec<_>>() }))
            .map_err(|_| ErrorData::internal_error("Invalid tool definition", None))
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let client = self.clone();
        tokio::task::spawn_blocking(move || {
            let db = client.app.db.lock().map_err(|_| denied())?;
            let grant = client.grant(&db).ok_or_else(denied)?;
            let name = request.name.as_ref();
            if !grant.tools().any(|t| field(t, "name") == name) {
                return Err(denied());
            }
            let mut result = vault::call(&db, &grant.folder, name, &json!(request.arguments));
            if name == "get_vault_info"
                && let Ok(info) = &mut result
            {
                info["tools"] = V::Array(grant.tools().map(|t| t["name"].clone()).collect());
            }
            audit(
                &db,
                &format!(
                    "{} · {} · {}",
                    grant.name,
                    name,
                    if result.is_ok() { "ok" } else { "failed" }
                ),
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
