pub mod files;
pub mod guard;
pub mod pty;
pub mod skills;

use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::AppConfig;
use crate::db::StateDb;
use crate::error::AppError;
use crate::mcp_server::McpToolBackend;
use crate::tools::files::{
    edit_file_tool, list_dir_tool, read_file_tool, search_text_tool, write_file_tool,
};
use crate::tools::guard::WorkspaceGuard;
use crate::tools::pty::PtyTaskManager;
use crate::tools::skills::{discover_workspace_context, read_skill_by_name};

const SMART_HOLD_SECS: u64 = 45;

pub trait ToolEventSink: Send + Sync {
    fn on_tool_started(&self, session_id: &str, action: &str, summary: &str);
    fn on_tool_stdout(&self, task_id: &str, chunk: &str);
    fn on_tool_diff(&self, path: &str, unified_diff: &str);
    fn on_tool_finished(&self, session_id: &str, action: &str, ok: bool, duration_ms: i64);
    fn on_task_status(&self, task_id: &str, command: &str, status: &str);
}

#[cfg(test)]
#[derive(Default)]
pub struct NoopToolEventSink;

#[cfg(test)]
impl ToolEventSink for NoopToolEventSink {
    fn on_tool_started(&self, _session_id: &str, _action: &str, _summary: &str) {}
    fn on_tool_stdout(&self, _task_id: &str, _chunk: &str) {}
    fn on_tool_diff(&self, _path: &str, _unified_diff: &str) {}
    fn on_tool_finished(&self, _session_id: &str, _action: &str, _ok: bool, _duration_ms: i64) {}
    fn on_task_status(&self, _task_id: &str, _command: &str, _status: &str) {}
}

#[async_trait]
pub trait McpAggregatorClient: Send + Sync {
    async fn list_servers(&self) -> Result<Value, AppError>;
    async fn list_tools(&self, server: &str) -> Result<Value, AppError>;
    async fn call_tool(
        &self,
        server: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, AppError>;
}

#[cfg(test)]
#[derive(Default)]
pub struct NoopMcpAggregator;

#[cfg(test)]
#[async_trait]
impl McpAggregatorClient for NoopMcpAggregator {
    async fn list_servers(&self) -> Result<Value, AppError> {
        Ok(json!([]))
    }

    async fn list_tools(&self, server: &str) -> Result<Value, AppError> {
        Err(AppError::Mcp(format!("unknown server: {server}")))
    }

    async fn call_tool(
        &self,
        server: &str,
        _tool: &str,
        _arguments: Value,
    ) -> Result<Value, AppError> {
        Err(AppError::Mcp(format!("unknown server: {server}")))
    }
}

#[derive(Debug, Deserialize)]
struct ToolInput {
    action: String,
    path: Option<String>,
    start_line: Option<usize>,
    end_line: Option<usize>,
    content: Option<String>,
    overwrite: Option<bool>,
    append: Option<bool>,
    target: Option<String>,
    replacement: Option<String>,
    pattern: Option<String>,
    is_regex: Option<bool>,
    command: Option<String>,
    cwd: Option<String>,
    is_daemon: Option<bool>,
    task_action: Option<String>,
    task_id: Option<String>,
    input: Option<String>,
    skill_name: Option<String>,
    server: Option<String>,
    tool: Option<String>,
    arguments_json: Option<String>,
}

#[derive(Clone)]
pub struct UnifiedToolDispatcher {
    config: Arc<RwLock<AppConfig>>,
    db: StateDb,
    pty: Arc<PtyTaskManager>,
    aggregator: Arc<dyn McpAggregatorClient>,
    sink: Arc<dyn ToolEventSink>,
}

impl UnifiedToolDispatcher {
    pub fn new(
        config: Arc<RwLock<AppConfig>>,
        db: StateDb,
        pty: Arc<PtyTaskManager>,
        aggregator: Arc<dyn McpAggregatorClient>,
        sink: Arc<dyn ToolEventSink>,
    ) -> Self {
        Self {
            config,
            db,
            pty,
            aggregator,
            sink,
        }
    }

    #[cfg(test)]
    pub fn for_test(workspace: std::path::PathBuf) -> Self {
        let cfg = AppConfig {
            active_workspace: Some(workspace),
            ..AppConfig::default()
        };
        Self::new(
            Arc::new(RwLock::new(cfg)),
            StateDb::open_in_memory().expect("test db"),
            Arc::new(PtyTaskManager::new()),
            Arc::new(NoopMcpAggregator),
            Arc::new(NoopToolEventSink),
        )
    }

    fn workspace_guard(&self) -> Result<WorkspaceGuard, AppError> {
        let cfg = self
            .config
            .read()
            .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
        let root = cfg
            .active_workspace
            .clone()
            .ok_or_else(|| AppError::InvalidInput("no active workspace selected".into()))?;
        Ok(WorkspaceGuard::new(root, cfg.unrestricted_access))
    }

    async fn execute_single(
        &self,
        session_id: &str,
        args: Value,
        hold_budget: Duration,
    ) -> Result<Value, AppError> {
        let input: ToolInput = serde_json::from_value(args)?;
        match input.action.as_str() {
            "read_file" => {
                let guard = self.workspace_guard()?;
                let path = req_str(input.path, "path")?;
                let res = read_file_tool(&guard, &path, input.start_line, input.end_line)?;
                Ok(serde_json::to_value(res)?)
            }
            "write_file" => {
                let guard = self.workspace_guard()?;
                let path = req_str(input.path, "path")?;
                let content = input.content.unwrap_or_default();
                let res = write_file_tool(
                    &guard,
                    &path,
                    &content,
                    input.overwrite.unwrap_or(false),
                    input.append.unwrap_or(false),
                )?;
                if !res.unified_diff.is_empty() {
                    self.sink.on_tool_diff(&res.path, &res.unified_diff);
                }
                Ok(serde_json::to_value(res)?)
            }
            "edit_file" => {
                let guard = self.workspace_guard()?;
                let path = req_str(input.path, "path")?;
                let target = req_str(input.target, "target")?;
                let replacement = input.replacement.unwrap_or_default();
                let res = edit_file_tool(&guard, &path, &target, &replacement)?;
                if !res.unified_diff.is_empty() {
                    self.sink.on_tool_diff(&res.path, &res.unified_diff);
                }
                Ok(serde_json::to_value(res)?)
            }
            "list_dir" => {
                let guard = self.workspace_guard()?;
                let res = list_dir_tool(&guard, input.path.as_deref())?;
                Ok(serde_json::to_value(res)?)
            }
            "search_text" => {
                let guard = self.workspace_guard()?;
                let pattern = req_str(input.pattern, "pattern")?;
                let res = search_text_tool(
                    &guard,
                    &pattern,
                    input.path.as_deref(),
                    input.is_regex.unwrap_or(false),
                )?;
                Ok(serde_json::to_value(res)?)
            }
            "run_command" => {
                let guard = self.workspace_guard()?;
                let command = req_str(input.command, "command")?;
                let cwd = match input.cwd.as_deref() {
                    Some(c) if !c.trim().is_empty() => guard.resolve(c)?,
                    _ => guard.root().to_path_buf(),
                };
                let res = self
                    .pty
                    .run_command(
                        session_id,
                        &command,
                        &cwd,
                        input.is_daemon.unwrap_or(false),
                        hold_budget,
                        Some(self.sink.clone()),
                    )
                    .await?;
                Ok(serde_json::to_value(res)?)
            }
            "manage_task" => {
                let task_action = req_str(input.task_action, "task_action")?;
                match task_action.as_str() {
                    "list" => {
                        let tasks = self.pty.list_tasks(Some(session_id))?;
                        Ok(json!({ "tasks": tasks }))
                    }
                    "status" => {
                        let id = req_str(input.task_id, "task_id")?;
                        let res = self.pty.task_status(&id, hold_budget).await?;
                        Ok(serde_json::to_value(res)?)
                    }
                    "send_input" => {
                        let id = req_str(input.task_id, "task_id")?;
                        let text = req_str(input.input, "input")?;
                        let res = self.pty.send_input(&id, &text)?;
                        Ok(serde_json::to_value(res)?)
                    }
                    "kill" => {
                        let id = req_str(input.task_id, "task_id")?;
                        let res = self.pty.kill_task(&id)?;
                        Ok(serde_json::to_value(res)?)
                    }
                    other => Err(AppError::InvalidInput(format!(
                        "unknown task_action: {other}"
                    ))),
                }
            }
            "read_skill" => {
                let guard = self.workspace_guard()?;
                let name = req_str(input.skill_name, "skill_name")?;
                let content = read_skill_by_name(guard.root(), &name)?;
                Ok(json!({ "skill_name": name, "content": content }))
            }
            "workspace_info" => {
                let guard = self.workspace_guard()?;
                let ctx = discover_workspace_context(guard.root());
                Ok(json!({
                    "workspace": ctx.workspace,
                    "unrestricted_access": guard.is_unrestricted(),
                    "has_agents_md": ctx.agents_md.is_some(),
                    "has_gemini_md": ctx.gemini_md.is_some(),
                    "skills": ctx.skills,
                }))
            }
            "mcp_list_servers" => self.aggregator.list_servers().await,
            "mcp_list_tools" => {
                let server = req_str(input.server, "server")?;
                self.aggregator.list_tools(&server).await
            }
            "mcp_call" => {
                let server = req_str(input.server, "server")?;
                let tool = req_str(input.tool, "tool")?;
                let parsed = match input.arguments_json.as_deref() {
                    Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw)?,
                    _ => json!({}),
                };
                self.aggregator.call_tool(&server, &tool, parsed).await
            }
            other => Err(AppError::InvalidInput(format!("unknown action: {other}"))),
        }
    }

    async fn execute_batch(&self, session_id: &str, raw_json: &str) -> Result<Value, AppError> {
        let items: Vec<Value> = serde_json::from_str(raw_json)?;
        if items.is_empty() {
            return Err(AppError::InvalidInput("batch_json cannot be empty".into()));
        }
        let deadline = Instant::now() + Duration::from_secs(SMART_HOLD_SECS);
        let mut steps = Vec::with_capacity(items.len());

        for (idx, item) in items.into_iter().enumerate() {
            let sub_action = item
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if sub_action == "batch" {
                return Err(AppError::InvalidInput("nested batch is not allowed".into()));
            }
            let continue_on_error = item
                .get("continue_on_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(AppError::Mcp(format!(
                    "batch exceeded {SMART_HOLD_SECS}s budget before step {idx}"
                )));
            }

            match self.execute_single(session_id, item, remaining).await {
                Ok(val) => steps.push(json!({ "index": idx, "ok": true, "result": val })),
                Err(err) if continue_on_error => {
                    steps.push(json!({ "index": idx, "ok": false, "error": err.to_string() }));
                }
                Err(err) => {
                    return Err(AppError::Mcp(format!("batch step {idx} failed: {err}")));
                }
            }
        }

        Ok(json!({ "steps": steps }))
    }
}

#[async_trait]
impl McpToolBackend for UnifiedToolDispatcher {
    async fn build_instructions(&self) -> String {
        let (workspace, unrestricted) = match self.config.read() {
            Ok(cfg) => (cfg.active_workspace.clone(), cfg.unrestricted_access),
            Err(_) => (None, false),
        };
        let mode = if unrestricted {
            "unrestricted"
        } else {
            "workspace-scoped"
        };

        let mut out = String::from(
            "You are connected to gemini-desk via the single unified `gemini_desk` tool.\n\
             Always inspect files/workspace before editing and batch independent ops with `action: \"batch\"` + `batch_json`.\n",
        );

        if let Some(ws) = workspace {
            let ctx = discover_workspace_context(&ws);
            out.push_str(&format!(
                "\nActive workspace: `{}` (security: {mode})\n",
                ws.display()
            ));
            if let Some(agents) = ctx.agents_md {
                out.push_str("\n## AGENTS.md\n");
                out.push_str(&agents);
                out.push('\n');
            }
            if let Some(gemini) = ctx.gemini_md {
                out.push_str("\n## GEMINI.md\n");
                out.push_str(&gemini);
                out.push('\n');
            }
            if !ctx.skills.is_empty() {
                out.push_str("\n## Available Skills (load via action=\"read_skill\")\n");
                for skill in ctx.skills {
                    out.push_str(&format!("- `{}`: {}\n", skill.name, skill.description));
                }
            }
        } else {
            out.push_str("\nNo active workspace selected yet in gemini-desk UI.\n");
        }

        if let Ok(servers) = self.aggregator.list_servers().await {
            if let Some(arr) = servers.as_array() {
                if !arr.is_empty() {
                    out.push_str("\n## External MCP Servers (via mcp_list_tools / mcp_call)\n");
                    for s in arr {
                        let name = s.get("name").and_then(|v| v.as_str()).unwrap_or("unknown");
                        let status = s.get("status").and_then(|v| v.as_str()).unwrap_or("idle");
                        out.push_str(&format!("- `{name}` ({status})\n"));
                    }
                }
            }
        }
        out
    }

    async fn call_tool(
        &self,
        session_id: &str,
        name: &str,
        args: Value,
    ) -> Result<Value, AppError> {
        if name != "gemini_desk" {
            return Err(AppError::InvalidInput(format!("unknown tool: {name}")));
        }
        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let args_str = serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_string());
        let summary: String = args_str.chars().take(120).collect();

        self.sink.on_tool_started(session_id, &action, &summary);
        let started = Instant::now();

        let result = if action == "batch" {
            let batch_json = args
                .get("batch_json")
                .and_then(|v| v.as_str())
                .ok_or_else(|| AppError::InvalidInput("missing batch_json".into()))?;
            self.execute_batch(session_id, batch_json).await
        } else {
            self.execute_single(session_id, args, Duration::from_secs(SMART_HOLD_SECS))
                .await
        };

        let elapsed = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
        let status_str = if result.is_ok() { "ok" } else { "error" };
        let _ = self
            .db
            .log_tool_call(session_id, &action, &args_str, status_str, elapsed);
        self.sink
            .on_tool_finished(session_id, &action, result.is_ok(), elapsed);

        result
    }
}

fn req_str(opt: Option<String>, field: &str) -> Result<String, AppError> {
    opt.map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::InvalidInput(format!("missing required field: {field}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_batch_action_executes_sequentially_and_stops_on_error() {
        let ws = std::env::temp_dir().join(format!("gd-batch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&ws).expect("mkdir");
        let dispatcher = UnifiedToolDispatcher::for_test(ws.clone());
        let batch = json!([
            { "action": "write_file", "path": "a.txt", "content": "hi", "overwrite": true },
            { "action": "read_file", "path": "a.txt" }
        ]);
        let out = dispatcher
            .call_tool(
                "sess-1",
                "gemini_desk",
                json!({ "action": "batch", "batch_json": batch.to_string() }),
            )
            .await
            .expect("batch");
        assert_eq!(out["steps"].as_array().expect("steps").len(), 2);

        let failing_batch = json!([
            { "action": "read_file", "path": "missing.txt" },
            { "action": "write_file", "path": "should_not_exist.txt", "content": "no" }
        ]);
        let err = dispatcher
            .call_tool(
                "sess-1",
                "gemini_desk",
                json!({ "action": "batch", "batch_json": failing_batch.to_string() }),
            )
            .await;
        assert!(err.is_err());
        assert!(!ws.join("should_not_exist.txt").exists());
        let _ = std::fs::remove_dir_all(&ws);
    }
}
