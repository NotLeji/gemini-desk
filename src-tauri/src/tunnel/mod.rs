use std::env;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use regex::Regex;
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use crate::config::TunnelMode;
use crate::error::AppError;

#[derive(Debug, Clone, Serialize)]
pub struct TunnelAvailability {
    pub tailscale: bool,
    pub cloudflared: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TunnelStatus {
    pub active: bool,
    pub mode: TunnelMode,
    pub public_url: Option<String>,
    pub last_error: Option<String>,
    pub warning: Option<String>,
}

#[derive(Default)]
struct TunnelRuntime {
    status: TunnelStatus,
    child: Option<Child>,
}

#[derive(Clone, Default)]
pub struct TunnelManager {
    runtime: Arc<Mutex<TunnelRuntime>>,
}

impl TunnelManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn detect_binaries() -> TunnelAvailability {
        TunnelAvailability {
            tailscale: binary_in_path("tailscale"),
            cloudflared: binary_in_path("cloudflared"),
        }
    }

    pub fn status(&self) -> TunnelStatus {
        self.runtime
            .lock()
            .map(|rt| rt.status.clone())
            .unwrap_or_default()
    }

    pub async fn start(&self, mode: TunnelMode, port: u16) -> Result<TunnelStatus, AppError> {
        let _ = self.stop().await;

        match mode {
            TunnelMode::Disabled => Ok(self.status()),
            TunnelMode::TailscaleFunnel => self.start_tailscale(port).await,
            TunnelMode::CloudflareNamed { token, hostname } => {
                self.start_cloudflare_named(token, hostname).await
            }
            TunnelMode::CloudflareQuick => self.start_cloudflare_quick(port).await,
        }
    }

    async fn start_tailscale(&self, port: u16) -> Result<TunnelStatus, AppError> {
        let output = Command::new("tailscale")
            .args(["funnel", "--bg", &port.to_string()])
            .output()
            .await
            .map_err(|err| AppError::Tunnel(format!("failed to invoke tailscale: {err}")))?;
        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(AppError::Tunnel(format!(
                "tailscale funnel failed: {err_msg}"
            )));
        }

        let status_out = Command::new("tailscale")
            .args(["status", "--json"])
            .output()
            .await
            .map_err(|err| AppError::Tunnel(format!("tailscale status failed: {err}")))?;
        let parsed: serde_json::Value = serde_json::from_slice(&status_out.stdout)
            .map_err(|err| AppError::Tunnel(format!("invalid tailscale status JSON: {err}")))?;
        let dns_name = parsed
            .get("Self")
            .and_then(|s| s.get("DNSName"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim_end_matches('.'))
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::Tunnel("tailscale status missing Self.DNSName".into()))?;

        let status = TunnelStatus {
            active: true,
            mode: TunnelMode::TailscaleFunnel,
            public_url: Some(format!("https://{dns_name}")),
            last_error: None,
            warning: None,
        };
        if let Ok(mut rt) = self.runtime.lock() {
            rt.status = status.clone();
        }
        Ok(status)
    }

    async fn start_cloudflare_named(
        &self,
        token: String,
        hostname: String,
    ) -> Result<TunnelStatus, AppError> {
        let trimmed_tok = token.trim().to_string();
        let trimmed_host = hostname
            .trim()
            .trim_start_matches("https://")
            .trim_end_matches('/')
            .to_string();
        if trimmed_tok.is_empty() || trimmed_host.is_empty() {
            return Err(AppError::InvalidInput(
                "Cloudflare Named Tunnel requires both token and hostname".into(),
            ));
        }

        let mut child = Command::new("cloudflared")
            .args(["tunnel", "--no-autoupdate", "run", "--token", &trimmed_tok])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| AppError::Tunnel(format!("failed to start cloudflared: {err}")))?;

        let stderr = child.stderr.take();
        tokio::time::sleep(Duration::from_millis(400)).await;
        if let Some(exit) = child.try_wait()? {
            let mut err_detail = String::new();
            if let Some(mut s) = stderr {
                use tokio::io::AsyncReadExt;
                let _ = s.read_to_string(&mut err_detail).await;
            }
            return Err(AppError::Tunnel(format!(
                "cloudflared exited ({exit}): {}",
                err_detail.trim()
            )));
        }
        if let Some(s) = stderr {
            let mut lines = BufReader::new(s).lines();
            tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        }

        let status = TunnelStatus {
            active: true,
            mode: TunnelMode::CloudflareNamed {
                token: trimmed_tok,
                hostname: trimmed_host.clone(),
            },
            public_url: Some(format!("https://{trimmed_host}")),
            last_error: None,
            warning: None,
        };
        if let Ok(mut rt) = self.runtime.lock() {
            rt.child = Some(child);
            rt.status = status.clone();
        }
        Ok(status)
    }

    async fn start_cloudflare_quick(&self, port: u16) -> Result<TunnelStatus, AppError> {
        let mut child = Command::new("cloudflared")
            .args([
                "tunnel",
                "--no-autoupdate",
                "--url",
                &format!("http://127.0.0.1:{port}"),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| AppError::Tunnel(format!("failed to start cloudflared: {err}")))?;

        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| AppError::Tunnel("cloudflared stderr unavailable".into()))?;
        let mut lines = BufReader::new(stderr).lines();

        let found_url = tokio::time::timeout(Duration::from_secs(15), async {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(url) = parse_trycloudflare_url(&line) {
                    return Some(url);
                }
            }
            None
        })
        .await
        .ok()
        .flatten();

        let Some(url) = found_url else {
            let _ = child.kill().await;
            return Err(AppError::Tunnel(
                "timed out waiting for trycloudflare.com URL".into(),
            ));
        };

        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });

        let status = TunnelStatus {
            active: true,
            mode: TunnelMode::CloudflareQuick,
            public_url: Some(url),
            last_error: None,
            warning: Some(
                "Quick tunnels rotate hostname on restart; Gemini Custom Connector must be re-linked if restarted."
                    .into(),
            ),
        };
        if let Ok(mut rt) = self.runtime.lock() {
            rt.child = Some(child);
            rt.status = status.clone();
        }
        Ok(status)
    }

    pub async fn stop(&self) -> Result<TunnelStatus, AppError> {
        let (prev_mode, prev_child) = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|err| AppError::Internal(format!("tunnel lock poisoned: {err}")))?;
            let mode = rt.status.mode.clone();
            let child = rt.child.take();
            rt.status = TunnelStatus::default();
            (mode, child)
        };

        if let Some(mut child) = prev_child {
            let _ = child.kill().await;
        }
        if matches!(prev_mode, TunnelMode::TailscaleFunnel) {
            let _ = Command::new("tailscale")
                .args(["funnel", "off"])
                .output()
                .await;
        }
        Ok(self.status())
    }
}

pub fn parse_trycloudflare_url(line: &str) -> Option<String> {
    let re = Regex::new(r"https://[a-zA-Z0-9.-]+\.trycloudflare\.com").ok()?;
    re.find(line).map(|m| m.as_str().to_string())
}

fn binary_in_path(name: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| is_executable(&dir.join(name)))
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cloudflared_quick_tunnel_url() {
        let line = "2026-12-01T10:00:00Z INF |  https://lucky-otter-1234.trycloudflare.com  |";
        assert_eq!(
            parse_trycloudflare_url(line),
            Some("https://lucky-otter-1234.trycloudflare.com".to_string())
        );
        assert_eq!(parse_trycloudflare_url("no tunnel url here"), None);
    }
}
