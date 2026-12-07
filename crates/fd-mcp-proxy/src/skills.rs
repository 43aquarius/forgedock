use anyhow::{Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
    pub dir: String,
}

#[derive(Clone)]
pub struct SkillLoader {
    root: PathBuf,
}

impl SkillLoader {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn list(&self) -> Result<Vec<SkillSummary>> {
        let mut out = Vec::new();
        if !self.root.exists() {
            return Ok(out);
        }
        for entry in std::fs::read_dir(&self.root)? {
            let path = entry?.path();
            let skill_md = path.join("SKILL.md");
            if path.is_dir() && skill_md.is_file() {
                if let Ok(text) = std::fs::read_to_string(&skill_md) {
                    let (name, desc) = parse_frontmatter(&text, &path);
                    out.push(SkillSummary {
                        name,
                        description: desc,
                        dir: path.display().to_string(),
                    });
                }
            }
        }
        Ok(out)
    }

    pub fn load(&self, name: &str) -> Result<String> {
        let dir = self.root.join(name);
        let skill_md = dir.join("SKILL.md");
        let content = std::fs::read_to_string(&skill_md)
            .with_context(|| format!("Skill '{}' not found at {}", name, skill_md.display()))?;

        let mut scripts = Vec::new();
        let scripts_dir = dir.join("scripts");
        if scripts_dir.is_dir() {
            for e in std::fs::read_dir(scripts_dir)? {
                scripts.push(e?.path().display().to_string());
            }
        }

        if scripts.is_empty() {
            Ok(content)
        } else {
            Ok(format!("{}\n\n---\nAvailable scripts:\n{}", content, scripts.join("\n")))
        }
    }
}

fn parse_frontmatter(text: &str, dir: &Path) -> (String, String) {
    let fallback_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unnamed")
        .to_string();
    let mut name = fallback_name;
    let mut desc = String::new();

    if let Some(rest) = text.strip_prefix("---") {
        if let Some((yaml, _)) = rest.split_once("---") {
            for line in yaml.lines() {
                if let Some(v) = line.strip_prefix("name:") {
                    name = v.trim().trim_matches('"').to_string();
                } else if let Some(v) = line.strip_prefix("description:") {
                    desc = v.trim().trim_matches('"').to_string();
                }
            }
        }
    }
    (name, desc)
}
