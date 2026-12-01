#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)]
mod aggregator;
#[allow(dead_code)]
mod config;
#[allow(dead_code)]
mod db;
#[allow(dead_code)]
mod error;
#[allow(dead_code)]
mod mcp_server;
#[allow(dead_code)]
mod tools;
#[allow(dead_code)]
mod tunnel;

#[tauri::command]
fn bridge_emit(_event_type: String, _payload_json: String) {}

fn main() {
    if let Err(err) = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![bridge_emit])
        .run(tauri::generate_context!())
    {
        eprintln!("failed to run gemini-desk: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn placeholder_scaffold_compiles() {
        assert_eq!(2 + 2, 4);
    }
}
