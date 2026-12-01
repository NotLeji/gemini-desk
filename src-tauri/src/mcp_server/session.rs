use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct SessionHandle {
    pub id: String,
    notices: Arc<Mutex<Vec<String>>>,
}

impl SessionHandle {
    pub fn new(id: String) -> Self {
        Self {
            id,
            notices: Arc::new(Mutex::new(Vec::new())),
        }
    }

    #[cfg(test)]
    pub fn push_notice(&self, notice: impl Into<String>) {
        if let Ok(mut queue) = self.notices.lock() {
            queue.push(notice.into());
        }
    }

    pub fn drain_notices(&self) -> Vec<String> {
        if let Ok(mut queue) = self.notices.lock() {
            std::mem::take(&mut *queue)
        } else {
            Vec::new()
        }
    }
}

#[derive(Clone, Default)]
pub struct SessionManager {
    sessions: Arc<Mutex<HashMap<String, SessionHandle>>>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_rehydrate(&self, header_id: Option<&str>) -> SessionHandle {
        let requested = header_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let id = requested.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

        if let Ok(mut map) = self.sessions.lock() {
            return map
                .entry(id.clone())
                .or_insert_with(|| SessionHandle::new(id))
                .clone();
        }
        SessionHandle::new(id)
    }

    #[cfg(test)]
    pub fn exists(&self, id: &str) -> bool {
        self.sessions
            .lock()
            .map(|map| map.contains_key(id))
            .unwrap_or(false)
    }

    pub fn remove(&self, id: &str) -> bool {
        self.sessions
            .lock()
            .map(|mut map| map.remove(id).is_some())
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_soft_session_rehydrates_unknown_id() {
        let mgr = SessionManager::new();
        let s = mgr.get_or_rehydrate(Some("stale-session-from-before-restart"));
        assert_eq!(s.id, "stale-session-from-before-restart");
        assert!(mgr.exists("stale-session-from-before-restart"));
    }

    #[test]
    fn test_session_notice_queue_and_remove() {
        let mgr = SessionManager::new();
        let s = mgr.get_or_rehydrate(None);
        s.push_notice("task done");
        assert_eq!(s.drain_notices(), vec!["task done"]);
        assert!(s.drain_notices().is_empty());
        assert!(mgr.remove(&s.id));
        assert!(!mgr.exists(&s.id));
    }
}
