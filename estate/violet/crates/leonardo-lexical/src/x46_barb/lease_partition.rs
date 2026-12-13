//! Parametric `S1..S5` connected-component partitioner writing `train_lease_v1.json`
//! with pairwise stratum disjointness and `overlap_audit.all_zero == true`.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::x45_study::overlap_audit::norm_prose;

use super::harvest_audit::{ExperienceRecordV0, audit_experiences_zero_overlap, sha256_hex};
pub use super::lease_types::{
    LeaseComponent, LeasePartitionPolicy, LeaseStratum, StratumDisjointnessAudit,
    StratumPartitionSummary, TrainLeaseV1,
};

struct DisjointSet {
    parent: Vec<usize>,
}

impl DisjointSet {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

pub fn classify_record_stratum(
    rec: &ExperienceRecordV0,
    policy: &LeasePartitionPolicy,
) -> Result<LeaseStratum> {
    if rec.modality == "sansio_rust" || rec.modality == "exercism_rust" {
        return Ok(LeaseStratum::S5);
    }
    let arch = rec
        .metadata
        .get("archetype")
        .map(String::as_str)
        .unwrap_or("");
    let st = rec
        .metadata
        .get("stratum")
        .map(String::as_str)
        .unwrap_or("");
    if matches!(rec.verifier_label.as_str(), "abstain" | "contradiction")
        || matches!(
            arch,
            "integrity_untrusted_decoy"
                | "integrity_frame_collision"
                | "ambiguity_control"
                | "contradiction_control"
        )
        || matches!(st, "contradiction_negative" | "ambiguous_underspecified")
    {
        return Ok(LeaseStratum::S4);
    }
    policy
        .modality_stratum_map
        .get(&rec.modality)
        .copied()
        .with_context(|| format!("unmapped modality '{}' on {}", rec.modality, rec.record_id))
}

fn check_key_disjoint(
    seen: &mut BTreeMap<String, LeaseStratum>,
    key: &str,
    stratum: LeaseStratum,
    hits: &mut usize,
) {
    if let Some(&prev) = seen.get(key) {
        if prev != stratum {
            *hits += 1;
        }
    } else {
        seen.insert(key.to_string(), stratum);
    }
}

fn check_disjointness(
    components: &[LeaseComponent],
    rec_by_id: &BTreeMap<&str, &ExperienceRecordV0>,
) -> StratumDisjointnessAudit {
    let mut owners: [BTreeMap<String, LeaseStratum>; 6] = std::array::from_fn(|_| BTreeMap::new());
    let mut hits = [0usize; 6];
    for c in components {
        check_key_disjoint(&mut owners[0], &c.component_id, c.stratum, &mut hits[0]);
        for rid in &c.record_ids {
            check_key_disjoint(&mut owners[1], rid, c.stratum, &mut hits[1]);
            if let Some(r) = rec_by_id.get(rid.as_str()) {
                check_key_disjoint(&mut owners[2], &r.prompt_sha256, c.stratum, &mut hits[2]);
                for (slot, meta_k, normalize) in [
                    (3usize, "cluster_id", false),
                    (4, "task_id", false),
                    (5, "raw_rule_prose", true),
                ] {
                    if let Some(val) = r.metadata.get(meta_k).filter(|s| !s.is_empty()) {
                        let k = if normalize {
                            norm_prose(val)
                        } else {
                            val.clone()
                        };
                        check_key_disjoint(&mut owners[slot], &k, c.stratum, &mut hits[slot]);
                    }
                }
            }
        }
    }
    StratumDisjointnessAudit {
        cross_stratum_component_collisions: hits[0],
        cross_stratum_record_collisions: hits[1],
        cross_stratum_prompt_collisions: hits[2],
        cross_stratum_cluster_collisions: hits[3],
        cross_stratum_task_collisions: hits[4],
        cross_stratum_prose_collisions: hits[5],
        all_zero: hits.iter().sum::<usize>() == 0,
    }
}

pub fn partition_barb_train_lease(
    records: &[ExperienceRecordV0],
    source_jsonl_sha256: Option<String>,
    policy: &LeasePartitionPolicy,
) -> Result<TrainLeaseV1> {
    let overlap_audit = if policy.require_zero_eval_overlap {
        audit_experiences_zero_overlap(records)?
    } else {
        audit_experiences_zero_overlap(&[])?
    };
    if policy.require_zero_eval_overlap && !overlap_audit.all_zero {
        bail!("train lease overlap_audit.all_zero must be true");
    }

    let mut dsu = DisjointSet::new(records.len());
    let mut key_owner: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut rec_strata = Vec::with_capacity(records.len());
    for (idx, r) in records.iter().enumerate() {
        rec_strata.push(classify_record_stratum(r, policy)?);
        let mut keys = vec![("prompt".to_string(), r.prompt_sha256.clone())];
        for (k, norm) in [
            ("cluster_id", false),
            ("task_id", false),
            ("raw_rule_prose", true),
        ] {
            if let Some(v) = r.metadata.get(k).filter(|s| !s.is_empty()) {
                keys.push((k.into(), if norm { norm_prose(v) } else { v.clone() }));
            }
        }
        for mk in &policy.extra_group_meta_keys {
            if let Some(mv) = r.metadata.get(mk).filter(|s| !s.is_empty()) {
                keys.push((mk.clone(), mv.clone()));
            }
        }
        for k in keys {
            if let Some(&prev) = key_owner.get(&k) {
                dsu.union(idx, prev);
            } else {
                key_owner.insert(k, idx);
            }
        }
    }

    let mut grouped: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for idx in 0..records.len() {
        grouped.entry(dsu.find(idx)).or_default().push(idx);
    }

    let mut components = Vec::with_capacity(grouped.len());
    for (_, idxs) in grouped {
        let (mut s_set, mut pshas, mut studies, mut mods) = (
            BTreeSet::new(),
            BTreeSet::new(),
            BTreeSet::new(),
            BTreeSet::new(),
        );
        let mut rids = Vec::with_capacity(idxs.len());
        for &i in &idxs {
            s_set.insert(rec_strata[i]);
            rids.push(records[i].record_id.clone());
            pshas.insert(records[i].prompt_sha256.clone());
            studies.insert(records[i].study_origin.clone());
            mods.insert(records[i].modality.clone());
        }
        rids.sort();
        let stratum = policy
            .stratum_priority
            .iter()
            .copied()
            .find(|s| s_set.contains(s))
            .unwrap_or(LeaseStratum::S1);
        let component_id = format!("comp-{}", &sha256_hex(rids.join("|").as_bytes())[..16]);
        components.push(LeaseComponent {
            component_id,
            stratum,
            record_ids: rids,
            prompt_sha256s: pshas.into_iter().collect(),
            origin_studies: studies.into_iter().collect(),
            modalities: mods.into_iter().collect(),
        });
    }
    components.sort_by(|a, b| {
        a.stratum
            .cmp(&b.stratum)
            .then(a.component_id.cmp(&b.component_id))
    });

    let rec_by_id: BTreeMap<&str, &ExperienceRecordV0> =
        records.iter().map(|r| (r.record_id.as_str(), r)).collect();
    let disjointness_audit = check_disjointness(&components, &rec_by_id);
    if !disjointness_audit.all_zero {
        bail!("S1..S5 connected-component disjointness failure: {disjointness_audit:?}");
    }

    let mut strata: BTreeMap<String, StratumPartitionSummary> = LeaseStratum::ALL
        .into_iter()
        .map(|s| {
            let k = s.as_str();
            (
                k.to_string(),
                StratumPartitionSummary {
                    stratum: s,
                    component_count: 0,
                    record_count: 0,
                    phase1_weight: *policy.phase1_weights.get(k).unwrap_or(&0.0),
                    phase2_weight: *policy.phase2_weights.get(k).unwrap_or(&0.0),
                    studies: BTreeMap::new(),
                    modalities: BTreeMap::new(),
                },
            )
        })
        .collect();
    for c in &components {
        let entry = strata.get_mut(c.stratum.as_str()).expect("stratum S1..S5");
        entry.component_count += 1;
        entry.record_count += c.record_ids.len();
        for rid in &c.record_ids {
            if let Some(r) = rec_by_id.get(rid.as_str()) {
                *entry.studies.entry(r.study_origin.clone()).or_insert(0) += 1;
                *entry.modalities.entry(r.modality.clone()).or_insert(0) += 1;
            }
        }
    }
    if !policy.allow_empty_strata
        && strata
            .values()
            .any(|s| s.component_count == 0 || s.record_count == 0)
    {
        bail!("empty stratum in train lease partition");
    }

    Ok(TrainLeaseV1 {
        schema: "violet-barb-train-lease-v1".into(),
        source_jsonl_sha256,
        policy: policy.clone(),
        total_records: records.len(),
        total_components: components.len(),
        strata,
        disjointness_audit,
        overlap_audit,
        components,
    })
}

pub fn partition_barb_train_lease_jsonl(
    input_jsonl: &Path,
    out_path: &Path,
    policy: &LeasePartitionPolicy,
) -> Result<TrainLeaseV1> {
    let raw_bytes =
        fs::read(input_jsonl).with_context(|| format!("reading {}", input_jsonl.display()))?;
    let src_sha = sha256_hex(&raw_bytes);
    let reader = BufReader::new(File::open(input_jsonl)?);
    let mut records = Vec::new();
    for line in reader.lines() {
        let line = line?;
        if !line.trim().is_empty() {
            records.push(serde_json::from_str::<ExperienceRecordV0>(&line)?);
        }
    }
    let lease = partition_barb_train_lease(&records, Some(src_sha), policy)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(out_path, serde_json::to_vec_pretty(&lease)?)?;
    Ok(lease)
}
