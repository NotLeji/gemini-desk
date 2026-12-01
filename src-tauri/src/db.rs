use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Clone)]
pub struct StateDb {
    conn: Arc<Mutex<Connection>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogRow {
    pub id: i64,
    pub session_id: String,
    pub action: String,
    pub args_json: String,
    pub status: String,
    pub duration_ms: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct OAuthClientRecord {
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub client_secret_hash: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OAuthCodeRecord {
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub scope: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone)]
pub struct OAuthTokenRecord {
    pub client_id: String,
    pub expires_at: i64,
}

impl StateDb {
    pub fn open(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = WAL;")?;
        conn.busy_timeout(Duration::from_millis(5000))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, AppError> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(Duration::from_millis(5000))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn lock(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        self.conn
            .lock()
            .map_err(|err| AppError::Internal(format!("sqlite mutex poisoned: {err}")))
    }

    fn migrate(&self) -> Result<(), AppError> {
        let conn = self.lock()?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS oauth_clients (
                client_id TEXT PRIMARY KEY,
                client_name TEXT NOT NULL,
                redirect_uris_json TEXT NOT NULL,
                client_secret_hash TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS oauth_codes (
                code_hash TEXT PRIMARY KEY,
                client_id TEXT NOT NULL,
                redirect_uri TEXT NOT NULL,
                code_challenge TEXT NOT NULL,
                code_challenge_method TEXT NOT NULL,
                scope TEXT NOT NULL,
                expires_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS oauth_tokens (
                token_hash TEXT PRIMARY KEY,
                client_id TEXT NOT NULL,
                refresh_hash TEXT NOT NULL,
                prev_refresh_hash TEXT,
                prev_refresh_expires_at INTEGER,
                expires_at INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_oauth_tokens_refresh
                ON oauth_tokens(refresh_hash);
            CREATE TABLE IF NOT EXISTS oauth_access_tokens (
                token_hash TEXT PRIMARY KEY,
                client_id TEXT NOT NULL,
                expires_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tool_audit_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id TEXT NOT NULL,
                action TEXT NOT NULL,
                args_json TEXT NOT NULL,
                status TEXT NOT NULL,
                duration_ms INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );",
        )?;
        Ok(())
    }

    pub fn log_tool_call(
        &self,
        session_id: &str,
        action: &str,
        args_json: &str,
        status: &str,
        duration_ms: i64,
    ) -> Result<(), AppError> {
        let now = unix_now_secs();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO tool_audit_log (session_id, action, args_json, status, duration_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![session_id, action, args_json, status, duration_ms, now],
        )?;
        Ok(())
    }

    pub fn recent_audit_logs(&self, limit: usize) -> Result<Vec<AuditLogRow>, AppError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, action, args_json, status, duration_ms, created_at
             FROM tool_audit_log
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(AuditLogRow {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    action: row.get(2)?,
                    args_json: row.get(3)?,
                    status: row.get(4)?,
                    duration_ms: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn insert_oauth_client(
        &self,
        client_id: &str,
        client_name: &str,
        redirect_uris: &[String],
        client_secret_hash: Option<&str>,
    ) -> Result<(), AppError> {
        let now = unix_now_secs();
        let uris_json = serde_json::to_string(redirect_uris)?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO oauth_clients
             (client_id, client_name, redirect_uris_json, client_secret_hash, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![client_id, client_name, uris_json, client_secret_hash, now],
        )?;
        Ok(())
    }

    pub fn get_oauth_client(&self, client_id: &str) -> Result<Option<OAuthClientRecord>, AppError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT client_name, redirect_uris_json, client_secret_hash
             FROM oauth_clients WHERE client_id = ?1",
        )?;
        let mut rows = stmt.query(params![client_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let uris_raw: String = row.get(1)?;
        let redirect_uris: Vec<String> = serde_json::from_str(&uris_raw)?;
        Ok(Some(OAuthClientRecord {
            client_name: row.get(0)?,
            redirect_uris,
            client_secret_hash: row.get(2)?,
        }))
    }

    pub fn insert_oauth_code(
        &self,
        code_hash: &str,
        record: &OAuthCodeRecord,
    ) -> Result<(), AppError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO oauth_codes
             (code_hash, client_id, redirect_uri, code_challenge, code_challenge_method, scope, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                code_hash,
                record.client_id,
                record.redirect_uri,
                record.code_challenge,
                record.code_challenge_method,
                record.scope,
                record.expires_at
            ],
        )?;
        Ok(())
    }

    pub fn consume_oauth_code(&self, code_hash: &str) -> Result<Option<OAuthCodeRecord>, AppError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT client_id, redirect_uri, code_challenge, code_challenge_method, scope, expires_at
             FROM oauth_codes WHERE code_hash = ?1",
        )?;
        let mut rows = stmt.query(params![code_hash])?;
        let record = if let Some(row) = rows.next()? {
            Some(OAuthCodeRecord {
                client_id: row.get(0)?,
                redirect_uri: row.get(1)?,
                code_challenge: row.get(2)?,
                code_challenge_method: row.get(3)?,
                scope: row.get(4)?,
                expires_at: row.get(5)?,
            })
        } else {
            None
        };
        drop(rows);
        drop(stmt);
        conn.execute(
            "DELETE FROM oauth_codes WHERE code_hash = ?1",
            params![code_hash],
        )?;
        Ok(record)
    }

    pub fn insert_oauth_token(
        &self,
        token_hash: &str,
        client_id: &str,
        refresh_hash: &str,
        expires_at: i64,
    ) -> Result<(), AppError> {
        let now = unix_now_secs();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO oauth_tokens
             (token_hash, client_id, refresh_hash, prev_refresh_hash, prev_refresh_expires_at, expires_at, created_at)
             VALUES (?1, ?2, ?3, NULL, NULL, ?4, ?5)",
            params![token_hash, client_id, refresh_hash, expires_at, now],
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO oauth_access_tokens (token_hash, client_id, expires_at)
             VALUES (?1, ?2, ?3)",
            params![token_hash, client_id, expires_at],
        )?;
        Ok(())
    }

    pub fn get_oauth_token_by_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<OAuthTokenRecord>, AppError> {
        let conn = self.lock()?;
        {
            let mut stmt = conn.prepare(
                "SELECT client_id, expires_at
                 FROM oauth_access_tokens WHERE token_hash = ?1",
            )?;
            let mut rows = stmt.query(params![token_hash])?;
            if let Some(row) = rows.next()? {
                return Ok(Some(OAuthTokenRecord {
                    client_id: row.get(0)?,
                    expires_at: row.get(1)?,
                }));
            }
        }
        let mut stmt = conn.prepare(
            "SELECT client_id, expires_at
             FROM oauth_tokens WHERE token_hash = ?1",
        )?;
        let mut rows = stmt.query(params![token_hash])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        Ok(Some(OAuthTokenRecord {
            client_id: row.get(0)?,
            expires_at: row.get(1)?,
        }))
    }

    pub fn rotate_oauth_token(
        &self,
        client_id: &str,
        old_refresh_hash: &str,
        new_token_hash: &str,
        new_refresh_hash: &str,
        new_expires_at: i64,
        grace_expires_at: i64,
    ) -> Result<bool, AppError> {
        let now = unix_now_secs();
        let conn = self.lock()?;
        let updated = conn.execute(
            "UPDATE oauth_tokens
             SET token_hash = ?1,
                 refresh_hash = ?2,
                 prev_refresh_hash = ?3,
                 prev_refresh_expires_at = ?4,
                 expires_at = ?5,
                 created_at = ?6
             WHERE client_id = ?7 AND refresh_hash = ?3",
            params![
                new_token_hash,
                new_refresh_hash,
                old_refresh_hash,
                grace_expires_at,
                new_expires_at,
                now,
                client_id
            ],
        )?;
        if updated > 0 {
            conn.execute(
                "DELETE FROM oauth_access_tokens WHERE expires_at < ?1",
                params![now],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO oauth_access_tokens (token_hash, client_id, expires_at)
                 VALUES (?1, ?2, ?3)",
                params![new_token_hash, client_id, new_expires_at],
            )?;
        }
        Ok(updated > 0)
    }
}

pub fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_db_migrations_and_audit_log_roundtrip() {
        let db = StateDb::open_in_memory().expect("open db");
        db.log_tool_call("sess-1", "read_file", "{\"path\":\"a.txt\"}", "ok", 12)
            .expect("insert audit");
        let rows = db.recent_audit_logs(10).expect("query audit");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, "read_file");
    }

    #[test]
    fn test_db_open_file_wal_mode() {
        let dir = std::env::temp_dir().join(format!("gd-db-{}", uuid::Uuid::new_v4()));
        let db = StateDb::open(&dir.join("state.db")).expect("open file db");
        db.log_tool_call("s1", "list_dir", "{}", "ok", 3)
            .expect("log call");
        assert_eq!(db.recent_audit_logs(5).expect("rows").len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
