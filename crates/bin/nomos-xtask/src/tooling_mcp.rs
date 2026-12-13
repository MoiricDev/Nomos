//! Deterministic Rust & Nix grounding lookups and stdio Model Context Protocol
//! (MCP) server (`cargo xtask lookup` and `cargo xtask mcp`).
//!
//! Resolves crate versions and public item signatures directly from the locked
//! `Cargo.lock` dependency graph (`cargo metadata --locked`), queries compiler
//! and `rust-analyzer` diagnostics, and introspects `nixos-26.11` module options
//! and `nixpkgs` attributes directly against the workspace's pinned `flake.lock`.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::capabilities::REGISTRY_PATH;

/// Resolves a crate's pinned version and public Rust item signatures from `cargo metadata --locked`.
pub fn lookup_crate_api(
    root: &Path,
    crate_query: &str,
    symbol_filter: Option<&str>,
) -> Result<Value, String> {
    let manifest = root.join("Cargo.toml");
    let out = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--manifest-path",
        ])
        .arg(&manifest)
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let meta: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let norm = crate_query.replace('-', "_");
    let packages = meta["packages"]
        .as_array()
        .ok_or_else(|| "cargo metadata missing packages".to_owned())?;

    let pkg = packages
        .iter()
        .find(|p| {
            p["name"]
                .as_str()
                .is_some_and(|n| n == crate_query || n.replace('-', "_") == norm)
        })
        .ok_or_else(|| format!("crate `{crate_query}` not found in locked dependency graph"))?;

    let pkg_manifest = PathBuf::from(pkg["manifest_path"].as_str().unwrap_or(""));
    let src_dir = pkg_manifest
        .parent()
        .map(|p| p.join("src"))
        .unwrap_or_default();

    let mut items = Vec::new();
    if src_dir.is_dir() {
        collect_pub_items(&src_dir, &src_dir, symbol_filter, &mut items, 120)?;
    }

    let features: Vec<String> = pkg["features"]
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();

    Ok(json!({
        "name": pkg["name"],
        "version": pkg["version"],
        "edition": pkg["edition"],
        "rust_version": pkg["rust_version"],
        "manifest_path": pkg["manifest_path"],
        "declared_features": features,
        "public_items": items,
    }))
}

/// Searches workspace Rust public symbols and cross-references `capabilities.toml`.
pub fn lookup_workspace_symbol(root: &Path, query: &str) -> Result<Value, String> {
    let crates_dir = root.join("crates");
    let mut items = Vec::new();
    if crates_dir.is_dir() {
        collect_pub_items(&crates_dir, root, Some(query), &mut items, 80)?;
    }

    let mut matching_capabilities = Vec::new();
    let cap_path = root.join(REGISTRY_PATH);
    if cap_path.is_file()
        && let Ok(raw) = std::fs::read_to_string(&cap_path)
        && let Ok(val) = toml::from_str::<toml::Value>(&raw)
        && let Some(caps) = val.get("capabilities").and_then(toml::Value::as_table)
    {
        let q_low = query.to_ascii_lowercase();
        for (name, entry) in caps {
            let owner = entry
                .get("owner")
                .and_then(toml::Value::as_str)
                .unwrap_or("");
            if name.to_ascii_lowercase().contains(&q_low)
                || owner.to_ascii_lowercase().contains(&q_low)
            {
                matching_capabilities.push(json!({
                    "capability": name,
                    "owner": owner,
                    "layer": entry.get("layer").and_then(toml::Value::as_str),
                    "status": entry.get("status").and_then(toml::Value::as_str),
                }));
            }
        }
    }

    let ra_version = Command::new("rust-analyzer")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());

    Ok(json!({
        "query": query,
        "rust_analyzer": ra_version,
        "capability_owners": matching_capabilities,
        "matches": items,
    }))
}

/// Runs `cargo check --locked --message-format=short` for deterministic diagnostics.
pub fn lookup_diagnostics(root: &Path, package: Option<&str>) -> Result<Value, String> {
    let manifest = root.join("Cargo.toml");
    let mut cmd = Command::new("cargo");
    cmd.args([
        "check",
        "--locked",
        "--message-format=short",
        "--manifest-path",
    ])
    .arg(&manifest);
    match package {
        Some(pkg) => {
            cmd.args(["-p", pkg, "--all-targets"]);
        }
        None => {
            cmd.arg("--workspace");
        }
    }
    if let Ok(td) = std::env::var("CARGO_TARGET_DIR") {
        cmd.env("CARGO_TARGET_DIR", td);
    }
    let out = cmd.output().map_err(|e| format!("cargo check: {e}"))?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let diagnostics: Vec<&str> = combined
        .lines()
        .filter(|l| l.contains(": error") || l.contains(": warning"))
        .take(80)
        .collect();
    Ok(json!({
        "ok": out.status.success(),
        "package": package.unwrap_or("workspace"),
        "diagnostics": diagnostics,
    }))
}

/// Evaluates a NixOS 26.11 option schema against the workspace's pinned `flake.lock`.
pub fn lookup_nixos_option(root: &Path, option_path: &str) -> Result<Value, String> {
    validate_attr_path(option_path)?;
    let installable = format!(
        "path:{}#nixosConfigurations.demo-hub.options.{option_path}",
        root.display()
    );
    let apply = format!(
        "node: if (node._type or \"\") == \"option\" then {{ \
           kind = \"option\"; \
           option = {option_path:?}; \
           type = node.type.description or \"unknown\"; \
           description = node.description or \"\"; \
         }} else {{ \
           kind = \"namespace\"; \
           option = {option_path:?}; \
           children = builtins.attrNames node; \
         }}"
    );
    run_nix_eval_installable(&installable, &apply)
}

/// Evaluates a `nixpkgs` package attribute against the workspace's pinned `flake.lock`.
pub fn lookup_nixpkgs_pkg(root: &Path, attr_path: &str) -> Result<Value, String> {
    validate_attr_path(attr_path)?;
    let installable = format!(
        "path:{}#nixosConfigurations.demo-hub.pkgs.{attr_path}",
        root.display()
    );
    let apply = format!(
        "p: {{ \
           attr = {attr_path:?}; \
           pname = p.pname or (p.name or \"unknown\"); \
           version = p.version or \"unknown\"; \
           description = p.meta.description or \"\"; \
           broken = p.meta.broken or false; \
         }}"
    );
    run_nix_eval_installable(&installable, &apply)
}

fn validate_attr_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(format!("invalid attribute path `{path}`"));
    }
    Ok(())
}

fn run_nix_eval_installable(installable: &str, apply_fn: &str) -> Result<Value, String> {
    let out = Command::new("nix")
        .args([
            "--extra-experimental-features",
            "nix-command flakes",
            "eval",
            "--json",
            installable,
            "--apply",
            apply_fn,
        ])
        .output()
        .map_err(|e| format!("nix eval: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "nix eval failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

fn collect_pub_items(
    dir: &Path,
    rel_base: &Path,
    filter: Option<&str>,
    out: &mut Vec<Value>,
    cap: usize,
) -> Result<(), String> {
    if out.len() >= cap {
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .collect();
    entries.sort();

    let needle = filter.map(str::to_ascii_lowercase);
    for path in entries {
        if out.len() >= cap {
            break;
        }
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|n| n == "target" || n == "tests")
            {
                continue;
            }
            collect_pub_items(&path, rel_base, filter, out, cap)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(rel_base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let mut doc_line = String::new();
            for (idx, line) in text.lines().enumerate() {
                let trimmed = line.trim();
                if let Some(d) = trimmed.strip_prefix("///") {
                    if doc_line.is_empty() {
                        doc_line = d.trim().to_owned();
                    }
                    continue;
                }
                let is_pub = [
                    "pub fn ",
                    "pub const fn ",
                    "pub async fn ",
                    "pub struct ",
                    "pub enum ",
                    "pub trait ",
                    "pub type ",
                    "pub const ",
                    "pub mod ",
                ]
                .iter()
                .any(|p| trimmed.starts_with(p));
                if is_pub {
                    let sig = trimmed
                        .split('{')
                        .next()
                        .unwrap_or(trimmed)
                        .trim_end_matches(';')
                        .trim();
                    let matches_filter = needle.as_ref().is_none_or(|q| {
                        sig.to_ascii_lowercase().contains(q)
                            || doc_line.to_ascii_lowercase().contains(q)
                    });
                    if matches_filter {
                        out.push(json!({
                            "file": rel,
                            "line": idx + 1,
                            "signature": sig,
                            "doc": doc_line,
                        }));
                        if out.len() >= cap {
                            break;
                        }
                    }
                }
                if !trimmed.starts_with("#[") {
                    doc_line.clear();
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Stdio JSON-RPC 2.0 MCP Server
// ---------------------------------------------------------------------------

/// Serves the MCP JSON-RPC 2.0 protocol over `reader` and `writer`.
pub fn serve_mcp_loop<R: BufRead, W: Write>(
    default_root: &Path,
    mut reader: R,
    mut writer: W,
) -> Result<(), String> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let (framed, payload) = if let Some(len_str) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            let byte_len: usize = len_str
                .trim()
                .parse()
                .map_err(|e| format!("invalid Content-Length: {e}"))?;
            loop {
                let mut hdr = String::new();
                reader.read_line(&mut hdr).map_err(|e| e.to_string())?;
                if hdr.trim().is_empty() {
                    break;
                }
            }
            let mut buf = vec![0u8; byte_len];
            reader.read_exact(&mut buf).map_err(|e| e.to_string())?;
            (true, String::from_utf8(buf).map_err(|e| e.to_string())?)
        } else {
            (false, trimmed.to_owned())
        };

        let req: Value = match serde_json::from_str(&payload) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(resp) = handle_mcp_request(default_root, &req) {
            let encoded = serde_json::to_string(&resp).map_err(|e| e.to_string())?;
            if framed {
                write!(
                    writer,
                    "Content-Length: {}\r\n\r\n{}",
                    encoded.len(),
                    encoded
                )
                .map_err(|e| e.to_string())?;
            } else {
                writeln!(writer, "{encoded}").map_err(|e| e.to_string())?;
            }
            writer.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn handle_mcp_request(default_root: &Path, req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(Value::as_str)?;
    let id = req.get("id").cloned();
    // Notifications carry no `id` and expect no response.
    id.as_ref()?;
    let id = id.unwrap_or(Value::Null);
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    let result = match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-03-26");
            Ok(json!({
                "protocolVersion": client_ver,
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "nomos-rust-nix-mcp",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": mcp_tool_schemas() })),
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let ws_root = args
                .get("workspace_root")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .unwrap_or_else(|| default_root.to_path_buf());
            let outcome = match tool_name {
                "rust_crate_api" => {
                    let krate = args.get("crate_name").and_then(Value::as_str).unwrap_or("");
                    let filter = args.get("filter").and_then(Value::as_str);
                    lookup_crate_api(&ws_root, krate, filter)
                }
                "rust_workspace_symbol" => {
                    let q = args.get("query").and_then(Value::as_str).unwrap_or("");
                    lookup_workspace_symbol(&ws_root, q)
                }
                "rust_diagnostics" => {
                    let pkg = args.get("package").and_then(Value::as_str);
                    lookup_diagnostics(&ws_root, pkg)
                }
                "nixos_option_schema" => {
                    let opt = args
                        .get("option_path")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    lookup_nixos_option(&ws_root, opt)
                }
                "nixpkgs_package_info" => {
                    let attr = args.get("attr_path").and_then(Value::as_str).unwrap_or("");
                    lookup_nixpkgs_pkg(&ws_root, attr)
                }
                other => Err(format!("unknown tool `{other}`")),
            };
            match outcome {
                Ok(val) => Ok(json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&val).unwrap_or_default()
                    }],
                    "isError": false
                })),
                Err(err) => Ok(json!({
                    "content": [{ "type": "text", "text": err }],
                    "isError": true
                })),
            }
        }
        other => Err(format!("unsupported method `{other}`")),
    };

    match result {
        Ok(res) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": res })),
        Err(msg) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": msg }
        })),
    }
}

fn mcp_tool_schemas() -> Value {
    json!([
        {
            "name": "rust_crate_api",
            "description": "Inspect the exact locked Cargo.lock version, features, and public Rust item signatures of any workspace or external crate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "crate_name": { "type": "string", "description": "Crate name (for example rusqlite, reqwest, nomos-core)." },
                    "filter": { "type": "string", "description": "Optional case-insensitive symbol substring filter." },
                    "workspace_root": { "type": "string", "description": "Optional absolute path to Cargo workspace root." }
                },
                "required": ["crate_name"]
            }
        },
        {
            "name": "rust_workspace_symbol",
            "description": "Search public Rust items across the workspace alongside capabilities.toml single-owner registrations and rust-analyzer status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Symbol or capability substring to locate." },
                    "workspace_root": { "type": "string", "description": "Optional absolute path to workspace root." }
                },
                "required": ["query"]
            }
        },
        {
            "name": "rust_diagnostics",
            "description": "Run locked cargo check diagnostics on a package or the full workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "package": { "type": "string", "description": "Optional workspace package name." },
                    "workspace_root": { "type": "string", "description": "Optional absolute path to workspace root." }
                }
            }
        },
        {
            "name": "nixos_option_schema",
            "description": "Query live NixOS 26.11 module option types, descriptions, or child option names against the workspace's pinned flake.lock.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "option_path": { "type": "string", "description": "Dot-separated NixOS option path (for example services.userborn or services.nomos.mesh)." },
                    "workspace_root": { "type": "string", "description": "Optional absolute path to flake root." }
                },
                "required": ["option_path"]
            }
        },
        {
            "name": "nixpkgs_package_info",
            "description": "Inspect pname, version, and broken status of a nixpkgs attribute in the workspace's pinned flake.lock.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "attr_path": { "type": "string", "description": "Nixpkgs attribute path (for example nixd or rust-analyzer)." },
                    "workspace_root": { "type": "string", "description": "Optional absolute path to flake root." }
                },
                "required": ["attr_path"]
            }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn mcp_stdio_roundtrips_initialize_list_and_symbol_call() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let input = "\
{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n\
{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\
{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n\
{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"rust_workspace_symbol\",\"arguments\":{\"query\":\"ClockStamp\"}}}\n";
        let mut out = Vec::new();
        serve_mcp_loop(&root, Cursor::new(input.as_bytes()), &mut out).expect("mcp loop");
        let text = String::from_utf8(out).expect("utf8");
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).expect("json line"))
            .collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0]["result"]["serverInfo"]["name"],
            "nomos-rust-nix-mcp"
        );
        assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 5);
        assert_eq!(lines[2]["result"]["isError"], false);
        let payload = lines[2]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(payload.contains("ClockStamp"));
    }
}
