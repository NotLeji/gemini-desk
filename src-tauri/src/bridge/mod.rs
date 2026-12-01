use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::config::AccountProfile;
use crate::error::AppError;

const DEFAULT_SELECTORS_JSON: &str = include_str!("selectors.json");
const BRIDGE_JS_TEMPLATE: &str = include_str!("bridge.js");
const GEMINI_APP_URL: &str = "https://gemini.google.com/app";
const GEMINI_CONNECTORS_URL: &str = "https://gemini.google.com/customize/connectors";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BridgeAttentionReason {
    GoogleSignInRequired,
    CaptchaChallenge,
    RateLimited,
}

#[derive(Clone)]
pub struct BridgeManager {
    active_account_id: Arc<Mutex<String>>,
    selectors_json: Arc<String>,
    visible: Arc<Mutex<bool>>,
}

impl BridgeManager {
    pub fn load_or_seed(
        selectors_path: &Path,
        active_account_id: String,
    ) -> Result<Self, AppError> {
        let selectors_json = if selectors_path.exists() {
            let raw = fs::read_to_string(selectors_path)?;
            match serde_json::from_str::<serde_json::Value>(&raw) {
                Ok(val) => {
                    let ver = val.get("version").and_then(|v| v.as_u64()).unwrap_or(1);
                    if ver < 2 {
                        let _ = fs::write(selectors_path, DEFAULT_SELECTORS_JSON);
                        DEFAULT_SELECTORS_JSON.to_string()
                    } else {
                        raw
                    }
                }
                Err(_) => DEFAULT_SELECTORS_JSON.to_string(),
            }
        } else {
            if let Some(parent) = selectors_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
            {
                fs::create_dir_all(parent)?;
            }
            fs::write(selectors_path, DEFAULT_SELECTORS_JSON)?;
            DEFAULT_SELECTORS_JSON.to_string()
        };

        Ok(Self {
            active_account_id: Arc::new(Mutex::new(active_account_id)),
            selectors_json: Arc::new(selectors_json),
            visible: Arc::new(Mutex::new(false)),
        })
    }

    pub fn is_visible(&self) -> bool {
        self.visible.lock().map(|g| *g).unwrap_or(false)
    }

    pub fn build_init_script(&self) -> String {
        BRIDGE_JS_TEMPLATE.replace("__SELECTORS_JSON__", &self.selectors_json)
    }

    pub fn ensure_webview(
        &self,
        app: &AppHandle,
        profile: &AccountProfile,
        visible: bool,
    ) -> Result<(), AppError> {
        let label = format!("gemini-{}", profile.id);
        if let Some(win) = app.get_webview_window(&label) {
            if visible {
                let _ = win.show();
                let _ = win.set_focus();
            } else {
                let _ = win.hide();
            }
            if let Ok(mut v) = self.visible.lock() {
                *v = visible;
            }
            return Ok(());
        }

        fs::create_dir_all(&profile.data_dir)?;
        let url: tauri::Url = GEMINI_APP_URL
            .parse()
            .map_err(|err| AppError::Bridge(format!("invalid Gemini URL: {err}")))?;
        let init_script = self.build_init_script();

        let nav_app = app.clone();
        let load_app = app.clone();
        let win = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
            .title(format!("Gemini Web — {}", profile.label))
            .inner_size(1100.0, 820.0)
            .visible(visible)
            .data_directory(profile.data_dir.clone())
            .initialization_script(&init_script)
            .on_navigation(move |target_url| {
                emit_attention_if_needed(&nav_app, target_url.as_str());
                true
            })
            .on_page_load(move |_win, payload| {
                emit_attention_if_needed(&load_app, payload.url().as_str());
            })
            .build()
            .map_err(|err| AppError::Bridge(format!("failed to create Gemini WebView: {err}")))?;

        crate::enable_hardware_acceleration(&win);

        let win_for_close = win.clone();
        let vis_for_close = self.visible.clone();
        win.on_window_event(move |event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = win_for_close.hide();
                if let Ok(mut v) = vis_for_close.lock() {
                    *v = false;
                }
            }
        });

        if visible {
            let _ = win.show();
            let _ = win.set_focus();
        }
        if let Ok(mut id) = self.active_account_id.lock() {
            *id = profile.id.clone();
        }
        if let Ok(mut v) = self.visible.lock() {
            *v = visible;
        }
        Ok(())
    }

    pub fn eval_bridge(
        &self,
        app: &AppHandle,
        profile: &AccountProfile,
        js: &str,
    ) -> Result<(), AppError> {
        self.ensure_webview(app, profile, self.is_visible())?;
        let label = format!("gemini-{}", profile.id);
        let win = app
            .get_webview_window(&label)
            .ok_or_else(|| AppError::Bridge("Gemini WebView not available".into()))?;
        win.eval(js)
            .map_err(|err| AppError::Bridge(format!("webview eval failed: {err}")))?;
        Ok(())
    }

    pub fn toggle_visibility(
        &self,
        app: &AppHandle,
        profile: &AccountProfile,
        visible: Option<bool>,
    ) -> Result<bool, AppError> {
        let next = visible.unwrap_or_else(|| !self.is_visible());
        self.ensure_webview(app, profile, next)?;
        Ok(next)
    }

    pub fn open_connectors(
        &self,
        app: &AppHandle,
        profile: &AccountProfile,
    ) -> Result<(), AppError> {
        self.ensure_webview(app, profile, true)?;
        let label = format!("gemini-{}", profile.id);
        let win = app
            .get_webview_window(&label)
            .ok_or_else(|| AppError::Bridge("Gemini WebView not available".into()))?;
        let target = serde_json::to_string(GEMINI_CONNECTORS_URL)?;
        let js = format!("window.location.href = {target};");
        win.eval(&js)
            .map_err(|err| AppError::Bridge(format!("failed to open connectors: {err}")))?;
        Ok(())
    }

    pub fn switch_profile(
        &self,
        app: &AppHandle,
        old_id: &str,
        next_profile: &AccountProfile,
    ) -> Result<(), AppError> {
        if old_id != next_profile.id {
            let old_label = format!("gemini-{old_id}");
            if let Some(old_win) = app.get_webview_window(&old_label) {
                let _ = old_win.destroy();
            }
        }
        if let Ok(mut id) = self.active_account_id.lock() {
            *id = next_profile.id.clone();
        }
        self.ensure_webview(app, next_profile, self.is_visible())
    }
}

pub fn classify_url_state(url: &str) -> Option<BridgeAttentionReason> {
    let lower = url.to_ascii_lowercase();
    if lower.contains("accounts.google.com")
        || lower.contains("/servicelogin")
        || lower.contains("/v3/signin")
    {
        return Some(BridgeAttentionReason::GoogleSignInRequired);
    }
    if lower.contains("/sorry/") || lower.contains("recaptcha") {
        return Some(BridgeAttentionReason::CaptchaChallenge);
    }
    None
}

fn emit_attention_if_needed(app: &AppHandle, url: &str) {
    if let Some(reason) = classify_url_state(url) {
        let _ = app.emit_to(
            "main",
            "bridge:needs_attention",
            json!({
                "reason": reason,
                "url": url,
                "detail": "Gemini Web requires attention in the visible browser window."
            }),
        );
    } else if url.starts_with("https://gemini.google.com/") {
        let _ = app.emit_to(
            "main",
            "bridge:needs_attention",
            json!({
                "reason": "cleared",
                "url": url,
                "detail": ""
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bridge_emits_needs_attention_on_auth_redirect() {
        let event = classify_url_state("https://accounts.google.com/v3/signin/identifier");
        assert_eq!(event, Some(BridgeAttentionReason::GoogleSignInRequired));
        assert_eq!(classify_url_state("https://gemini.google.com/app"), None);
    }
}
