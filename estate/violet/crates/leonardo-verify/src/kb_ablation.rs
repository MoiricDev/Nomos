//! Exact arbitrary-depth hypergraph truth maintenance and counterfactual premise ablation for Violet KB.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SupportGroupSpec {
    pub group_id: String,
    pub record_id: String,
    pub rationale: String,
    pub premises: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EdgeSpec {
    pub edge_id: String,
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum FoundationKind {
    ExplicitEmptyGroup,
    ImplicitZeroGroup,
    CuratedDerivedUnsupported,
    DerivedSupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SupportGroupStatus {
    pub group_id: String,
    pub record_id: String,
    pub rationale: String,
    pub premises: Vec<String>,
    pub surviving: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewCandidate {
    pub record_id: String,
    pub kind: String,
    pub support_status: String,
    pub surviving_groups: i64,
    pub total_groups: i64,
    pub collapsed_groups: i64,
    pub is_live: bool,
    pub detail: String,
}

pub struct ReviewInputs<'a> {
    pub record_kinds: &'a BTreeMap<String, String>,
    pub revoked: &'a BTreeSet<String>,
    pub groups: &'a [SupportGroupSpec],
    pub collapsed: &'a BTreeSet<String>,
    pub stale_analyses: &'a BTreeSet<String>,
    pub active_contradictions: &'a BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PremiseSetAblation {
    pub newly_collapsed_non_edge: Vec<String>,
    pub newly_collapsed_edges: Vec<String>,
    pub lost_decisions: Vec<String>,
    pub hedged_survivors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PremiseAblationRow {
    pub premise_id: String,
    pub kind: String,
    pub newly_collapsed_non_edge: usize,
    pub newly_collapsed_edges: usize,
    pub affected_records: Vec<String>,
    pub lost_decisions: Vec<String>,
    pub hedged_survivors: Vec<String>,
}

/// Classify whether `record_id` acts as an explicit `[[]]` foundation, compatibility zero-group root,
/// unsupported derived record (`[]`), or derived record backed by nonempty support groups.
pub fn classify_foundation(
    record_id: &str,
    groups: &[SupportGroupSpec],
    curated_derived: &BTreeSet<String>,
) -> FoundationKind {
    let owned: Vec<&SupportGroupSpec> = groups.iter().filter(|g| g.record_id == record_id).collect();
    if owned.is_empty() {
        return if curated_derived.contains(record_id) {
            FoundationKind::CuratedDerivedUnsupported
        } else {
            FoundationKind::ImplicitZeroGroup
        };
    }
    if owned.iter().any(|g| g.premises.is_empty()) {
        FoundationKind::ExplicitEmptyGroup
    } else {
        FoundationKind::DerivedSupported
    }
}

/// Compute exact arbitrary-depth Knaster-Tarski withdrawal closure `NOT L(v)` where:
/// `L(v) = (v not in R) AND (forall e in E(v): L(e)) AND (exists G in H(v): forall p in G: L(p))`.
pub fn compute_kb_closure(
    revoked: &BTreeSet<String>,
    groups: &[SupportGroupSpec],
    edges: &[EdgeSpec],
    curated_derived: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut by_record: BTreeMap<&str, Vec<&SupportGroupSpec>> = BTreeMap::new();
    for g in groups {
        by_record.entry(g.record_id.as_str()).or_default().push(g);
    }
    let mut collapsed = revoked.clone();
    for rec in curated_derived {
        if !by_record.contains_key(rec.as_str()) {
            collapsed.insert(rec.clone());
        }
    }
    loop {
        let mut changed = false;
        for (&rec_id, rec_groups) in &by_record {
            if collapsed.contains(rec_id) {
                continue;
            }
            if rec_groups.iter().all(|g| g.premises.iter().any(|p| collapsed.contains(p))) {
                collapsed.insert(rec_id.to_string());
                changed = true;
            }
        }
        for edge in edges {
            if !collapsed.contains(&edge.edge_id)
                && (collapsed.contains(&edge.source) || collapsed.contains(&edge.target))
            {
                collapsed.insert(edge.edge_id.clone());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    collapsed
}

/// Evaluate per-group survival and `needs_review` items aligned 1-to-1 with `knowledge/schema.sql`.
pub fn evaluate_support_and_review(
    inputs: &ReviewInputs<'_>,
) -> (Vec<SupportGroupStatus>, Vec<ReviewCandidate>) {
    let mut statuses = Vec::with_capacity(inputs.groups.len());
    let mut stats: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    for g in inputs.groups {
        let surviving = !g.premises.iter().any(|p| inputs.collapsed.contains(p));
        let entry = stats.entry(g.record_id.as_str()).or_insert((0, 0));
        entry.0 += 1;
        if surviving {
            entry.1 += 1;
        }
        statuses.push(SupportGroupStatus {
            group_id: g.group_id.clone(),
            record_id: g.record_id.clone(),
            rationale: g.rationale.clone(),
            premises: g.premises.clone(),
            surviving,
        });
    }
    let mut review = Vec::new();
    for (rec_id, kind) in inputs.record_kinds {
        if inputs.revoked.contains(rec_id) {
            continue;
        }
        let (total, surv) = stats.get(rec_id.as_str()).copied().unwrap_or((0, 0));
        let col = total - surv;
        let is_stale = inputs.stale_analyses.contains(rec_id);
        let contra = inputs.active_contradictions.get(rec_id);
        if col == 0 && !is_stale && contra.is_none() {
            continue;
        }
        let status = if total > 0 && surv == 0 {
            "collapsed_support"
        } else if col > 0 && surv > 0 {
            "surviving_alternate"
        } else {
            "stale_or_contested"
        };
        let detail = if let Some(reasons) = contra {
            reasons.iter().map(|r| format!("contradicts:{r}")).collect::<Vec<_>>().join("; ")
        } else if total > 0 && surv == 0 {
            "All support groups collapsed due to withdrawn premises".to_string()
        } else if col > 0 {
            "Degraded support: one or more support groups collapsed, alternate group survives"
                .to_string()
        } else {
            "Marked stale pending re-evaluation".to_string()
        };
        review.push(ReviewCandidate {
            record_id: rec_id.clone(),
            kind: kind.clone(),
            support_status: status.to_string(),
            surviving_groups: surv,
            total_groups: total,
            collapsed_groups: col,
            is_live: !inputs.collapsed.contains(rec_id),
            detail,
        });
    }
    review.sort_by(|a, b| {
        status_rank(&a.support_status)
            .cmp(&status_rank(&b.support_status))
            .then_with(|| a.record_id.cmp(&b.record_id))
    });
    (statuses, review)
}

fn status_rank(status: &str) -> u8 {
    match status {
        "collapsed_support" => 1,
        "surviving_alternate" => 2,
        _ => 3,
    }
}

/// Measure counterfactual impact of withdrawing `extra_withdrawn` beyond `base_revoked`.
#[allow(clippy::too_many_arguments)]
pub fn ablate_premise_set(
    record_kinds: &BTreeMap<String, String>,
    base_revoked: &BTreeSet<String>,
    base_collapsed: &BTreeSet<String>,
    extra_withdrawn: &BTreeSet<String>,
    groups: &[SupportGroupSpec],
    edges: &[EdgeSpec],
    curated_derived: &BTreeSet<String>,
    current_decision_ids: &BTreeSet<String>,
) -> PremiseSetAblation {
    let mut combined = base_revoked.clone();
    combined.extend(extra_withdrawn.iter().cloned());
    let after = compute_kb_closure(&combined, groups, edges, curated_derived);
    let mut non_edge = Vec::new();
    let mut edge_ids = Vec::new();
    let mut lost_decisions = Vec::new();
    let delta: BTreeSet<String> = after.difference(base_collapsed).cloned().collect();
    for id in &delta {
        if current_decision_ids.contains(id) {
            lost_decisions.push(id.clone());
        }
        if extra_withdrawn.contains(id) {
            continue;
        }
        if record_kinds.get(id).map(String::as_str) == Some("edge") {
            edge_ids.push(id.clone());
        } else {
            non_edge.push(id.clone());
        }
    }
    let mut by_rec: BTreeMap<&str, Vec<&SupportGroupSpec>> = BTreeMap::new();
    for g in groups {
        by_rec.entry(g.record_id.as_str()).or_default().push(g);
    }
    let mut hedged_survivors = Vec::new();
    for (rec_id, rec_groups) in by_rec {
        if after.contains(rec_id) {
            continue;
        }
        let touches_delta = rec_groups.iter().any(|g| g.premises.iter().any(|p| delta.contains(p)));
        let has_live_alt = rec_groups.iter().any(|g| !g.premises.iter().any(|p| after.contains(p)));
        if touches_delta && has_live_alt {
            hedged_survivors.push(rec_id.to_string());
        }
    }
    PremiseSetAblation {
        newly_collapsed_non_edge: non_edge,
        newly_collapsed_edges: edge_ids,
        lost_decisions,
        hedged_survivors,
    }
}

/// Run single-premise counterfactual ablation for every live premise referenced by any support group.
pub fn ablate_single_premises(
    record_kinds: &BTreeMap<String, String>,
    base_revoked: &BTreeSet<String>,
    base_collapsed: &BTreeSet<String>,
    groups: &[SupportGroupSpec],
    edges: &[EdgeSpec],
    curated_derived: &BTreeSet<String>,
    current_decision_ids: &BTreeSet<String>,
) -> Vec<PremiseAblationRow> {
    let mut premises: BTreeSet<String> = BTreeSet::new();
    for g in groups {
        for p in &g.premises {
            if !base_collapsed.contains(p) {
                premises.insert(p.clone());
            }
        }
    }
    let mut rows = Vec::new();
    for p in premises {
        let single = BTreeSet::from([p.clone()]);
        let res = ablate_premise_set(
            record_kinds,
            base_revoked,
            base_collapsed,
            &single,
            groups,
            edges,
            curated_derived,
            current_decision_ids,
        );
        rows.push(PremiseAblationRow {
            kind: record_kinds.get(&p).cloned().unwrap_or_else(|| "unknown".into()),
            newly_collapsed_non_edge: res.newly_collapsed_non_edge.len(),
            newly_collapsed_edges: res.newly_collapsed_edges.len(),
            affected_records: res.newly_collapsed_non_edge,
            lost_decisions: res.lost_decisions,
            hedged_survivors: res.hedged_survivors,
            premise_id: p,
        });
    }
    rows.sort_by(|a, b| {
        b.newly_collapsed_non_edge
            .cmp(&a.newly_collapsed_non_edge)
            .then_with(|| b.newly_collapsed_edges.cmp(&a.newly_collapsed_edges))
            .then_with(|| a.premise_id.cmp(&b.premise_id))
    });
    rows
}
