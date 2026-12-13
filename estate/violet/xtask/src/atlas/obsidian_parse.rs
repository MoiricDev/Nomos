//! Markdown frontmatter, tag, wikilink, study-ref, and excerpt parsing for Obsidian notes.

use std::collections::{BTreeMap, BTreeSet};

use super::obsidian::{ObsidianNote, WikiLinkRef};

pub(crate) fn parse_note(rel_posix: &str, raw: &str) -> ObsidianNote {
    let (frontmatter, fm_tags, body) = split_frontmatter(raw);
    let stem = rel_posix
        .rsplit('/')
        .next()
        .unwrap_or(rel_posix)
        .strip_suffix(".md")
        .unwrap_or(rel_posix)
        .to_string();
    let folder = classify_folder(rel_posix);
    let title = frontmatter
        .get("title")
        .cloned()
        .filter(|s| !s.is_empty())
        .or_else(|| extract_first_heading(body))
        .unwrap_or_else(|| stem.clone());

    let mut tag_set: BTreeSet<String> = fm_tags.into_iter().collect();
    for tag in extract_inline_tags(body) {
        tag_set.insert(tag);
    }
    let wikilinks = extract_wikilinks(body);
    let study_refs = extract_study_refs(rel_posix, body);
    let excerpt = build_excerpt(body, 220);

    ObsidianNote {
        path: rel_posix.to_string(),
        stem,
        folder,
        title,
        tags: tag_set.into_iter().collect(),
        frontmatter,
        wikilinks,
        backlinks: Vec::new(),
        study_refs,
        excerpt,
        body: body.to_string(),
    }
}

fn classify_folder(rel_posix: &str) -> String {
    let parts: Vec<&str> = rel_posix.split('/').collect();
    match parts.as_slice() {
        [_file] => "Root".to_string(),
        ["Sources", "Labs", lab, ..] => format!("Sources/{lab}"),
        [top, ..] => (*top).to_string(),
        [] => "Root".to_string(),
    }
}

fn split_frontmatter(raw: &str) -> (BTreeMap<String, String>, Vec<String>, &str) {
    let mut fm = BTreeMap::new();
    let mut tags = Vec::new();
    let Some(rest) = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")) else {
        return (fm, tags, raw);
    };
    let mut end_idx = None;
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            end_idx = Some(offset + line.len());
            break;
        }
        offset += line.len();
    }
    let Some(end) = end_idx else {
        return (fm, tags, raw);
    };
    let header = &rest[..offset];
    let body = &rest[end..];
    let mut in_tags_list = false;
    for line in header.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if in_tags_list && let Some(item) = trimmed.strip_prefix("- ") {
            let clean = item
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .trim_start_matches('#');
            if !clean.is_empty() {
                tags.push(clean.to_string());
            }
            continue;
        }
        in_tags_list = false;
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_string();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
            if key == "tags" {
                if val.is_empty() {
                    in_tags_list = true;
                } else {
                    for part in val.trim_matches(|c| c == '[' || c == ']').split(',') {
                        let clean = part
                            .trim()
                            .trim_matches('"')
                            .trim_matches('\'')
                            .trim_start_matches('#');
                        if !clean.is_empty() {
                            tags.push(clean.to_string());
                        }
                    }
                }
            } else if !val.is_empty() {
                fm.insert(key, val);
            }
        }
    }
    (fm, tags, body)
}

fn extract_first_heading(body: &str) -> Option<String> {
    for line in body.lines() {
        if let Some(h) = line.trim().strip_prefix("# ") {
            let clean = h.trim();
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        }
    }
    None
}

fn extract_inline_tags(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_code = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric()
                        || matches!(bytes[end], b'-' | b'_' | b'/'))
                {
                    end += 1;
                }
                if end > start && bytes[start].is_ascii_alphabetic() {
                    out.push(line[start..end].to_string());
                }
                i = end;
            } else {
                i += 1;
            }
        }
    }
    out
}

pub(crate) fn extract_wikilinks(body: &str) -> Vec<WikiLinkRef> {
    let masked = super::obsidian_mask::mask_code_and_math(body);
    let mut out = Vec::new();
    let mut rest = masked.as_str();
    while let Some(open) = rest.find("[[") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("]]") else {
            break;
        };
        let inner = &after[..close];
        if !inner.is_empty() && !inner.contains('\n') && !inner.contains("[[") {
            let (target_part, alias_part) = match inner.split_once('|') {
                Some((t, a)) => (t.trim(), a.trim()),
                None => (inner.trim(), ""),
            };
            let (raw_target, heading) = match target_part.split_once('#') {
                Some((t, h)) => (t.trim(), Some(h.trim().to_string())),
                None => (target_part, None),
            };
            if !raw_target.is_empty() {
                let alias = if alias_part.is_empty() {
                    raw_target.rsplit('/').next().unwrap_or(raw_target).to_string()
                } else {
                    alias_part.to_string()
                };
                out.push(WikiLinkRef {
                    raw_target: raw_target.to_string(),
                    alias,
                    heading,
                    resolved_path: None,
                });
            }
        }
        rest = &after[close + 2..];
    }
    out
}

fn extract_study_refs(rel_posix: &str, body: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    for text in [rel_posix, body] {
        let bytes = text.as_bytes();
        let mut i = 0usize;
        while i + 3 < bytes.len() {
            let boundary_before =
                i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if boundary_before
                && bytes[i] == b'X'
                && bytes[i + 1] == b'-'
                && bytes[i + 2].is_ascii_digit()
                && bytes[i + 3].is_ascii_digit()
            {
                let boundary_after =
                    i + 4 == bytes.len() || !bytes[i + 4].is_ascii_alphanumeric();
                if boundary_after {
                    set.insert(text[i..i + 4].to_string());
                }
            }
            i += 1;
        }
    }
    set.into_iter().collect()
}

fn build_excerpt(body: &str, max_chars: usize) -> String {
    let mut buf = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("```")
            || trimmed.starts_with('|')
            || trimmed == "---"
        {
            continue;
        }
        if !buf.is_empty() {
            buf.push(' ');
        }
        buf.push_str(trimmed);
        if buf.chars().count() >= max_chars {
            break;
        }
    }
    let clipped: String = buf.chars().take(max_chars).collect();
    if buf.chars().count() > max_chars {
        format!("{clipped}...")
    } else {
        clipped
    }
}
