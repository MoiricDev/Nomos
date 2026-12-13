//! Public 5-view prompt exporter (`export-x44-screen`) gated by `100%` `typed_obs` sanity.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::benchmark::{PublicPromptCase, Split, system_prompt, user_prompt};
use crate::cir::{SpecFrameDescriptor, cir_json_schema};

use super::bitemporal::build_root_bitemporal;
use super::frames::{
    cir_json_schema_for_descriptor, panel_strict_descriptor, symbol_binding_table,
    system_prompt_for_descriptor,
};
use super::raw_index::retrieve_raw_evidence_packet;
use super::roots::{X44Root, generate_x44_screen_roots};
use super::sanity::run_x44_sanity;
use super::{X44Panel, X44PromptView};

/// Exact wire format compatible with `leonardo_flywheel::runner_assets::ExportedPromptsDoc`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44ExportedPromptsDoc {
    pub schema: String,
    pub split: Split,
    pub view: String,
    pub count: usize,
    pub system_prompt: String,
    pub cir_json_schema: Value,
    pub cases: Vec<X44ExportedCase>,
}

/// Strictly public case payload (flattened `PublicPromptCase` + `user_prompt`; zero gold keys).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44ExportedCase {
    #[serde(flatten)]
    pub public: PublicPromptCase,
    pub user_prompt: String,
}

/// Export manifest recording SHA-256 digests of the sanity receipt and all 5 prompt views.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44ExportManifest {
    pub schema: String,
    pub sanity_receipt_sha256: String,
    pub legacy_frame_digest: String,
    pub panel_a_frame_digest: String,
    pub panel_b_frame_digest: String,
    pub prompts_paths: BTreeMap<String, String>,
    pub prompts_sha256: BTreeMap<String, String>,
    pub prompts_counts: BTreeMap<String, usize>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn write_json_with_sha<T: Serialize>(path: &Path, val: &T) -> Result<String> {
    let raw = (serde_json::to_string_pretty(val)? + "\n").into_bytes();
    let digest = sha256_hex(&raw);
    fs::write(path, &raw).with_context(|| format!("write {}", path.display()))?;
    Ok(digest)
}

fn build_canonical_doc(roots: &[X44Root]) -> X44ExportedPromptsDoc {
    let cases = roots
        .iter()
        .map(|r| {
            let public = r.to_canonical_public();
            let up = user_prompt(&public);
            X44ExportedCase { public, user_prompt: up }
        })
        .collect::<Vec<_>>();
    X44ExportedPromptsDoc {
        schema: "violet-x44-screen-prompts-v1".into(),
        split: Split::Train,
        view: X44PromptView::Canonical.as_str().into(),
        count: cases.len(),
        system_prompt: system_prompt().into(),
        cir_json_schema: cir_json_schema(),
        cases,
    }
}

fn build_alpha_direct_doc(roots: &[X44Root], panel: X44Panel) -> X44ExportedPromptsDoc {
    let desc = panel_strict_descriptor(panel);
    let view = match panel {
        X44Panel::PanelA => X44PromptView::AlphaDirectPanelA,
        X44Panel::PanelB => X44PromptView::AlphaDirectPanelB,
    };
    let cases = roots
        .iter()
        .filter(|r| r.panel == panel)
        .map(|r| {
            let public = r.to_alpha_public();
            let up = user_prompt(&public);
            X44ExportedCase { public, user_prompt: up }
        })
        .collect::<Vec<_>>();
    X44ExportedPromptsDoc {
        schema: "violet-x44-screen-prompts-v1".into(),
        split: Split::Train,
        view: view.as_str().into(),
        count: cases.len(),
        system_prompt: system_prompt_for_descriptor(&desc),
        cir_json_schema: cir_json_schema_for_descriptor(&desc),
        cases,
    }
}

fn build_alpha_bound_doc(roots: &[X44Root]) -> X44ExportedPromptsDoc {
    let cases = roots
        .iter()
        .map(|r| {
            let public = r.to_canonical_public();
            let table = symbol_binding_table(r.panel);
            let up = format!(
                "{table}\nDomain: {}\nDomain Rule ({}): {}\nBound Canonical Rule (legacy_access_v1): {}\nRespond with the exact CirProposal JSON:",
                public.domain_context,
                r.panel.frame_id(),
                r.alpha_prose,
                public.source_prose
            );
            X44ExportedCase { public, user_prompt: up }
        })
        .collect::<Vec<_>>();
    X44ExportedPromptsDoc {
        schema: "violet-x44-screen-prompts-v1".into(),
        split: Split::Train,
        view: X44PromptView::AlphaBound.as_str().into(),
        count: cases.len(),
        system_prompt: system_prompt().into(),
        cir_json_schema: cir_json_schema(),
        cases,
    }
}

fn build_raw_doc(roots: &[X44Root]) -> Result<X44ExportedPromptsDoc> {
    let mut cases = Vec::with_capacity(roots.len());
    for r in roots {
        let public = r.to_canonical_public();
        let spec = build_root_bitemporal(r);
        let (packet, _) = retrieve_raw_evidence_packet(r, &spec)?;
        let up = format!("{packet}\n\n{}", user_prompt(&public));
        cases.push(X44ExportedCase { public, user_prompt: up });
    }
    Ok(X44ExportedPromptsDoc {
        schema: "violet-x44-screen-prompts-v1".into(),
        split: Split::Train,
        view: X44PromptView::Raw.as_str().into(),
        count: cases.len(),
        system_prompt: system_prompt().into(),
        cir_json_schema: cir_json_schema(),
        cases,
    })
}

/// Run the binding `100%` `typed_obs` sanity gate, abort if `< 100%`, and export all 5 strictly
/// public single-schema prompt JSON files + `sanity_receipt.json` + `manifest.json`.
pub fn export_x44_screen(out_dir: &Path) -> Result<X44ExportManifest> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let roots = generate_x44_screen_roots();
    let sanity = run_x44_sanity(&roots)?;

    let sanity_path = out_dir.join("sanity_receipt.json");
    let sanity_sha = write_json_with_sha(&sanity_path, &sanity)?;
    if !sanity.passed || (sanity.sanity_rate - 1.0).abs() > 1e-12 {
        bail!(
            "X-44-Screen typed_obs sanity gate FAILED ({:.2}%): {:?}",
            sanity.sanity_rate * 100.0,
            sanity.failures
        );
    }

    let docs = [
        (X44PromptView::Canonical, build_canonical_doc(&roots)),
        (X44PromptView::AlphaDirectPanelA, build_alpha_direct_doc(&roots, X44Panel::PanelA)),
        (X44PromptView::AlphaDirectPanelB, build_alpha_direct_doc(&roots, X44Panel::PanelB)),
        (X44PromptView::AlphaBound, build_alpha_bound_doc(&roots)),
        (X44PromptView::Raw, build_raw_doc(&roots)?),
    ];

    let mut prompts_paths = BTreeMap::new();
    let mut prompts_sha256 = BTreeMap::new();
    let mut prompts_counts = BTreeMap::new();
    for (view, doc) in &docs {
        let p = out_dir.join(view.prompt_filename());
        let sha = write_json_with_sha(&p, doc)?;
        prompts_paths.insert(view.as_str().into(), p.display().to_string());
        prompts_sha256.insert(view.as_str().into(), sha);
        prompts_counts.insert(view.as_str().into(), doc.count);
    }

    let manifest = X44ExportManifest {
        schema: "violet-x44-screen-export-manifest-v1".into(),
        sanity_receipt_sha256: sanity_sha,
        legacy_frame_digest: SpecFrameDescriptor::legacy_access_v1().digest_hex(),
        panel_a_frame_digest: panel_strict_descriptor(X44Panel::PanelA).digest_hex(),
        panel_b_frame_digest: panel_strict_descriptor(X44Panel::PanelB).digest_hex(),
        prompts_paths,
        prompts_sha256,
        prompts_counts,
    };
    let manifest_path = out_dir.join("manifest.json");
    let _ = write_json_with_sha(&manifest_path, &manifest)?;
    Ok(manifest)
}
