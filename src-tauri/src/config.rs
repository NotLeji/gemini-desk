use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TunnelMode {
    #[default]
    Disabled,
    TailscaleFunnel,
    CloudflareNamed {
        token: String,
        hostname: String,
    },
    CloudflareQuick,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub port: u16,
    pub active_workspace: Option<PathBuf>,
    pub unrestricted_access: bool,
    pub auto_approve_connector: bool,
    pub tunnel_mode: TunnelMode,
    pub public_url: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            port: 7676,
            active_workspace: None,
            unrestricted_access: false,
            auto_approve_connector: false,
            tunnel_mode: TunnelMode::Disabled,
            public_url: None,
        }
    }
}

impl AppConfig {
    #[cfg(test)]
    pub fn with_public_url(url: impl Into<String>) -> Self {
        Self {
            public_url: Some(url.into()),
            ..Self::default()
        }
    }

    pub fn load_or_create(path: &Path) -> Result<Self, AppError> {
        if path.exists() {
            let raw = fs::read_to_string(path)?;
            return Ok(serde_json::from_str(&raw)?);
        }
        let cfg = Self::default();
        cfg.save(path)?;
        Ok(cfg)
    }

    pub fn save(&self, path: &Path) -> Result<(), AppError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_string_pretty(self)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .mode(0o600)
                .open(path)?;
            file.write_all(data.as_bytes())?;
            return Ok(());
        }
        #[cfg(not(unix))]
        {
            fs::write(path, data)?;
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    pub owner_password: String,
}

impl AuthConfig {
    pub fn load_or_create(path: &Path) -> Result<Self, AppError> {
        if path.exists() {
            let raw = fs::read_to_string(path)?;
            return Ok(serde_json::from_str(&raw)?);
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }

        let mut bytes = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut bytes);
        let cfg = Self {
            owner_password: URL_SAFE_NO_PAD.encode(bytes),
        };
        let payload = serde_json::to_string_pretty(&cfg)?;

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }

        match opts.open(path) {
            Ok(mut file) => {
                file.write_all(payload.as_bytes())?;
                file.sync_all()?;
                Ok(cfg)
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                let raw = fs::read_to_string(path)?;
                Ok(serde_json::from_str(&raw)?)
            }
            Err(err) => Err(AppError::Io(err)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountProfile {
    pub id: String,
    pub label: String,
    pub data_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountsStore {
    pub active_id: String,
    pub accounts: Vec<AccountProfile>,
}

impl AccountsStore {
    pub fn load_or_create(path: &Path, profiles_root: &Path) -> Result<Self, AppError> {
        if path.exists() {
            let raw = fs::read_to_string(path)?;
            return Ok(serde_json::from_str(&raw)?);
        }
        let default_profile = AccountProfile {
            id: "default".to_string(),
            label: "Default".to_string(),
            data_dir: profiles_root.join("default"),
        };
        fs::create_dir_all(&default_profile.data_dir)?;
        let store = Self {
            active_id: default_profile.id.clone(),
            accounts: vec![default_profile],
        };
        store.save(path)?;
        Ok(store)
    }

    pub fn save(&self, path: &Path) -> Result<(), AppError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_string_pretty(self)?;
        fs::write(path, data)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self, AppError> {
        let cfg = dirs::config_dir()
            .ok_or_else(|| AppError::Internal("cannot resolve config directory".into()))?
            .join("gemini-desk");
        let data = dirs::data_local_dir()
            .ok_or_else(|| AppError::Internal("cannot resolve local data directory".into()))?
            .join("gemini-desk");
        fs::create_dir_all(&cfg)?;
        fs::create_dir_all(&data)?;
        Ok(Self {
            config_dir: cfg,
            data_dir: data,
        })
    }

    pub fn settings_path(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    pub fn auth_path(&self) -> PathBuf {
        self.config_dir.join("auth.json")
    }

    pub fn accounts_path(&self) -> PathBuf {
        self.config_dir.join("accounts.json")
    }

    pub fn mcp_config_path(&self) -> PathBuf {
        self.config_dir.join("mcp.json")
    }

    pub fn selectors_path(&self) -> PathBuf {
        self.config_dir.join("selectors.json")
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("state.db")
    }

    pub fn profiles_root(&self) -> PathBuf {
        self.data_dir.join("profiles")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_owner_password_generated_and_persisted() {
        let dir = std::env::temp_dir().join(format!("gd-cfg-{}", uuid::Uuid::new_v4()));
        let auth_path = dir.join("auth.json");
        let auth = AuthConfig::load_or_create(&auth_path).expect("create auth");
        assert!(auth.owner_password.len() >= 24);
        let auth2 = AuthConfig::load_or_create(&auth_path).expect("reload auth");
        assert_eq!(auth.owner_password, auth2.owner_password);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&auth_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
