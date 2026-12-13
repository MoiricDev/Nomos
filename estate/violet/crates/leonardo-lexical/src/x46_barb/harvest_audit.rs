//! Study X-46/X-47 cryptographic & n-gram zero-overlap custody audit for
//! `/data/violet/barb-experiences-v0/` (`Split::Train`-only enforcement).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::benchmark::{Split, generate_split};
use crate::x44_screen::generate_x44_screen_roots;
use crate::x44_study::worlds::{X44World, generate_calib32_worlds, generate_confirm256_worlds};
use crate::x45_study::overlap_audit::norm_prose;
use crate::x45_study::sansio_swe::{SansIoTask, holdout_sansio_tasks};
use crate::x45_study::worlds_x45::generate_train_holdout128_worlds;

use super::sansio_bench48::{sansio_bench48_tasks, word_5grams};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExperienceRecordV0 {
    pub record_id: String,
    pub study_origin: String,
    pub modality: String,
    pub split: String,
    pub prompt_sha256: String,
    pub input_text: String,
    pub positive_transition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative_transition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative_kind: Option<String>,
    pub verifier_label: String,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BarbOverlapAudit {
    pub total_records: usize,
    pub unique_prompt_hashes: usize,
    pub unique_record_hashes: usize,
    pub overlap_dev_id: usize,
    pub overlap_dev_prose: usize,
    pub overlap_confirm_id: usize,
    pub overlap_confirm_prose: usize,
    pub overlap_x44_screen_id: usize,
    pub overlap_x44_screen_prose: usize,
    pub overlap_train_holdout128_id: usize,
    pub overlap_train_holdout128_prose: usize,
    pub overlap_calib32_id: usize,
    pub overlap_calib32_prose: usize,
    pub overlap_confirm256_id: usize,
    pub overlap_confirm256_prose: usize,
    pub overlap_sansio_holdout_id: usize,
    pub overlap_sansio_holdout_prose: usize,
    pub overlap_sansio_holdout_5gram: usize,
    pub overlap_sansio_bench48_id: usize,
    pub overlap_sansio_bench48_prose: usize,
    pub overlap_sansio_bench48_5gram: usize,
    pub overlap_excluded_split_tag: usize,
    pub sample_collisions: Vec<String>,
    pub all_zero: bool,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

struct IdProseSet {
    ids: BTreeSet<String>,
    proses: BTreeSet<String>,
    hashes: BTreeSet<String>,
}

impl IdProseSet {
    fn from_legacy(splits: &[Split]) -> Self {
        let (mut ids, mut proses, mut hashes) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for &sp in splits {
            for c in generate_split(sp) {
                ids.insert(c.cluster_id);
                let np = norm_prose(&c.source_prose);
                hashes.insert(sha256_hex(np.as_bytes()));
                proses.insert(np);
            }
        }
        Self { ids, proses, hashes }
    }

    fn from_worlds(worlds: Vec<X44World>) -> Self {
        let (mut ids, mut proses, mut hashes) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for w in worlds {
            ids.insert(w.cluster_id);
            for raw in [&w.rule_prose, &w.pre_corr_prose] {
                let np = norm_prose(raw);
                hashes.insert(sha256_hex(np.as_bytes()));
                proses.insert(np);
            }
        }
        Self { ids, proses, hashes }
    }

    fn from_screen() -> Self {
        let (mut ids, mut proses, mut hashes) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for r in generate_x44_screen_roots() {
            ids.insert(r.cluster_id);
            for raw in [&r.canonical_prose, &r.alpha_prose] {
                let np = norm_prose(raw);
                hashes.insert(sha256_hex(np.as_bytes()));
                proses.insert(np);
            }
        }
        Self { ids, proses, hashes }
    }

    fn check(&self, cand_ids: &[&str], cand_np: &str, cand_hash: &str) -> (bool, bool) {
        let id_hit = cand_ids.iter().any(|id| self.ids.contains(*id));
        let pr_hit = self.proses.contains(cand_np) || self.hashes.contains(cand_hash);
        (id_hit, pr_hit)
    }
}

struct SansIoExclSet {
    ids: BTreeSet<String>,
    mechs: BTreeSet<String>,
    proses: BTreeSet<String>,
    hashes: BTreeSet<String>,
    five_grams: BTreeSet<String>,
}

impl SansIoExclSet {
    fn from_tasks(tasks: Vec<&'static SansIoTask>) -> Self {
        let mut s = Self {
            ids: BTreeSet::new(),
            mechs: BTreeSet::new(),
            proses: BTreeSet::new(),
            hashes: BTreeSet::new(),
            five_grams: BTreeSet::new(),
        };
        for t in tasks {
            s.ids.insert(t.task_id.to_string());
            s.ids.insert(t.struct_name.to_string());
            s.mechs.insert(t.mechanism.to_string());
            let np = norm_prose(t.user_prompt);
            s.hashes.insert(sha256_hex(np.as_bytes()));
            s.proses.insert(np);
            s.five_grams.extend(word_5grams(t.user_prompt));
        }
        s
    }

    fn check(
        &self,
        cand_ids: &[&str],
        cand_np: &str,
        cand_hash: &str,
        grams: &BTreeSet<String>,
        check_mech: bool,
    ) -> (bool, bool, bool) {
        let id_hit = cand_ids
            .iter()
            .any(|id| self.ids.contains(*id) || (check_mech && self.mechs.contains(*id)));
        let pr_hit = self.proses.contains(cand_np) || self.hashes.contains(cand_hash);
        let g_hit = grams.iter().any(|g| self.five_grams.contains(g));
        (id_hit, pr_hit, g_hit)
    }
}

pub(super) fn holdout_sansio_5grams() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for t in holdout_sansio_tasks().into_iter().chain(sansio_bench48_tasks()) {
        out.extend(word_5grams(t.user_prompt));
    }
    out
}

pub fn audit_experiences_zero_overlap(records: &[ExperienceRecordV0]) -> Result<BarbOverlapAudit> {
    let dev = IdProseSet::from_legacy(&[Split::Dev, Split::X41Dev]);
    let conf = IdProseSet::from_legacy(&[Split::Confirm, Split::X41Confirm]);
    let scr = IdProseSet::from_screen();
    let th128 = IdProseSet::from_worlds(generate_train_holdout128_worlds());
    let cal32 = IdProseSet::from_worlds(generate_calib32_worlds());
    let c256 = IdProseSet::from_worlds(generate_confirm256_worlds());
    let sio_ho = SansIoExclSet::from_tasks(holdout_sansio_tasks());
    let sio_b48 = SansIoExclSet::from_tasks(sansio_bench48_tasks());

    let mut prompt_hashes = BTreeSet::new();
    let mut record_hashes = BTreeSet::new();
    let mut a = BarbOverlapAudit {
        total_records: records.len(),
        unique_prompt_hashes: 0,
        unique_record_hashes: 0,
        overlap_dev_id: 0,
        overlap_dev_prose: 0,
        overlap_confirm_id: 0,
        overlap_confirm_prose: 0,
        overlap_x44_screen_id: 0,
        overlap_x44_screen_prose: 0,
        overlap_train_holdout128_id: 0,
        overlap_train_holdout128_prose: 0,
        overlap_calib32_id: 0,
        overlap_calib32_prose: 0,
        overlap_confirm256_id: 0,
        overlap_confirm256_prose: 0,
        overlap_sansio_holdout_id: 0,
        overlap_sansio_holdout_prose: 0,
        overlap_sansio_holdout_5gram: 0,
        overlap_sansio_bench48_id: 0,
        overlap_sansio_bench48_prose: 0,
        overlap_sansio_bench48_5gram: 0,
        overlap_excluded_split_tag: 0,
        sample_collisions: Vec::new(),
        all_zero: false,
    };

    for r in records {
        if r.split != "train" {
            a.overlap_excluded_split_tag += 1;
        }
        prompt_hashes.insert(r.prompt_sha256.clone());
        let rec_key = format!(
            "{}|{}|{}|{}",
            r.modality,
            r.prompt_sha256,
            r.positive_transition,
            r.negative_transition.as_deref().unwrap_or("")
        );
        record_hashes.insert(sha256_hex(rec_key.as_bytes()));

        let cid = r.metadata.get("cluster_id").map(String::as_str).unwrap_or("");
        let tid = r.metadata.get("task_id").map(String::as_str).unwrap_or("");
        let mech = r.metadata.get("mechanism").map(String::as_str).unwrap_or("");
        let raw_prose = r
            .metadata
            .get("raw_rule_prose")
            .map(String::as_str)
            .unwrap_or(&r.input_text);
        let np = norm_prose(raw_prose);
        let nh = sha256_hex(np.as_bytes());
        let cand_ids = [r.record_id.as_str(), cid, tid, mech];

        let (di, dp) = dev.check(&cand_ids, &np, &nh);
        a.overlap_dev_id += usize::from(di);
        a.overlap_dev_prose += usize::from(dp);
        let (ci, cp) = conf.check(&cand_ids, &np, &nh);
        a.overlap_confirm_id += usize::from(ci);
        a.overlap_confirm_prose += usize::from(cp);
        let (si, sp) = scr.check(&cand_ids, &np, &nh);
        a.overlap_x44_screen_id += usize::from(si);
        a.overlap_x44_screen_prose += usize::from(sp);
        let (ti, tp) = th128.check(&cand_ids, &np, &nh);
        a.overlap_train_holdout128_id += usize::from(ti);
        a.overlap_train_holdout128_prose += usize::from(tp);
        let (ki, kp) = cal32.check(&cand_ids, &np, &nh);
        a.overlap_calib32_id += usize::from(ki);
        a.overlap_calib32_prose += usize::from(kp);
        let (wi, wp) = c256.check(&cand_ids, &np, &nh);
        a.overlap_confirm256_id += usize::from(wi);
        a.overlap_confirm256_prose += usize::from(wp);

        if r.modality.contains("sansio") || r.modality.contains("rust") {
            let grams = word_5grams(raw_prose);
            let (hi, hp, hg) = sio_ho.check(&cand_ids, &np, &nh, &grams, false);
            if hi {
                a.sample_collisions.push(format!(
                    "ho_id:{}:{}:tid={tid}:mech={mech}",
                    r.study_origin, r.record_id
                ));
            }
            if hg {
                a.sample_collisions.push(format!(
                    "ho_5g:{}:{}:tid={tid}:mech={mech}",
                    r.study_origin, r.record_id
                ));
            }
            a.overlap_sansio_holdout_id += usize::from(hi);
            a.overlap_sansio_holdout_prose += usize::from(hp);
            a.overlap_sansio_holdout_5gram += usize::from(hg);
            let (bi, bp, bg) = sio_b48.check(&cand_ids, &np, &nh, &grams, true);
            if bi || bg {
                a.sample_collisions.push(format!(
                    "b48:{}:{}:tid={tid}:mech={mech}",
                    r.study_origin, r.record_id
                ));
            }
            a.overlap_sansio_bench48_id += usize::from(bi);
            a.overlap_sansio_bench48_prose += usize::from(bp);
            a.overlap_sansio_bench48_5gram += usize::from(bg);
        }
    }

    a.unique_prompt_hashes = prompt_hashes.len();
    a.unique_record_hashes = record_hashes.len();
    let total_ov = a.overlap_dev_id
        + a.overlap_dev_prose
        + a.overlap_confirm_id
        + a.overlap_confirm_prose
        + a.overlap_x44_screen_id
        + a.overlap_x44_screen_prose
        + a.overlap_train_holdout128_id
        + a.overlap_train_holdout128_prose
        + a.overlap_calib32_id
        + a.overlap_calib32_prose
        + a.overlap_confirm256_id
        + a.overlap_confirm256_prose
        + a.overlap_sansio_holdout_id
        + a.overlap_sansio_holdout_prose
        + a.overlap_sansio_holdout_5gram
        + a.overlap_sansio_bench48_id
        + a.overlap_sansio_bench48_prose
        + a.overlap_sansio_bench48_5gram
        + a.overlap_excluded_split_tag;
    a.all_zero = total_ov == 0;
    if !a.all_zero {
        bail!("B.A.R.B. train experience custody overlap failure: {a:?}");
    }
    Ok(a)
}
