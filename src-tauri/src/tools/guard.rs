use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct WorkspaceGuard {
    root: PathBuf,
    unrestricted: bool,
}

impl WorkspaceGuard {
    pub fn new(root: PathBuf, unrestricted: bool) -> Self {
        Self { root, unrestricted }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_unrestricted(&self) -> bool {
        self.unrestricted
    }

    pub fn resolve(&self, raw_path: &str) -> Result<PathBuf, AppError> {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput("path cannot be empty".into()));
        }

        let input = Path::new(trimmed);
        let candidate = if input.is_absolute() {
            input.to_path_buf()
        } else {
            self.root.join(input)
        };

        if self.unrestricted {
            return resolve_unrestricted(&candidate);
        }

        let canonical_root = fs::canonicalize(&self.root).map_err(|err| {
            AppError::WorkspaceDenied(format!(
                "workspace root unavailable ({}): {err}",
                self.root.display()
            ))
        })?;

        let mut missing_tail: Vec<OsString> = Vec::new();
        let mut cursor = candidate;

        loop {
            match fs::symlink_metadata(&cursor) {
                Ok(_) => {
                    let canonical = fs::canonicalize(&cursor).map_err(|_| {
                        AppError::WorkspaceDenied(format!(
                            "unresolvable or dangling path: {}",
                            cursor.display()
                        ))
                    })?;
                    if !canonical.starts_with(&canonical_root) {
                        return Err(AppError::WorkspaceDenied(format!(
                            "path escapes active workspace: {trimmed}"
                        )));
                    }
                    let mut out = canonical;
                    for seg in missing_tail.into_iter().rev() {
                        out.push(seg);
                    }
                    return Ok(out);
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    let Some(file_name) = cursor.file_name() else {
                        return Err(AppError::WorkspaceDenied(format!(
                            "path escapes active workspace: {trimmed}"
                        )));
                    };
                    let seg = file_name.to_os_string();
                    if seg == "." || seg == ".." {
                        return Err(AppError::WorkspaceDenied(format!(
                            "traversal segment forbidden in non-existent path: {trimmed}"
                        )));
                    }
                    missing_tail.push(seg);
                    let Some(parent) = cursor.parent() else {
                        return Err(AppError::WorkspaceDenied(format!(
                            "path has no valid parent: {trimmed}"
                        )));
                    };
                    cursor = parent.to_path_buf();
                }
                Err(err) => return Err(AppError::Io(err)),
            }
        }
    }
}

fn resolve_unrestricted(candidate: &Path) -> Result<PathBuf, AppError> {
    if let Ok(canonical) = fs::canonicalize(candidate) {
        return Ok(canonical);
    }
    let mut normalized = PathBuf::new();
    for comp in candidate.components() {
        match comp {
            Component::Prefix(p) => normalized.push(p.as_os_str()),
            Component::RootDir => normalized.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(seg) => normalized.push(seg),
        }
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_workspace_guard_blocks_traversal_and_symlink_escape() {
        let base = std::env::temp_dir().join(format!("gd-ws-{}", uuid::Uuid::new_v4()));
        let ws = base.join("project");
        let outside = base.join("outside.txt");
        fs::create_dir_all(&ws).expect("mkdir");
        fs::write(&outside, "secret").expect("write outside");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, ws.join("escape_link")).expect("symlink");

        let guard = WorkspaceGuard::new(ws.clone(), false);
        assert!(guard.resolve("../outside.txt").is_err());
        assert!(guard.resolve("../new_escape.txt").is_err());
        assert!(guard.resolve("a/../../new_escape.txt").is_err());
        #[cfg(unix)]
        assert!(guard.resolve("escape_link").is_err());
        assert!(guard.resolve("nested/new_file.rs").is_ok());

        let unrestricted = WorkspaceGuard::new(ws, true);
        assert!(unrestricted.resolve("../outside.txt").is_ok());
        let _ = fs::remove_dir_all(&base);
    }
}
