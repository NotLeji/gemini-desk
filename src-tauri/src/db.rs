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
