pub mod oauth;
pub mod schema;
pub mod session;

use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::AppConfig;
use crate::error::AppError;
use crate::mcp_server::oauth::OAuthService;
use crate::mcp_server::schema::gemini_desk_tool_definition;
use crate::mcp_server::session::SessionManager;

const MCP_PROTOCOL_VERSION: &str = "2025-11-25";

#[async_trait]
pub trait McpToolBackend: Send + Sync {
    async fn build_instructions(&self) -> String;
    async fn call_tool(&self, session_id: &str, name: &str, args: Value)
        -> Result<Value, AppError>;
}

pub struct McpServerState {
    pub oauth: Arc<OAuthService>,
    pub config: Arc<RwLock<AppConfig>>,
    pub sessions: SessionManager,
    pub backend: Arc<dyn McpToolBackend>,
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Deserialize)]
struct ToolCallParams {
    name: String,
    #[serde(default)]
    arguments: Value,
}

pub fn build_router(state: Arc<McpServerState>) -> Router {
    let oauth_router = OAuthService::router(state.oauth.clone());
    Router::new()
        .route(
            "/mcp",
            post(mcp_post_handler)
                .get(mcp_get_handler)
                .delete(mcp_delete_handler),
        )
        .with_state(state)
        .merge(oauth_router)
}

fn authenticate_request(state: &McpServerState, headers: &HeaderMap) -> Result<(), Response> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if state.oauth.verify_bearer(auth_header).is_ok() {
        return Ok(());
    }
    let base = state.oauth.public_base_url(headers);
    let challenge =
        format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\"");
    let mut resp = (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "unauthorized" })),
    )
        .into_response();
    if let Ok(val) = HeaderValue::from_str(&challenge) {
        resp.headers_mut().insert(header::WWW_AUTHENTICATE, val);
    }
    Err(resp)
}

fn attach_session_header(resp: &mut Response, session_id: &str) {
    if let Ok(val) = HeaderValue::from_str(session_id) {
        resp.headers_mut().insert("mcp-session-id", val);
    }
}

async fn mcp_post_handler(
    State(state): State<Arc<McpServerState>>,
    headers: HeaderMap,
    Json(req): Json<JsonRpcRequest>,
) -> Response {
    if let Err(unauth) = authenticate_request(&state, &headers) {
        return unauth;
    }

    let req_session = headers.get("mcp-session-id").and_then(|v| v.to_str().ok());
    let session = state.sessions.get_or_rehydrate(req_session);

    if req.id.is_none() || req.method.starts_with("notifications/") {
        let mut resp = StatusCode::ACCEPTED.into_response();
        attach_session_header(&mut resp, &session.id);
        return resp;
    }

    let id = req.id.unwrap_or(Value::Null);
    let payload = match req.method.as_str() {
        "initialize" => {
            let instructions = state.backend.build_instructions().await;
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "gemini-desk",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": instructions
                }
            })
        }
        "ping" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": [gemini_desk_tool_definition()]
            }
        }),
        "tools/call" => match serde_json::from_value::<ToolCallParams>(req.params) {
            Ok(params) => {
                let args = if params.arguments.is_null() {
                    json!({})
                } else {
                    params.arguments
                };
                match state
                    .backend
                    .call_tool(&session.id, &params.name, args)
                    .await
                {
                    Ok(output) => {
                        let text = serde_json::to_string_pretty(&output)
                            .unwrap_or_else(|_| output.to_string());
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": text }],
                                "isError": false
                            }
                        })
                    }
                    Err(err) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": err.to_string() }],
                            "isError": true
                        }
                    }),
                }
            }
            Err(err) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32602,
                    "message": format!("Invalid params: {err}")
                }
            }),
        },
        other => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {other}")
            }
        }),
    };

    let mut resp = (StatusCode::OK, Json(payload)).into_response();
    attach_session_header(&mut resp, &session.id);
    resp
}

async fn mcp_get_handler(State(state): State<Arc<McpServerState>>, headers: HeaderMap) -> Response {
    if let Err(unauth) = authenticate_request(&state, &headers) {
        return unauth;
    }
    let req_session = headers.get("mcp-session-id").and_then(|v| v.to_str().ok());
    let session = state.sessions.get_or_rehydrate(req_session);
    let notices = session.drain_notices();
    let mut body = String::new();
    if notices.is_empty() {
        body.push_str(": keepalive\n\n");
    } else {
        for notice in notices {
            body.push_str("event: message\ndata: ");
            body.push_str(&notice.replace('\n', " "));
            body.push_str("\n\n");
        }
    }

    let mut resp = (StatusCode::OK, body).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    attach_session_header(&mut resp, &session.id);
    resp
}

async fn mcp_delete_handler(
    State(state): State<Arc<McpServerState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(unauth) = authenticate_request(&state, &headers) {
        return unauth;
    }
    if let Some(id) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) {
        state.sessions.remove(id);
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::StateDb;

    struct DummyBackend;

    #[async_trait]
    impl McpToolBackend for DummyBackend {
        async fn build_instructions(&self) -> String {
            "workspace ready".to_string()
        }

        async fn call_tool(
            &self,
            _session_id: &str,
            name: &str,
            args: Value,
        ) -> Result<Value, AppError> {
            Ok(json!({ "called": name, "args": args }))
        }
    }

    #[tokio::test]
    async fn test_mcp_requires_bearer_and_serves_initialize_and_tools_list() {
        let db = StateDb::open_in_memory().expect("db");
        let cfg = Arc::new(RwLock::new(AppConfig::with_public_url(
            "https://test.ts.net",
        )));
        let oauth = Arc::new(OAuthService::new(db, "secret".into(), cfg.clone()));
        let cid = oauth
            .register_client("Gemini", vec!["https://gemini.google.com/cb".into()])
            .expect("dcr");
        let tokens = oauth.issue_tokens_for_test(&cid).expect("tokens");

        let state = Arc::new(McpServerState {
            oauth,
            config: cfg,
            sessions: SessionManager::new(),
            backend: Arc::new(DummyBackend),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, build_router(state)).await;
        });

        let client = reqwest::Client::new();
        let url = format!("http://{addr}/mcp");

        let unauth = client
            .post(&url)
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
            .send()
            .await
            .expect("unauth req");
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);
        let www_auth = unauth
            .headers()
            .get("www-authenticate")
            .expect("www-auth")
            .to_str()
            .expect("str");
        assert!(www_auth.contains("https://test.ts.net/.well-known/oauth-protected-resource/mcp"));

        let init_resp = client
            .post(&url)
            .bearer_auth(&tokens.access_token)
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
            .send()
            .await
            .expect("init req");
        assert_eq!(init_resp.status(), reqwest::StatusCode::OK);
        let session_id = init_resp
            .headers()
            .get("mcp-session-id")
            .expect("session header")
            .to_str()
            .expect("str")
            .to_string();
        let init_json: Value = init_resp.json().await.expect("init json");
        assert_eq!(init_json["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(init_json["result"]["instructions"], "workspace ready");

        let list_resp = client
            .post(&url)
            .bearer_auth(&tokens.access_token)
            .header("mcp-session-id", &session_id)
            .json(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .send()
            .await
            .expect("list req");
        let list_json: Value = list_resp.json().await.expect("list json");
        let tools = list_json["result"]["tools"]
            .as_array()
            .expect("tools array");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], "gemini_desk");
    }
}
