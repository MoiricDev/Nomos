//! Pure-Rust Obsidian Markdown vault scanner, wikilink resolver, and backlink graph.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::obsidian_parse::parse_note;

#[derive(Debug, Serialize)]
pub struct ObsidianVaultSnapshot {
    pub vault_path: String,
    pub note_count: usize,
    pub total_wikilinks: usize,
    pub resolved_wikilinks: usize,
    pub folders: Vec<FolderCount>,
    pub notes: Vec<ObsidianNote>,
}

#[derive(Debug, Serialize)]
pub struct FolderCount {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Serialize)]
pub struct WikiLinkRef {
    pub raw_target: String,
    pub alias: String,
    pub heading: Option<String>,
    pub resolved_path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ObsidianNote {
    pub path: String,
    pub stem: String,
    pub folder: String,
    pub title: String,
    pub tags: Vec<String>,
    pub frontmatter: BTreeMap<String, String>,
    pub wikilinks: Vec<WikiLinkRef>,
    pub backlinks: Vec<String>,
    pub study_refs: Vec<String>,
    pub excerpt: String,
    pub body: String,
}

pub fn load_obsidian_vault(vault_root: &Path) -> Result<ObsidianVaultSnapshot, String> {
    if !vault_root.is_dir() {
        return Ok(ObsidianVaultSnapshot {
            vault_path: vault_root.display().to_string(),
            note_count: 0,
            total_wikilinks: 0,
            resolved_wikilinks: 0,
            folders: Vec::new(),
            notes: Vec::new(),
        });
    }
    let mut md_paths = Vec::new();
    collect_markdown_files(vault_root, &mut md_paths)?;
    md_paths.sort();

    let mut notes = Vec::with_capacity(md_paths.len());
    let mut by_stem_path: BTreeMap<String, String> = BTreeMap::new();
    let mut by_basename: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut folder_counts: BTreeMap<String, usize> = BTreeMap::new();

    for abs_path in &md_paths {
        let rel = abs_path
            .strip_prefix(vault_root)
            .map_err(|e| e.to_string())?;
        let rel_posix = rel.to_string_lossy().replace('\\', "/");
        let raw = fs::read_to_string(abs_path)
            .map_err(|e| format!("read {}: {e}", abs_path.display()))?;
        let note = parse_note(&rel_posix, &raw);
        let stem_no_ext = rel_posix
            .strip_suffix(".md")
            .unwrap_or(&rel_posix)
            .to_lowercase();
        by_stem_path.insert(stem_no_ext, rel_posix.clone());
        by_basename
            .entry(note.stem.to_lowercase())
            .or_default()
            .push(rel_posix.clone());
        *folder_counts.entry(note.folder.clone()).or_default() += 1;
        notes.push(note);
    }

    let mut total_wikilinks = 0usize;
    let mut resolved_wikilinks = 0usize;
    let mut backlink_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for note in &mut notes {
        let src_path = note.path.clone();
        for link in &mut note.wikilinks {
            total_wikilinks += 1;
            let resolved = resolve_wikilink(&link.raw_target, &by_stem_path, &by_basename);
            if let Some(target_path) = resolved {
                resolved_wikilinks += 1;
                if target_path != src_path {
                    backlink_map
                        .entry(target_path.clone())
                        .or_default()
                        .insert(src_path.clone());
                }
                link.resolved_path = Some(target_path);
            }
        }
    }

    for note in &mut notes {
        if let Some(incoming) = backlink_map.get(&note.path) {
            note.backlinks = incoming.iter().cloned().collect();
        }
    }

    let folders = folder_counts
        .into_iter()
        .map(|(name, count)| FolderCount { name, count })
        .collect();

    Ok(ObsidianVaultSnapshot {
        vault_path: vault_root.display().to_string(),
        note_count: notes.len(),
        total_wikilinks,
        resolved_wikilinks,
        folders,
        notes,
    })
}

fn collect_markdown_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_markdown_files(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(path);
        }
    }
    Ok(())
}

fn resolve_wikilink(
    raw_target: &str,
    by_stem_path: &BTreeMap<String, String>,
    by_basename: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    let norm = raw_target
        .trim()
        .trim_start_matches("./")
        .trim_end_matches(".md")
        .replace('\\', "/")
        .to_lowercase();
    if let Some(hit) = by_stem_path.get(&norm) {
        return Some(hit.clone());
    }
    let base = norm.rsplit('/').next().unwrap_or(&norm);
    by_basename.get(base).and_then(|cands| {
        if cands.len() == 1 {
            Some(cands[0].clone())
        } else {
            cands
                .iter()
                .find(|p| p.to_lowercase().ends_with(&format!("/{norm}.md")))
                .cloned()
                .or_else(|| cands.first().cloned())
        }
    })
}
