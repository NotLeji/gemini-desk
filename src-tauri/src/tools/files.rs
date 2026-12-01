use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use ignore::WalkBuilder;
use regex::Regex;
use serde::Serialize;
use similar::TextDiff;

use crate::error::AppError;
use crate::tools::guard::WorkspaceGuard;

const MAX_READ_LINES: usize = 800;
const MAX_READ_BYTES: usize = 46 * 1024;
const MAX_LIST_ENTRIES: usize = 500;
const MAX_SEARCH_MATCHES: usize = 200;

#[derive(Debug, Clone, Serialize)]
pub struct ReadFileResult {
    pub path: String,
    pub total_lines: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub truncated: bool,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WriteFileResult {
    pub path: String,
    pub bytes_written: usize,
    pub unified_diff: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EditFileResult {
    pub path: String,
    pub unified_diff: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirEntryItem {
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListDirResult {
    pub path: String,
    pub entries: Vec<DirEntryItem>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchMatch {
    pub path: String,
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchTextResult {
    pub matches: Vec<SearchMatch>,
    pub truncated: bool,
}

pub fn read_file_tool(
    guard: &WorkspaceGuard,
    raw_path: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> Result<ReadFileResult, AppError> {
    let resolved = guard.resolve(raw_path)?;
    let raw = fs::read_to_string(&resolved)?;
    let lines: Vec<&str> = raw.lines().collect();
    let total_lines = lines.len();

    let start = start_line.unwrap_or(1).max(1);
    let requested_end = end_line.unwrap_or(total_lines).min(total_lines);
    let capped_end = requested_end.min(start.saturating_add(MAX_READ_LINES).saturating_sub(1));

    let mut out = String::new();
    let mut actual_end = start.saturating_sub(1);
    let mut truncated = capped_end < requested_end;

    if start <= total_lines && start <= capped_end {
        for (idx, line) in lines[start - 1..capped_end].iter().enumerate() {
            let line_no = start + idx;
            let formatted = format!("{line_no}: {line}\n");
            if out.len() + formatted.len() > MAX_READ_BYTES && !out.is_empty() {
                truncated = true;
                break;
            }
            out.push_str(&formatted);
            actual_end = line_no;
        }
    }

    Ok(ReadFileResult {
        path: display_rel(guard.root(), &resolved),
        total_lines,
        start_line: if total_lines == 0 { 0 } else { start },
        end_line: actual_end,
        truncated,
        content: out,
    })
}

pub fn write_file_tool(
    guard: &WorkspaceGuard,
    raw_path: &str,
    content: &str,
    overwrite: bool,
    append: bool,
) -> Result<WriteFileResult, AppError> {
    if overwrite && append {
        return Err(AppError::InvalidInput(
            "cannot combine overwrite=true and append=true".into(),
        ));
    }
    let resolved = guard.resolve(raw_path)?;
    if !overwrite && !append && resolved.exists() {
        return Err(AppError::InvalidInput(
            "file already exists; set overwrite=true or append=true".into(),
        ));
    }
    if let Some(parent) = resolved.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let prev = if resolved.exists() {
        fs::read_to_string(&resolved).unwrap_or_default()
    } else {
        String::new()
    };

    let next_content = if append {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&resolved)?;
        file.write_all(content.as_bytes())?;
        format!("{prev}{content}")
    } else {
        fs::write(&resolved, content)?;
        content.to_string()
    };

    let label = display_rel(guard.root(), &resolved);
    let unified_diff = build_unified_diff(&label, &prev, &next_content);
    Ok(WriteFileResult {
        path: label,
        bytes_written: content.len(),
        unified_diff,
    })
}

pub fn edit_file_tool(
    guard: &WorkspaceGuard,
    raw_path: &str,
    target: &str,
    replacement: &str,
) -> Result<EditFileResult, AppError> {
    if target.is_empty() {
        return Err(AppError::InvalidInput("target cannot be empty".into()));
    }
    let resolved = guard.resolve(raw_path)?;
    let raw = fs::read_to_string(&resolved)?;
    let uses_crlf = raw.contains("\r\n");

    let norm_old = raw.replace("\r\n", "\n");
    let norm_target = target.replace("\r\n", "\n");
    let norm_replacement = replacement.replace("\r\n", "\n");

    let count = norm_old.matches(&norm_target).count();
    if count == 0 {
        return Err(AppError::InvalidInput(
            "target text not found in file".into(),
        ));
    }
    if count > 1 {
        return Err(AppError::InvalidInput(format!(
            "target matched {count} times; provide more surrounding lines"
        )));
    }

    let norm_new = norm_old.replacen(&norm_target, &norm_replacement, 1);
    let final_disk = if uses_crlf {
        norm_new.replace('\n', "\r\n")
    } else {
        norm_new.clone()
    };
    fs::write(&resolved, final_disk)?;

    let label = display_rel(guard.root(), &resolved);
    let unified_diff = build_unified_diff(&label, &norm_old, &norm_new);
    Ok(EditFileResult {
        path: label,
        unified_diff,
    })
}

pub fn list_dir_tool(
    guard: &WorkspaceGuard,
    raw_path: Option<&str>,
) -> Result<ListDirResult, AppError> {
    let target = raw_path.unwrap_or(".");
    let resolved = guard.resolve(target)?;
    if !resolved.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "not a directory: {}",
            resolved.display()
        )));
    }

    let mut entries = Vec::new();
    let mut truncated = false;
    let walker = WalkBuilder::new(&resolved)
        .max_depth(Some(1))
        .hidden(false)
        .build();

    for dent in walker.flatten() {
        if dent.path() == resolved {
            continue;
        }
        if entries.len() >= MAX_LIST_ENTRIES {
            truncated = true;
            break;
        }
        let meta = dent.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size_bytes = meta.as_ref().map_or(0, |m| m.len());
        let name = dent.file_name().to_string_lossy().into_owned();
        entries.push(DirEntryItem {
            name,
            is_dir,
            size_bytes,
        });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));

    Ok(ListDirResult {
        path: display_rel(guard.root(), &resolved),
        entries,
        truncated,
    })
}

pub fn search_text_tool(
    guard: &WorkspaceGuard,
    pattern: &str,
    raw_path: Option<&str>,
    is_regex: bool,
) -> Result<SearchTextResult, AppError> {
    if pattern.is_empty() {
        return Err(AppError::InvalidInput("pattern cannot be empty".into()));
    }
    let re = if is_regex {
        Regex::new(pattern).map_err(|err| AppError::InvalidInput(format!("bad regex: {err}")))?
    } else {
        Regex::new(&regex::escape(pattern))
            .map_err(|err| AppError::InvalidInput(format!("bad pattern: {err}")))?
    };

    let root = guard.resolve(raw_path.unwrap_or("."))?;
    let mut matches = Vec::new();
    let mut truncated = false;

    let walker = WalkBuilder::new(&root)
        .hidden(false)
        .filter_entry(|e| e.file_name() != ".git")
        .build();
    for dent in walker.flatten() {
        if !dent.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let Ok(content) = fs::read_to_string(dent.path()) else {
            continue;
        };
        let rel = display_rel(guard.root(), dent.path());
        for (idx, line) in content.lines().enumerate() {
            if re.is_match(line) {
                if matches.len() >= MAX_SEARCH_MATCHES {
                    truncated = true;
                    break;
                }
                matches.push(SearchMatch {
                    path: rel.clone(),
                    line: idx + 1,
                    text: line.chars().take(240).collect(),
                });
            }
        }
        if truncated {
            break;
        }
    }

    Ok(SearchTextResult { matches, truncated })
}

fn build_unified_diff(label: &str, old: &str, new: &str) -> String {
    let old_norm = old.replace("\r\n", "\n");
    let new_norm = new.replace("\r\n", "\n");
    TextDiff::from_lines(&old_norm, &new_norm)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{label}"), &format!("b/{label}"))
        .to_string()
}

fn display_rel(root: &Path, target: &Path) -> String {
    let canon_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    target
        .strip_prefix(&canon_root)
        .or_else(|_| target.strip_prefix(root))
        .map(|p| {
            let s = p.display().to_string();
            if s.is_empty() {
                ".".to_string()
            } else {
                s
            }
        })
        .unwrap_or_else(|_| target.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_edit_file_returns_unified_diff() {
        let ws = std::env::temp_dir().join(format!("gd-edit-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&ws).expect("mkdir");
        let file = ws.join("hello.rs");
        fs::write(&file, "fn main() {\n    println!(\"old\");\n}\n").expect("write");
        let guard = WorkspaceGuard::new(ws.clone(), false);
        let res = edit_file_tool(&guard, "hello.rs", "old", "new").expect("edit");
        assert!(res.unified_diff.contains("-    println!(\"old\");"));
        assert!(res.unified_diff.contains("+    println!(\"new\");"));
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn test_search_text_respects_gitignore() {
        let ws = std::env::temp_dir().join(format!("gd-search-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(ws.join(".git")).expect("mkdir .git");
        fs::write(ws.join(".gitignore"), "ignored.txt\n").expect("gitignore");
        fs::write(ws.join("kept.txt"), "needle_here\n").expect("kept");
        fs::write(ws.join("ignored.txt"), "needle_here\n").expect("ignored");

        let guard = WorkspaceGuard::new(ws.clone(), false);
        let res = search_text_tool(&guard, "needle_here", None, false).expect("search");
        assert_eq!(res.matches.len(), 1);
        assert_eq!(res.matches[0].path, "kept.txt");
        let _ = fs::remove_dir_all(&ws);
    }
}
