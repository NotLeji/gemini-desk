#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aggregator;
mod bridge;
mod config;
mod db;
mod error;
mod mcp_server;
mod tools;
mod tunnel;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewWindow};

use crate::aggregator::McpAggregator;
use crate::bridge::BridgeManager;
use crate::config::{AccountProfile, AccountsStore, AppConfig, AppPaths, AuthConfig, TunnelMode};
use crate::db::{AuditLogRow, StateDb};
use crate::error::AppError;
use crate::mcp_server::oauth::OAuthService;
use crate::mcp_server::session::SessionManager;
use crate::mcp_server::{build_router, McpServerState};
use crate::tools::pty::PtyTaskManager;
use crate::tools::{ToolEventSink, UnifiedToolDispatcher};
use crate::tunnel::{TunnelAvailability, TunnelManager, TunnelStatus};

const MAX_BRIDGE_PAYLOAD_BYTES: usize = 1024 * 1024;

#[derive(Clone)]
struct AppState {
    paths: AppPaths,
    config: Arc<RwLock<AppConfig>>,
    auth: AuthConfig,
    accounts: Arc<Mutex<AccountsStore>>,
    db: StateDb,
    pty: Arc<PtyTaskManager>,
    aggregator: McpAggregator,
    tunnel: TunnelManager,
    bridge: BridgeManager,
}

impl AppState {
    fn active_profile(&self) -> Result<AccountProfile, AppError> {
        let store = self
            .accounts
            .lock()
            .map_err(|err| AppError::Internal(format!("accounts lock poisoned: {err}")))?;
        store
            .accounts
            .iter()
            .find(|a| a.id == store.active_id)
            .cloned()
            .or_else(|| store.accounts.first().cloned())
            .ok_or_else(|| AppError::Bridge("no account profiles configured".into()))
    }
}

struct TauriToolEventSink {
    app: AppHandle,
}

impl ToolEventSink for TauriToolEventSink {
    fn on_tool_started(&self, session_id: &str, action: &str, summary: &str) {
        let _ = self.app.emit_to(
            "main",
            "hud:tool_started",
            json!({
                "session_id": session_id,
                "action": action,
                "summary": summary
            }),
        );
    }

    fn on_tool_stdout(&self, task_id: &str, chunk: &str) {
        let _ = self.app.emit_to(
            "main",
            "hud:tool_stdout",
            json!({
                "task_id": task_id,
                "chunk": chunk
            }),
        );
    }

    fn on_tool_diff(&self, path: &str, unified_diff: &str) {
        let _ = self.app.emit_to(
            "main",
            "hud:tool_diff",
            json!({
                "path": path,
                "unified_diff": unified_diff
            }),
        );
    }

    fn on_tool_finished(&self, session_id: &str, action: &str, ok: bool, duration_ms: i64) {
        let _ = self.app.emit_to(
            "main",
            "hud:tool_finished",
            json!({
                "session_id": session_id,
                "action": action,
                "ok": ok,
                "duration_ms": duration_ms
            }),
        );
    }

    fn on_task_status(&self, task_id: &str, command: &str, status: &str) {
        let _ = self.app.emit_to(
            "main",
            "hud:task_status",
            json!({
                "task_id": task_id,
                "command": command,
                "status": status
            }),
        );
    }
}

#[derive(Serialize)]
struct AppStateSnapshot {
    config: AppConfig,
    owner_password: String,
    accounts: AccountsStore,
    tunnel_status: TunnelStatus,
    tunnel_availability: TunnelAvailability,
    gemini_visible: bool,
    mcp_raw_config: String,
    recent_audit_logs: Vec<AuditLogRow>,
}

#[tauri::command]
fn bridge_emit(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
    event_type: String,
    payload_json: String,
) -> Result<(), AppError> {
    if !window.label().starts_with("gemini-") {
        return Err(AppError::Bridge(
            "bridge_emit only permitted from gemini-* windows".into(),
        ));
    }
    if payload_json.len() > MAX_BRIDGE_PAYLOAD_BYTES {
        return Err(AppError::InvalidInput("bridge payload too large".into()));
    }
    let payload: Value = serde_json::from_str(&payload_json)?;

    let target_event = match event_type.as_str() {
        "turn_delta" => "bridge:turn_delta",
        "turn_complete" => "bridge:turn_complete",
        "conversations" => "bridge:conversations",
        "models" => "bridge:models",
        "needs_attention" => "bridge:needs_attention",
        "permission_prompt" => {
            let auto_approve = state
                .config
                .read()
                .map(|c| c.auto_approve_connector)
                .unwrap_or(false);
            let is_self = payload
                .get("connector_name")
                .and_then(|v| v.as_str())
                .is_some_and(|n| n == "gemini-desk");
            if auto_approve && is_self {
                let profile = state.active_profile()?;
                let _ = state.bridge.eval_bridge(
                    &app,
                    &profile,
                    "window.__geminiDeskBridge?.clickPermissionAction('allow')",
                );
                return Ok(());
            }
            "bridge:permission_prompt"
        }
        other => {
            return Err(AppError::InvalidInput(format!(
                "unsupported bridge event_type: {other}"
            )));
        }
    };

    app.emit_to("main", target_event, payload)
        .map_err(|err| AppError::Bridge(format!("emit failed: {err}")))?;
    Ok(())
}

#[tauri::command]
fn get_app_state(state: State<'_, AppState>) -> Result<AppStateSnapshot, AppError> {
    let config = state
        .config
        .read()
        .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?
        .clone();
    let accounts = state
        .accounts
        .lock()
        .map_err(|err| AppError::Internal(format!("accounts lock poisoned: {err}")))?
        .clone();
    Ok(AppStateSnapshot {
        config,
        owner_password: state.auth.owner_password.clone(),
        accounts,
        tunnel_status: state.tunnel.status(),
        tunnel_availability: TunnelManager::detect_binaries(),
        gemini_visible: state.bridge.is_visible(),
        mcp_raw_config: state.aggregator.raw_config_json()?,
        recent_audit_logs: state.db.recent_audit_logs(30)?,
    })
}

#[tauri::command]
fn set_workspace(state: State<'_, AppState>, path: String) -> Result<AppConfig, AppError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput(
            "workspace path cannot be empty".into(),
        ));
    }
    let dir = PathBuf::from(trimmed);
    if !dir.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "directory does not exist: {}",
            dir.display()
        )));
    }
    let updated = {
        let mut cfg = state
            .config
            .write()
            .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
        cfg.active_workspace = Some(dir);
        cfg.save(&state.paths.settings_path())?;
        cfg.clone()
    };
    Ok(updated)
}

#[tauri::command]
fn set_unrestricted_access(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<AppConfig, AppError> {
    let mut cfg = state
        .config
        .write()
        .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
    cfg.unrestricted_access = enabled;
    cfg.save(&state.paths.settings_path())?;
    Ok(cfg.clone())
}

#[tauri::command]
fn set_auto_approve_connector(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<AppConfig, AppError> {
    let mut cfg = state
        .config
        .write()
        .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
    cfg.auto_approve_connector = enabled;
    cfg.save(&state.paths.settings_path())?;
    Ok(cfg.clone())
}

#[tauri::command]
fn send_prompt(app: AppHandle, state: State<'_, AppState>, prompt: String) -> Result<(), AppError> {
    let profile = state.active_profile()?;
    let encoded = serde_json::to_string(&prompt)?;
    let js = format!("window.__geminiDeskBridge?.sendPrompt({encoded})");
    state.bridge.eval_bridge(&app, &profile, &js)
}

#[tauri::command]
fn new_chat(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    let profile = state.active_profile()?;
    state
        .bridge
        .eval_bridge(&app, &profile, "window.__geminiDeskBridge?.newChat()")
}

#[tauri::command]
fn select_conversation(
    app: AppHandle,
    state: State<'_, AppState>,
    id_or_url: String,
) -> Result<(), AppError> {
    let profile = state.active_profile()?;
    let encoded = serde_json::to_string(&id_or_url)?;
    let js = format!("window.__geminiDeskBridge?.selectConversation({encoded})");
    state.bridge.eval_bridge(&app, &profile, &js)
}

#[tauri::command]
fn select_model(app: AppHandle, state: State<'_, AppState>, model: String) -> Result<(), AppError> {
    let profile = state.active_profile()?;
    let encoded = serde_json::to_string(&model)?;
    let js = format!("window.__geminiDeskBridge?.selectModel({encoded})");
    state.bridge.eval_bridge(&app, &profile, &js)
}

#[tauri::command]
fn refresh_models(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    let profile = state.active_profile()?;
    state
        .bridge
        .eval_bridge(&app, &profile, "window.__geminiDeskBridge?.refreshModels()")
}

#[tauri::command]
fn stop_generation(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    let profile = state.active_profile()?;
    state.bridge.eval_bridge(
        &app,
        &profile,
        "window.__geminiDeskBridge?.stopGeneration()",
    )
}

#[tauri::command]
fn respond_permission(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
) -> Result<(), AppError> {
    let profile = state.active_profile()?;
    let encoded = serde_json::to_string(&action)?;
    let js = format!("window.__geminiDeskBridge?.clickPermissionAction({encoded})");
    state.bridge.eval_bridge(&app, &profile, &js)
}

#[tauri::command]
fn toggle_gemini_webview(
    app: AppHandle,
    state: State<'_, AppState>,
    visible: Option<bool>,
) -> Result<bool, AppError> {
    let profile = state.active_profile()?;
    state.bridge.toggle_visibility(&app, &profile, visible)
}

#[tauri::command]
fn open_gemini_connectors(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    let profile = state.active_profile()?;
    state.bridge.open_connectors(&app, &profile)
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<AccountsStore, AppError> {
    let store = state
        .accounts
        .lock()
        .map_err(|err| AppError::Internal(format!("accounts lock poisoned: {err}")))?;
    Ok(store.clone())
}

#[tauri::command]
fn add_account(state: State<'_, AppState>, label: String) -> Result<AccountsStore, AppError> {
    let clean = label.trim();
    if clean.is_empty() {
        return Err(AppError::InvalidInput(
            "account label cannot be empty".into(),
        ));
    }
    let id = uuid::Uuid::new_v4().to_string();
    let profile = AccountProfile {
        id: id.clone(),
        label: clean.to_string(),
        data_dir: state.paths.profiles_root().join(&id),
    };
    std::fs::create_dir_all(&profile.data_dir)?;

    let mut store = state
        .accounts
        .lock()
        .map_err(|err| AppError::Internal(format!("accounts lock poisoned: {err}")))?;
    store.accounts.push(profile);
    store.save(&state.paths.accounts_path())?;
    Ok(store.clone())
}

#[tauri::command]
fn switch_account(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
) -> Result<AccountsStore, AppError> {
    let (old_id, next_profile, snapshot) = {
        let mut store = state
            .accounts
            .lock()
            .map_err(|err| AppError::Internal(format!("accounts lock poisoned: {err}")))?;
        let target = store
            .accounts
            .iter()
            .find(|a| a.id == account_id)
            .cloned()
            .ok_or_else(|| AppError::InvalidInput(format!("unknown account_id: {account_id}")))?;
        let old = store.active_id.clone();
        store.active_id = target.id.clone();
        store.save(&state.paths.accounts_path())?;
        (old, target, store.clone())
    };
    state.bridge.switch_profile(&app, &old_id, &next_profile)?;
    Ok(snapshot)
}

#[tauri::command]
async fn tunnel_start(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: TunnelMode,
) -> Result<TunnelStatus, AppError> {
    let port = state
        .config
        .read()
        .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?
        .port;
    let status = state.tunnel.start(mode.clone(), port).await?;
    {
        let mut cfg = state
            .config
            .write()
            .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
        cfg.tunnel_mode = mode;
        cfg.public_url = status.public_url.clone();
        cfg.save(&state.paths.settings_path())?;
    }
    let _ = app.emit_to("main", "tunnel:status", &status);
    Ok(status)
}

#[tauri::command]
async fn tunnel_stop(app: AppHandle, state: State<'_, AppState>) -> Result<TunnelStatus, AppError> {
    let status = state.tunnel.stop().await?;
    {
        let mut cfg = state
            .config
            .write()
            .map_err(|err| AppError::Internal(format!("config lock poisoned: {err}")))?;
        cfg.tunnel_mode = TunnelMode::Disabled;
        cfg.public_url = None;
        cfg.save(&state.paths.settings_path())?;
    }
    let _ = app.emit_to("main", "tunnel:status", &status);
    Ok(status)
}

#[tauri::command]
async fn mcp_list_servers(state: State<'_, AppState>) -> Result<Value, AppError> {
    use crate::tools::McpAggregatorClient;
    state.aggregator.list_servers().await
}

#[tauri::command]
async fn mcp_connect_server(state: State<'_, AppState>, name: String) -> Result<Value, AppError> {
    state.aggregator.connect_server(&name).await
}

#[tauri::command]
async fn mcp_toggle_server(
    state: State<'_, AppState>,
    name: String,
    enabled: bool,
) -> Result<Value, AppError> {
    use crate::tools::McpAggregatorClient;
    state.aggregator.set_enabled(&name, enabled).await?;
    state.aggregator.list_servers().await
}

#[tauri::command]
async fn mcp_list_tools(state: State<'_, AppState>, server: String) -> Result<Value, AppError> {
    use crate::tools::McpAggregatorClient;
    state.aggregator.list_tools(&server).await
}

#[tauri::command]
async fn mcp_save_config(state: State<'_, AppState>, raw_json: String) -> Result<Value, AppError> {
    use crate::tools::McpAggregatorClient;
    state.aggregator.save_config(&raw_json).await?;
    state.aggregator.list_servers().await
}

#[tauri::command]
fn kill_task(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> Result<Value, AppError> {
    let res = state.pty.kill_task(&task_id)?;
    let _ = app.emit_to(
        "main",
        "hud:task_status",
        json!({
            "task_id": task_id,
            "command": "",
            "status": "killed"
        }),
    );
    Ok(serde_json::to_value(res)?)
}

fn bootstrap_state() -> Result<AppState, AppError> {
    let paths = AppPaths::resolve()?;
    let mut loaded_cfg = AppConfig::load_or_create(&paths.settings_path())?;
    loaded_cfg.public_url = None;
    let config = Arc::new(RwLock::new(loaded_cfg));
    let auth = AuthConfig::load_or_create(&paths.auth_path())?;
    let accounts = AccountsStore::load_or_create(&paths.accounts_path(), &paths.profiles_root())?;
    let active_id = accounts.active_id.clone();
    let db = StateDb::open(&paths.db_path())?;
    let pty = Arc::new(PtyTaskManager::new());
    let aggregator = McpAggregator::load(paths.mcp_config_path())?;
    let tunnel = TunnelManager::new();
    let bridge = BridgeManager::load_or_seed(&paths.selectors_path(), active_id)?;

    Ok(AppState {
        paths,
        config,
        auth,
        accounts: Arc::new(Mutex::new(accounts)),
        db,
        pty,
        aggregator,
        tunnel,
        bridge,
    })
}

pub(crate) fn enable_hardware_acceleration(window: &tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    {
        let _ = window.with_webview(|wv| {
            use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt, WebViewExt};
            let view = wv.inner();
            if let Some(settings) = WebViewExt::settings(&view) {
                settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
                settings.set_enable_webgl(true);
                settings.set_enable_smooth_scrolling(true);
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WEBKIT_FORCE_COMPOSITING_MODE").is_none() {
            std::env::set_var("WEBKIT_FORCE_COMPOSITING_MODE", "1");
        }
    }

    let _ = tracing_subscriber::fmt::try_init();

    let state = match bootstrap_state() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("failed to bootstrap gemini-desk: {err}");
            std::process::exit(1);
        }
    };

    let app_result = tauri::Builder::default()
        .manage(state)
        .setup(|app| {
            let st = app.state::<AppState>();
            let port = st.config.read().map(|c| c.port).unwrap_or(7676);
            let oauth = Arc::new(OAuthService::new(
                st.db.clone(),
                st.auth.owner_password.clone(),
                st.config.clone(),
            ));
            let sink = Arc::new(TauriToolEventSink {
                app: app.handle().clone(),
            });
            let dispatcher = Arc::new(UnifiedToolDispatcher::new(
                st.config.clone(),
                st.db.clone(),
                st.pty.clone(),
                Arc::new(st.aggregator.clone()),
                sink,
            ));
            let mcp_state = Arc::new(McpServerState {
                oauth,
                sessions: SessionManager::new(),
                backend: dispatcher,
            });
            let router = build_router(mcp_state);

            tauri::async_runtime::spawn(async move {
                let addr = format!("127.0.0.1:{port}");
                match tokio::net::TcpListener::bind(&addr).await {
                    Ok(listener) => {
                        if let Err(err) = axum::serve(listener, router).await {
                            tracing::error!("MCP HTTP server error: {err}");
                        }
                    }
                    Err(err) => {
                        tracing::error!("failed to bind {addr}: {err}");
                    }
                }
            });

            if let Some(main_win) = app.get_webview_window("main") {
                enable_hardware_acceleration(&main_win);
            }
            if let Ok(profile) = st.active_profile() {
                if let Err(err) = st.bridge.ensure_webview(app.handle(), &profile, false) {
                    tracing::warn!("deferred Gemini WebView init: {err}");
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bridge_emit,
            get_app_state,
            set_workspace,
            set_unrestricted_access,
            set_auto_approve_connector,
            send_prompt,
            new_chat,
            select_conversation,
            select_model,
            refresh_models,
            stop_generation,
            respond_permission,
            toggle_gemini_webview,
            open_gemini_connectors,
            list_accounts,
            add_account,
            switch_account,
            tunnel_start,
            tunnel_stop,
            mcp_list_servers,
            mcp_connect_server,
            mcp_toggle_server,
            mcp_list_tools,
            mcp_save_config,
            kill_task
        ])
        .build(tauri::generate_context!());

    let app = match app_result {
        Ok(a) => a,
        Err(err) => {
            eprintln!("failed to build gemini-desk: {err}");
            std::process::exit(1);
        }
    };

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            let st = app_handle.state::<AppState>();
            st.pty.kill_all();
            tauri::async_runtime::block_on(async {
                st.aggregator.shutdown_all().await;
                let _ = st.tunnel.stop().await;
            });
        }
    });
}
