//! Pure-Rust Violet + Obsidian Knowledge HTML Atlas generator and local HTTP server.

pub mod kb_data;
pub mod kb_types;
pub mod obsidian;
pub mod obsidian_mask;
pub mod obsidian_parse;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::boundaries;
use kb_data::load_kb;
use kb_types::{KbCounts, KbSnapshot};
use obsidian::{ObsidianVaultSnapshot, load_obsidian_vault};

const ATLAS_CSS: &str = include_str!("atlas.css");
const GRAPH_JS: &str = include_str!("graph.js");
const GRAPH3D_JS: &str = include_str!("graph3d.bundle.js");
const ATLAS_JS: &str = include_str!("atlas.js");

#[derive(Debug, Serialize)]
struct AtlasPayload<'a> {
    git_sha: &'a str,
    generated_at: &'a str,
    review_date: &'a str,
    counts: &'a KbCounts,
    frontier: &'a [kb_types::FrontierRow],
    study_plan: &'a [kb_types::StudyPlanRow],
    needs_review: &'a [kb_types::NeedsReviewRow],
    dead_ends: &'a [kb_types::DeadEndRow],
    analyses: &'a [kb_types::AnalysisRow],
    lineage: &'a [kb_types::LineageRow],
    support_groups: &'a [kb_types::SupportGroupRow],
    storage_bundles: &'a [kb_types::StorageBundleRow],
    records: &'a [kb_types::RecordSummaryRow],
    obsidian: &'a ObsidianVaultSnapshot,
}

pub fn run(
    db: &Path,
    vault: &Path,
    output: &Path,
    serve: bool,
    port: u16,
) -> Result<(), String> {
    let root = boundaries::repo_root()?;
    let db_path = if db.is_absolute() { db.to_path_buf() } else { root.join(db) };
    let vault_path = if vault.is_absolute() {
        vault.to_path_buf()
    } else {
        root.join(vault)
    };
    let out_path = if output.is_absolute() {
        output.to_path_buf()
    } else {
        root.join(output)
    };

    let kb = load_kb(&db_path)?;
    let obs = load_obsidian_vault(&vault_path)?;
    let git_sha = resolve_git_sha(&root);
    let generated_at = utc_now_iso8601();

    let html = render_atlas_html(&kb, &obs, &git_sha, &generated_at)?;
    atomic_write(&out_path, html.as_bytes())?;

    let mut hasher = Sha256::new();
    hasher.update(html.as_bytes());
    let digest = format!("{:x}", hasher.finalize());

    println!(
        "Built Violet + Obsidian Atlas -> {} ({} bytes, sha256={}, git_sha={}, live_records={}/{}, obsidian_notes={}, resolved_wikilinks={}/{})",
        out_path.display(),
        html.len(),
        digest,
        git_sha,
        kb.counts.live_records,
        kb.counts.total_records,
        obs.note_count,
        obs.resolved_wikilinks,
        obs.total_wikilinks,
    );

    if serve {
        serve_single_file(&out_path, port)?;
    }
    Ok(())
}

pub(crate) fn render_atlas_html(
    kb: &KbSnapshot,
    obs: &ObsidianVaultSnapshot,
    git_sha: &str,
    generated_at: &str,
) -> Result<String, String> {
    let payload = AtlasPayload {
        git_sha,
        generated_at,
        review_date: &kb.review_date,
        counts: &kb.counts,
        frontier: &kb.frontier,
        study_plan: &kb.study_plan,
        needs_review: &kb.needs_review,
        dead_ends: &kb.dead_ends,
        analyses: &kb.analyses,
        lineage: &kb.lineage,
        support_groups: &kb.support_groups,
        storage_bundles: &kb.storage_bundles,
        records: &kb.records,
        obsidian: obs,
    };
    let raw_json = serde_json::to_string(&payload).map_err(|e| format!("serialize atlas: {e}"))?;
    let safe_json = escape_json_for_script(&raw_json);
    let short_sha: String = git_sha.chars().take(12).collect();
    let esc_title = escape_html(&format!("Violet & Obsidian Knowledge Atlas — {short_sha}"));
    let esc_sha = escape_html(git_sha);
    let esc_rev = escape_html(if kb.review_date.is_empty() {
        "unknown"
    } else {
        &kb.review_date
    });
    let esc_gen = escape_html(generated_at);

    Ok(format!(
        "<!DOCTYPE html>\n\
<html lang=\"en\">\n\
<head>\n\
<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
<meta name=\"color-scheme\" content=\"light dark\">\n\
<script>try{{document.querySelector('meta[name=\"color-scheme\"]').content=localStorage.getItem('color-scheme')||'light';}}catch(_){{document.querySelector('meta[name=\"color-scheme\"]').content='light';}}</script>\n\
<title>{esc_title}</title>\n\
<style>\n{ATLAS_CSS}\n</style>\n\
</head>\n\
<body>\n\
<header>\n\
  <div class=\"title-row\">\n\
    <h1>Violet Epistemic &amp; Obsidian Knowledge Atlas</h1>\n\
    <div class=\"header-right\">\n\
      <div class=\"theme-switch\" role=\"group\" aria-label=\"Color theme\">\n\
        <button type=\"button\" class=\"theme-btn\" data-theme=\"light\">Warm Paper</button>\n\
        <button type=\"button\" class=\"theme-btn\" data-theme=\"dark\">Soft Dark</button>\n\
        <button type=\"button\" class=\"theme-btn\" data-theme=\"system\">System</button>\n\
      </div>\n\
      <div class=\"meta-line\" data-git-sha=\"{esc_sha}\" data-review-date=\"{esc_rev}\" data-generated-at=\"{esc_gen}\">\n\
        git_sha={esc_sha} | review_date={esc_rev} | generated_at={esc_gen}\n\
      </div>\n\
    </div>\n\
  </div>\n\
  <div class=\"kpis\" id=\"kpi-grid\"></div>\n\
</header>\n\
<nav class=\"controls\">\n\
  <div class=\"controls-row\">\n\
    <input type=\"search\" id=\"atlas-search\" aria-label=\"Filter Atlas entries\" placeholder=\"Filter studies, Obsidian notes, wikilinks, tags, dead ends, lineage...\">\n\
    <label class=\"toggle\"><input type=\"checkbox\" id=\"toggle-superseded\"> Include superseded / collapsed</label>\n\
  </div>\n\
  <div class=\"tabs\" id=\"tab-bar\" role=\"tablist\" focusgroup=\"tablist nomemory\" aria-label=\"Knowledge Atlas views\"></div>\n\
</nav>\n\
<main id=\"atlas-main\"></main>\n\
<script id=\"atlas-data\" type=\"application/json\">{safe_json}</script>\n\
<script>\n{GRAPH_JS}\n</script>\n\
<script>\n{GRAPH3D_JS}\n</script>\n\
<script>\n{ATLAS_JS}\n</script>\n\
</body>\n\
</html>\n"
    ))
}

fn serve_single_file(html_path: &Path, port: u16) -> Result<(), String> {
    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).map_err(|e| format!("bind {addr}: {e}"))?;
    println!("Serving Violet + Obsidian Atlas at http://{addr}/index.html (Ctrl-C to stop)");
    for stream in listener.incoming() {
        let Ok(mut conn) = stream else { continue };
        let mut req_buf = [0u8; 2048];
        let Ok(n) = conn.read(&mut req_buf) else { continue };
        let req_line = String::from_utf8_lossy(&req_buf[..n]);
        let path = req_line
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/");
        let clean_path = path.split('?').next().unwrap_or("/");
        if matches!(clean_path, "/" | "/index.html") {
            match fs::read(html_path) {
                Ok(body) => {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
                         Cache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = conn.write_all(head.as_bytes());
                    let _ = conn.write_all(&body);
                }
                Err(e) => {
                    let msg = format!("500 read error: {e}\n");
                    let head = format!(
                        "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n",
                        msg.len()
                    );
                    let _ = conn.write_all(head.as_bytes());
                    let _ = conn.write_all(msg.as_bytes());
                }
            }
        } else {
            let body = b"404 Not Found\n";
            let head = format!(
                "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = conn.write_all(head.as_bytes());
            let _ = conn.write_all(body);
        }
    }
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("create_dir_all {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("html.tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename to {}: {e}", path.display()))
}

fn resolve_git_sha(root: &Path) -> String {
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

pub(crate) fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

pub(crate) fn escape_json_for_script(raw: &str) -> String {
    raw.replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn utc_now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_obsidian_frontmatter_wikilinks_and_study_refs() {
        let raw = "---\ntitle: Leonardo Notes\ntags: [neuro-symbolic, rust]\n---\n\
                   # Ignored Heading\nSee [[Projects/Metron|Metron]] and [[Notes/Lab Map#Top]] \
                   for X-37 and X-38 results #flywheel.\n";
        let note = obsidian_parse::parse_note("Notes/Leonardo.md", raw);
        assert_eq!(note.title, "Leonardo Notes");
        assert_eq!(note.folder, "Notes");
        assert_eq!(note.tags, vec!["flywheel", "neuro-symbolic", "rust"]);
        assert_eq!(note.wikilinks.len(), 2);
        assert_eq!(note.wikilinks[0].raw_target, "Projects/Metron");
        assert_eq!(note.wikilinks[0].alias, "Metron");
        assert_eq!(note.wikilinks[1].heading.as_deref(), Some("Top"));
        assert_eq!(note.study_refs, vec!["X-37", "X-38"]);
    }

    #[test]
    fn escapes_script_breakout_payloads_safely() {
        let payload = "{\"note\":\"</script><img onerror=alert(1)>\"}";
        let safe = escape_json_for_script(payload);
        assert!(!safe.contains("</script>"));
        assert!(!safe.contains('<'));
        assert!(!safe.contains('>'));
        let html = escape_html("<script>\"x\"</script>");
        assert_eq!(html, "&lt;script&gt;&quot;x&quot;&lt;/script&gt;");
    }
}
