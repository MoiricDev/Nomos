//! Pure-Rust Hugging Face Hub puller (`hf-hub = 1.0.0`, rustls) for base Qwen2 weights
//! (single-file or multi-shard `model.safetensors.index.json`) and private `train_flywheel_v2.json`.
//! Strictly reads `HF_TOKEN_PATH` / `HF_TOKEN` without ever logging or echoing token contents.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use hf_hub::{HFClient, HFClientSync};
use serde::Deserialize;

use crate::data::sha256_file;

pub const AUX_FILES: &[&str] = &[
    "config.json",
    "generation_config.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "vocab.json",
    "merges.txt",
    "special_tokens_map.json",
];

#[derive(Debug, Clone)]
pub struct BaseModelAssets {
    pub config_path: PathBuf,
    pub tokenizer_path: PathBuf,
    pub aux_files: Vec<(String, PathBuf)>,
    pub safetensor_paths: Vec<PathBuf>,
    pub resolved_revision: Option<String>,
}

#[derive(Deserialize)]
struct SafetensorsIndex {
    weight_map: BTreeMap<String, String>,
}

fn validate_rel_path(raw: &str, label: &str) -> Result<()> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') {
        bail!("invalid {label} path `{raw}`");
    }
    let mut count = 0usize;
    for c in Path::new(raw).components() {
        match c {
            Component::Normal(_) => count += 1,
            _ => bail!("invalid {label} path `{raw}`: relative normal path components only"),
        }
    }
    if count == 0 {
        bail!("empty {label} path");
    }
    Ok(())
}

fn extract_snapshot_commit(path: &Path) -> Option<String> {
    let mut comps = path.components();
    while let Some(c) = comps.next() {
        if let Component::Normal(s) = c
            && s == "snapshots"
            && let Some(Component::Normal(next)) = comps.next()
            && let Some(cand) = next.to_str()
            && cand.len() == 40
            && cand.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(cand.to_string());
        }
    }
    None
}

pub fn resolve_hf_token() -> Option<String> {
    if std::env::var("HF_HUB_DISABLE_IMPLICIT_TOKEN")
        .map(|v| !v.trim().is_empty() && v.trim() != "0" && !v.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
    {
        return None;
    }
    if let Ok(tok_path) = std::env::var("HF_TOKEN_PATH") {
        let p = tok_path.trim();
        if !p.is_empty()
            && let Ok(contents) = fs::read_to_string(p)
        {
            let t = contents.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    if let Ok(tok) = std::env::var("HF_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Ok(hf_home) = std::env::var("HF_HOME") {
        let p = PathBuf::from(hf_home.trim()).join("token");
        if let Ok(contents) = fs::read_to_string(p) {
            let t = contents.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

fn build_client(cache_dir: &Path) -> Result<HFClientSync> {
    let hub_dir = if cache_dir.file_name().and_then(|s| s.to_str()) == Some("hub") {
        cache_dir.to_path_buf()
    } else {
        cache_dir.join("hub")
    };
    fs::create_dir_all(&hub_dir)?;
    let mut builder = HFClient::builder().cache_dir(&hub_dir);
    if let Some(tok) = resolve_hf_token() {
        builder = builder.token(tok);
    }
    HFClientSync::from_inner(builder.build()?).context("building HFClientSync")
}

pub fn load_local_base_model(dir: &Path) -> Result<BaseModelAssets> {
    let config_path = dir.join("config.json");
    let tokenizer_path = dir.join("tokenizer.json");
    if !config_path.is_file() || !tokenizer_path.is_file() {
        bail!("local base model dir {} missing config.json or tokenizer.json", dir.display());
    }
    let mut aux_files = Vec::new();
    for &name in AUX_FILES {
        let p = dir.join(name);
        if p.is_file() {
            aux_files.push((name.to_string(), p));
        }
    }
    let single = dir.join("model.safetensors");
    let safetensor_paths = if single.is_file() {
        vec![single]
    } else {
        let idx_path = dir.join("model.safetensors.index.json");
        let idx: SafetensorsIndex = serde_json::from_str(
            &fs::read_to_string(&idx_path)
                .with_context(|| format!("reading {}", idx_path.display()))?,
        )?;
        let shards: BTreeSet<String> = idx.weight_map.into_values().collect();
        let mut out = Vec::with_capacity(shards.len());
        for s in shards {
            validate_rel_path(&s, "shard")?;
            let p = dir.join(&s);
            if !p.is_file() {
                bail!("missing safetensors shard {}", p.display());
            }
            out.push(p);
        }
        out
    };
    Ok(BaseModelAssets {
        config_path,
        tokenizer_path,
        aux_files,
        safetensor_paths,
        resolved_revision: None,
    })
}

pub fn pull_base_model(repo_id: &str, revision: &str, cache_dir: &Path) -> Result<BaseModelAssets> {
    pull_base_model_subpath(repo_id, None, revision, cache_dir)
}

pub fn pull_base_model_subpath(
    repo_id: &str,
    subpath: Option<&str>,
    revision: &str,
    cache_dir: &Path,
) -> Result<BaseModelAssets> {
    let prefix = match subpath {
        Some(p) if !p.trim().is_empty() => {
            let trimmed = p.trim_matches('/');
            validate_rel_path(trimmed, "--base-subpath")?;
            format!("{trimmed}/")
        }
        _ => String::new(),
    };
    let (owner, name) = repo_id
        .split_once('/')
        .with_context(|| format!("invalid --base-repo `{repo_id}` (expected owner/name)"))?;
    let client = build_client(cache_dir)?;
    let repo = client.model(owner, name);

    let config_path = repo
        .download_file()
        .filename(format!("{prefix}config.json"))
        .revision(revision)
        .send()
        .with_context(|| format!("downloading {prefix}config.json from {repo_id}@{revision}"))?;
    let resolved_revision = extract_snapshot_commit(&config_path);
    let pinned_rev = resolved_revision.as_deref().unwrap_or(revision);

    let tokenizer_path = repo
        .download_file()
        .filename(format!("{prefix}tokenizer.json"))
        .revision(pinned_rev)
        .send()
        .with_context(|| format!("downloading {prefix}tokenizer.json from {repo_id}@{pinned_rev}"))?;

    let mut aux_files = vec![
        ("config.json".to_string(), config_path.clone()),
        ("tokenizer.json".to_string(), tokenizer_path.clone()),
    ];
    for &fname in AUX_FILES {
        if fname == "config.json" || fname == "tokenizer.json" {
            continue;
        }
        if let Ok(p) = repo
            .download_file()
            .filename(format!("{prefix}{fname}"))
            .revision(pinned_rev)
            .send()
        {
            aux_files.push((fname.to_string(), p));
        }
    }

    let safetensor_paths = match repo
        .download_file()
        .filename(format!("{prefix}model.safetensors"))
        .revision(pinned_rev)
        .send()
    {
        Ok(p) => vec![p],
        Err(_) => {
            let idx_path = repo
                .download_file()
                .filename(format!("{prefix}model.safetensors.index.json"))
                .revision(pinned_rev)
                .send()
                .with_context(|| {
                    format!("neither {prefix}model.safetensors nor index found in {repo_id}@{pinned_rev}")
                })?;
            let idx: SafetensorsIndex = serde_json::from_str(&fs::read_to_string(&idx_path)?)?;
            let shards: BTreeSet<String> = idx.weight_map.into_values().collect();
            let mut out = Vec::with_capacity(shards.len());
            for shard in shards {
                validate_rel_path(&shard, "shard")?;
                let sp = repo
                    .download_file()
                    .filename(format!("{prefix}{shard}"))
                    .revision(pinned_rev)
                    .send()
                    .with_context(|| format!("downloading shard {prefix}{shard} from {repo_id}"))?;
                out.push(sp);
            }
            out
        }
    };

    Ok(BaseModelAssets {
        config_path,
        tokenizer_path,
        aux_files,
        safetensor_paths,
        resolved_revision,
    })
}

pub fn pull_dataset_verified(
    repo_id: &str,
    dataset_file: &str,
    revision: &str,
    expected_sha256: Option<&str>,
    cache_dir: &Path,
) -> Result<(PathBuf, String)> {
    validate_rel_path(dataset_file, "--dataset-file")?;
    let (owner, name) = repo_id
        .split_once('/')
        .with_context(|| format!("invalid --dataset-repo `{repo_id}`"))?;
    let client = build_client(cache_dir)?;
    let repo = client.model(owner, name);
    let path = repo
        .download_file()
        .filename(dataset_file)
        .revision(revision)
        .send()
        .with_context(|| format!("downloading {dataset_file} from {repo_id}@{revision}"))?;
    let actual_sha = sha256_file(&path)?;
    if let Some(exp) = expected_sha256
        && actual_sha != exp
    {
        bail!("dataset SHA-256 mismatch: actual={actual_sha} != expected={exp}");
    }
    Ok((path, actual_sha))
}
