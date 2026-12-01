use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::AppError;

const MAX_DOC_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct SkillEntry {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceContext {
    pub workspace: PathBuf,
    pub agents_md: Option<String>,
    pub gemini_md: Option<String>,
    pub skills: Vec<SkillEntry>,
}

pub fn discover_workspace_context(workspace: &Path) -> WorkspaceContext {
    let agents_md = read_capped_doc(&workspace.join("AGENTS.md"));
    let gemini_md = read_capped_doc(&workspace.join("GEMINI.md"));

    let mut roots = vec![workspace.join(".agents/skills")];
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".agents/skills"));
        roots.push(home.join(".gemini/config/skills"));
    }

    let skills = scan_skill_roots(&roots);
    WorkspaceContext {
        workspace: workspace.to_path_buf(),
        agents_md,
        gemini_md,
        skills,
    }
}

pub fn read_skill_by_name(workspace: &Path, skill_name: &str) -> Result<String, AppError> {
    let target = skill_name.trim();
    if target.is_empty() {
        return Err(AppError::InvalidInput("skill_name cannot be empty".into()));
    }
    let ctx = discover_workspace_context(workspace);
    let entry = ctx
        .skills
        .into_iter()
        .find(|s| s.name == target)
        .ok_or_else(|| AppError::InvalidInput(format!("unknown skill: {target}")))?;
    Ok(fs::read_to_string(&entry.path)?)
}

fn scan_skill_roots(roots: &[PathBuf]) -> Vec<SkillEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        let mut subdirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        subdirs.sort();

        for dir in subdirs {
            let skill_md = dir.join("SKILL.md");
            if !skill_md.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&skill_md) else {
                continue;
            };
            let fallback_name = dir
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (name, description) = parse_skill_frontmatter(&raw, &fallback_name);
            if name.is_empty() || !seen.insert(name.clone()) {
                continue;
            }
            out.push(SkillEntry {
                name,
                description,
                path: skill_md,
            });
        }
    }
    out
}

fn parse_skill_frontmatter(raw: &str, fallback_name: &str) -> (String, String) {
    let mut name = fallback_name.to_string();
    let mut description = String::new();

    let mut lines = raw.lines();
    if lines.next().map(str::trim) == Some("---") {
        for line in lines {
            let trimmed = line.trim();
            if trimmed == "---" {
                break;
            }
            if let Some(val) = trimmed.strip_prefix("name:") {
                let cleaned = val.trim().trim_matches('"').trim_matches('\'');
                if !cleaned.is_empty() {
                    name = cleaned.to_string();
                }
            } else if let Some(val) = trimmed.strip_prefix("description:") {
                let cleaned = val.trim().trim_matches('"').trim_matches('\'');
                if !cleaned.is_empty() && cleaned != ">" && cleaned != "|" {
                    description = cleaned.to_string();
                }
            }
        }
    }

    if description.is_empty() {
        description = raw
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && *l != "---" && !l.starts_with('#'))
            .unwrap_or("Local skill")
            .chars()
            .take(160)
            .collect();
    }

    (name, description)
}

fn read_capped_doc(path: &Path) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    if raw.len() <= MAX_DOC_BYTES {
        return Some(raw);
    }
    let mut end = MAX_DOC_BYTES.min(raw.len());
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    Some(format!("{}\n... [truncated]", &raw[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_discover_workspace_context_reads_agents_and_skills() {
        let ws = std::env::temp_dir().join(format!("gd-skills-{}", uuid::Uuid::new_v4()));
        let skill_dir = ws.join(".agents/skills/demo-skill");
        fs::create_dir_all(&skill_dir).expect("mkdir");
        fs::write(ws.join("AGENTS.md"), "# Repo Rules\nUse tests.").expect("agents");
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: demo-skill\ndescription: Helps test discovery\n---\n# Demo",
        )
        .expect("skill");

        let ctx = discover_workspace_context(&ws);
        assert!(ctx
            .agents_md
            .as_deref()
            .is_some_and(|s| s.contains("Use tests.")));
        assert!(ctx
            .skills
            .iter()
            .any(|s| s.name == "demo-skill" && s.description == "Helps test discovery"));

        let loaded = read_skill_by_name(&ws, "demo-skill").expect("read skill");
        assert!(loaded.contains("# Demo"));
        let _ = fs::remove_dir_all(&ws);
    }
}
