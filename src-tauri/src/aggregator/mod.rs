use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

use crate::error::AppError;
use crate::tools::McpAggregatorClient;

const MAX_STDERR_LINES: usize = 50;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct McpConfigFile {
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, McpServerConfig>,
}

#[derive(Debug, Clone, Serialize, Default)]
struct ServerRuntimeState {
    status: String,
    tools: Vec<Value>,
    stderr_tail: Vec<String>,
    last_error: Option<String>,
}

struct StdioConnection {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: AtomicU64,
}

impl StdioConnection {
    async fn rpc(&mut self, method: &str, params: Value) -> Result<Value, AppError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        let mut line = serde_json::to_string(&req)?;
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.flush().await?;

        let mut resp_line = String::new();
        loop {
            resp_line.clear();
            let n = self.stdout.read_line(&mut resp_line).await?;
            if n == 0 {
                return Err(AppError::Mcp("stdio MCP server closed stdout".into()));
            }
            let trimmed = resp_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let parsed: Value = serde_json::from_str(trimmed)?;
            if parsed.get("id").and_then(|v| v.as_u64()) == Some(id) {
                if let Some(err) = parsed.get("error") {
                    return Err(AppError::Mcp(format!("MCP error: {err}")));
                }
                return Ok(parsed.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), AppError> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        let mut line = serde_json::to_string(&msg)?;
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.flush().await?;
        Ok(())
    }
}

struct HttpConnection {
    url: String,
    headers: BTreeMap<String, String>,
    session_id: Option<String>,
    next_id: AtomicU64,
}

enum ConnectedTransport {
    Stdio(Arc<Mutex<StdioConnection>>),
    Http(Arc<Mutex<HttpConnection>>),
}

#[derive(Clone)]
pub struct McpAggregator {
    config_path: PathBuf,
    config: Arc<RwLock<McpConfigFile>>,
    clients: Arc<Mutex<HashMap<String, ConnectedTransport>>>,
    statuses: Arc<RwLock<HashMap<String, ServerRuntimeState>>>,
    http: reqwest::Client,
}

impl McpAggregator {
    pub fn load(config_path: PathBuf) -> Result<Self, AppError> {
        let cfg = if config_path.exists() {
            let raw = fs::read_to_string(&config_path)?;
            serde_json::from_str(&raw)?
        } else {
            if let Some(parent) = config_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)?;
            }
            let empty = McpConfigFile::default();
            fs::write(&config_path, serde_json::to_string_pretty(&empty)?)?;
            empty
        };

        Ok(Self {
            config_path,
            config: Arc::new(RwLock::new(cfg)),
            clients: Arc::new(Mutex::new(HashMap::new())),
            statuses: Arc::new(RwLock::new(HashMap::new())),
            http: reqwest::Client::new(),
        })
    }

    pub fn raw_config_json(&self) -> Result<String, AppError> {
        let cfg = self
            .config
            .read()
            .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
        Ok(serde_json::to_string_pretty(&*cfg)?)
    }

    pub async fn save_config(&self, raw_json: &str) -> Result<(), AppError> {
        let parsed: McpConfigFile = serde_json::from_str(raw_json)?;
        if let Some(parent) = self
            .config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        fs::write(&self.config_path, serde_json::to_string_pretty(&parsed)?)?;
        {
            let mut guard = self
                .config
                .write()
                .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
            *guard = parsed;
        }
        self.shutdown_all().await;
        if let Ok(mut guard) = self.statuses.write() {
            guard.clear();
        }
        Ok(())
    }

    pub async fn set_enabled(&self, name: &str, enabled: bool) -> Result<(), AppError> {
        let serialized = {
            let mut guard = self
                .config
                .write()
                .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
            let entry = guard
                .mcp_servers
                .get_mut(name)
                .ok_or_else(|| AppError::InvalidInput(format!("unknown server: {name}")))?;
            entry.enabled = enabled;
            serde_json::to_string_pretty(&*guard)?
        };
        fs::write(&self.config_path, serialized)?;
        if !enabled {
            self.disconnect_server(name).await;
            self.set_status(name, "disabled", Vec::new(), None);
        } else {
            self.set_status(name, "idle", Vec::new(), None);
        }
        Ok(())
    }

    pub async fn connect_server(&self, name: &str) -> Result<Value, AppError> {
        let srv_cfg = {
            let guard = self
                .config
                .read()
                .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
            guard
                .mcp_servers
                .get(name)
                .cloned()
                .ok_or_else(|| AppError::Mcp(format!("unknown MCP server: {name}")))?
        };
        if !srv_cfg.enabled {
            return Err(AppError::Mcp(format!("MCP server `{name}` is disabled")));
        }

        self.disconnect_server(name).await;

        let res = if let Some(ref cmd_bin) = srv_cfg.command {
            self.connect_stdio(name, cmd_bin, &srv_cfg).await
        } else if let Some(ref url) = srv_cfg.url {
            self.connect_http(name, url, &srv_cfg).await
        } else {
            Err(AppError::InvalidInput(format!(
                "server `{name}` needs `command` or `url`"
            )))
        };

        if let Err(ref err) = res {
            self.set_status(name, "error", Vec::new(), Some(err.to_string()));
        }
        res
    }

    async fn connect_stdio(
        &self,
        name: &str,
        cmd_bin: &str,
        cfg: &McpServerConfig,
    ) -> Result<Value, AppError> {
        let mut cmd = Command::new(cmd_bin);
        cmd.args(&cfg.args)
            .envs(&cfg.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd
            .spawn()
            .map_err(|err| AppError::Mcp(format!("failed to spawn `{name}`: {err}")))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| AppError::Mcp("missing child stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::Mcp("missing child stdout".into()))?;
        if let Some(stderr) = child.stderr.take() {
            let statuses = self.statuses.clone();
            let srv_name = name.to_string();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(mut map) = statuses.write() {
                        let st = map.entry(srv_name.clone()).or_default();
                        st.stderr_tail.push(line);
                        if st.stderr_tail.len() > MAX_STDERR_LINES {
                            let excess = st.stderr_tail.len() - MAX_STDERR_LINES;
                            st.stderr_tail.drain(..excess);
                        }
                    }
                }
            });
        }

        let mut conn = StdioConnection {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: AtomicU64::new(1),
        };
        let _ = conn
            .rpc(
                "initialize",
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": { "name": "gemini-desk", "version": env!("CARGO_PKG_VERSION") }
                }),
            )
            .await?;
        conn.notify("notifications/initialized", json!({})).await?;
        let tools_res = conn.rpc("tools/list", json!({})).await?;
        let tools = tools_res
            .get("tools")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let shared = Arc::new(Mutex::new(conn));
        self.clients
            .lock()
            .await
            .insert(name.to_string(), ConnectedTransport::Stdio(shared));
        self.set_status(name, "connected", tools.clone(), None);
        Ok(json!({ "server": name, "tools": tools }))
    }

    async fn connect_http(
        &self,
        name: &str,
        url: &str,
        cfg: &McpServerConfig,
    ) -> Result<Value, AppError> {
        let mut conn = HttpConnection {
            url: url.to_string(),
            headers: cfg.headers.clone(),
            session_id: None,
            next_id: AtomicU64::new(1),
        };
        let _ = self
            .http_rpc(
                &mut conn,
                "initialize",
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": { "name": "gemini-desk", "version": env!("CARGO_PKG_VERSION") }
                }),
            )
            .await?;
        let _ = self
            .http_notify(&mut conn, "notifications/initialized", json!({}))
            .await;
        let tools_res = self.http_rpc(&mut conn, "tools/list", json!({})).await?;
        let tools = tools_res
            .get("tools")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let shared = Arc::new(Mutex::new(conn));
        self.clients
            .lock()
            .await
            .insert(name.to_string(), ConnectedTransport::Http(shared));
        self.set_status(name, "connected", tools.clone(), None);
        Ok(json!({ "server": name, "tools": tools }))
    }

    async fn http_notify(
        &self,
        conn: &mut HttpConnection,
        method: &str,
        params: Value,
    ) -> Result<(), AppError> {
        let mut req = self
            .http
            .post(&conn.url)
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "method": method,
                "params": params
            }));
        for (k, v) in &conn.headers {
            req = req.header(k, v);
        }
        if let Some(ref sid) = conn.session_id {
            req = req.header("mcp-session-id", sid);
        }
        let _ = req.send().await;
        Ok(())
    }

    async fn http_rpc(
        &self,
        conn: &mut HttpConnection,
        method: &str,
        params: Value,
    ) -> Result<Value, AppError> {
        let id = conn.next_id.fetch_add(1, Ordering::Relaxed);
        let mut req = self
            .http
            .post(&conn.url)
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params
            }));
        for (k, v) in &conn.headers {
            req = req.header(k, v);
        }
        if let Some(ref sid) = conn.session_id {
            req = req.header("mcp-session-id", sid);
        }
        let resp = req
            .send()
            .await
            .map_err(|err| AppError::Mcp(format!("HTTP MCP request failed: {err}")))?;
        if let Some(sid) = resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
        {
            conn.session_id = Some(sid.to_string());
        }
        let status = resp.status();
        let is_sse = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.contains("text/event-stream"));
        let raw_body = resp
            .text()
            .await
            .map_err(|err| AppError::Mcp(format!("HTTP MCP read error ({status}): {err}")))?;
        let body: Value = if is_sse {
            let data_payload = raw_body
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .next_back()
                .ok_or_else(|| AppError::Mcp(format!("empty SSE response ({status})")))?;
            serde_json::from_str(data_payload)
                .map_err(|err| AppError::Mcp(format!("HTTP MCP SSE JSON error: {err}")))?
        } else {
            serde_json::from_str(&raw_body)
                .map_err(|err| AppError::Mcp(format!("HTTP MCP JSON error ({status}): {err}")))?
        };
        if let Some(err) = body.get("error") {
            return Err(AppError::Mcp(format!("HTTP MCP error: {err}")));
        }
        Ok(body.get("result").cloned().unwrap_or(Value::Null))
    }

    async fn ensure_connected(&self, name: &str) -> Result<ConnectedTransport, AppError> {
        if let Some(existing) = self.clients.lock().await.get(name) {
            return Ok(match existing {
                ConnectedTransport::Stdio(s) => ConnectedTransport::Stdio(s.clone()),
                ConnectedTransport::Http(h) => ConnectedTransport::Http(h.clone()),
            });
        }
        self.connect_server(name).await?;
        self.clients
            .lock()
            .await
            .get(name)
            .map(|existing| match existing {
                ConnectedTransport::Stdio(s) => ConnectedTransport::Stdio(s.clone()),
                ConnectedTransport::Http(h) => ConnectedTransport::Http(h.clone()),
            })
            .ok_or_else(|| AppError::Mcp(format!("failed to connect server `{name}`")))
    }

    async fn disconnect_server(&self, name: &str) {
        let removed = self.clients.lock().await.remove(name);
        if let Some(ConnectedTransport::Stdio(conn)) = removed {
            let mut locked = conn.lock().await;
            let _ = locked.child.kill().await;
        }
    }

    pub async fn shutdown_all(&self) {
        let drained: Vec<(String, ConnectedTransport)> =
            self.clients.lock().await.drain().collect();
        for (_, transport) in drained {
            if let ConnectedTransport::Stdio(conn) = transport {
                let mut locked = conn.lock().await;
                let _ = locked.child.kill().await;
            }
        }
    }

    fn set_status(&self, name: &str, status: &str, tools: Vec<Value>, last_error: Option<String>) {
        if let Ok(mut map) = self.statuses.write() {
            let entry = map.entry(name.to_string()).or_default();
            entry.status = status.to_string();
            if !tools.is_empty() || status != "error" {
                entry.tools = tools;
            }
            entry.last_error = last_error;
        }
    }
}

#[async_trait]
impl McpAggregatorClient for McpAggregator {
    async fn list_servers(&self) -> Result<Value, AppError> {
        let cfg = self
            .config
            .read()
            .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?
            .clone();
        let statuses = self
            .statuses
            .read()
            .map_err(|err| AppError::Internal(format!("status lock poisoned: {err}")))?;

        let list: Vec<Value> = cfg
            .mcp_servers
            .iter()
            .map(|(name, srv)| {
                let st = statuses.get(name);
                let status = if !srv.enabled {
                    "disabled"
                } else {
                    st.map(|x| x.status.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("idle")
                };
                let transport = if srv.command.is_some() {
                    "stdio"
                } else {
                    "http"
                };
                let tools = st.map(|x| x.tools.clone()).unwrap_or_default();
                let stderr_tail = st.map(|x| x.stderr_tail.clone()).unwrap_or_default();
                let last_error = st.and_then(|x| x.last_error.clone());
                json!({
                    "name": name,
                    "enabled": srv.enabled,
                    "transport": transport,
                    "status": status,
                    "tool_count": tools.len(),
                    "tools": tools,
                    "stderr_tail": stderr_tail,
                    "last_error": last_error
                })
            })
            .collect();
        Ok(Value::Array(list))
    }

    async fn list_tools(&self, server: &str) -> Result<Value, AppError> {
        let _ = self.ensure_connected(server).await?;
        let statuses = self
            .statuses
            .read()
            .map_err(|err| AppError::Internal(format!("status lock poisoned: {err}")))?;
        let tools = statuses
            .get(server)
            .map(|s| s.tools.clone())
            .unwrap_or_default();
        Ok(json!({ "server": server, "tools": tools }))
    }

    async fn call_tool(
        &self,
        server: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, AppError> {
        let transport = self.ensure_connected(server).await?;
        let params = json!({ "name": tool, "arguments": arguments });
        match transport {
            ConnectedTransport::Stdio(conn) => {
                let mut locked = conn.lock().await;
                locked.rpc("tools/call", params).await
            }
            ConnectedTransport::Http(conn) => {
                let mut locked = conn.lock().await;
                self.http_rpc(&mut locked, "tools/call", params).await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mcp_json_config() {
        let raw = r#"{"mcpServers":{"demo":{"command":"echo","args":["hi"]}}}"#;
        let cfg: McpConfigFile = serde_json::from_str(raw).expect("parse");
        assert!(cfg.mcp_servers.contains_key("demo"));
        assert!(cfg.mcp_servers["demo"].enabled);
    }

    #[tokio::test]
    async fn test_stdio_aggregator_roundtrip() {
        let dir = std::env::temp_dir().join(format!("gd-agg-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("mkdir");
        let cfg_path = dir.join("mcp.json");
        let script = r#"
import sys, json
for line in sys.stdin:
    msg = json.loads(line)
    m = msg.get("method")
    if m == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"result":{"protocolVersion":"2025-11-25","capabilities":{}}}), flush=True)
    elif m == "tools/list":
        print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"result":{"tools":[{"name":"ping_ext"}]}}), flush=True)
    elif m == "tools/call":
        print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"result":{"content":[{"type":"text","text":"pong"}]}}), flush=True)
"#;
        let mcp_json = json!({
            "mcpServers": {
                "mock": {
                    "command": "python3",
                    "args": ["-u", "-c", script]
                }
            }
        });
        fs::write(&cfg_path, serde_json::to_string(&mcp_json).expect("ser")).expect("write");

        let agg = McpAggregator::load(cfg_path).expect("load");
        let tools = agg.list_tools("mock").await.expect("list_tools");
        assert_eq!(tools["tools"][0]["name"], "ping_ext");

        let called = agg
            .call_tool("mock", "ping_ext", json!({}))
            .await
            .expect("call_tool");
        assert_eq!(called["content"][0]["text"], "pong");
        agg.shutdown_all().await;
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_save_config_clears_stale_statuses() {
        let dir = std::env::temp_dir().join(format!("gd-agg-clear-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("mkdir");
        let cfg_path = dir.join("mcp.json");
        let agg = McpAggregator::load(cfg_path).expect("load");
        agg.set_status(
            "old_srv",
            "connected",
            vec![json!({"name": "old_tool"})],
            None,
        );
        agg.save_config(r#"{"mcpServers":{}}"#).await.expect("save");
        let listed = agg.list_servers().await.expect("list");
        assert_eq!(listed, json!([]));
        let statuses = agg.statuses.read().expect("statuses");
        assert!(statuses.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
