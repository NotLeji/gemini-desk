fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "bridge_emit",
        "get_app_state",
        "set_workspace",
        "set_unrestricted_access",
        "set_auto_approve_connector",
        "send_prompt",
        "new_chat",
        "select_conversation",
        "select_model",
        "refresh_models",
        "stop_generation",
        "respond_permission",
        "toggle_gemini_webview",
        "open_gemini_connectors",
        "list_accounts",
        "add_account",
        "switch_account",
        "tunnel_start",
        "tunnel_stop",
        "mcp_list_servers",
        "mcp_connect_server",
        "mcp_toggle_server",
        "mcp_list_tools",
        "mcp_save_config",
        "kill_task",
    ]);
    let attrs = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(err) = tauri_build::try_build(attrs) {
        panic!("failed to run tauri-build: {err}");
    }
}
