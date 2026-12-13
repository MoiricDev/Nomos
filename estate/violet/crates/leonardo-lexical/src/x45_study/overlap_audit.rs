//! Nine-split zero-overlap custody audit and token-budget guard for Study X-45 training export.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::benchmark::{Split, generate_split};
use crate::x44_screen::generate_x44_screen_roots;
use crate::x44_study::worlds::{X44World, generate_calib32_worlds, generate_confirm256_worlds};

use super::sansio_swe::holdout_sansio_tasks;
use super::worlds_x45::{generate_train_fit128_worlds, generate_train_holdout128_worlds};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45OverlapAudit {
    pub train_count: usize,
    pub unique_train_prose: usize,
    pub id_overlap_dev: usize,
    pub id_overlap_confirm: usize,
    pub prose_overlap_dev: usize,
    pub prose_overlap_confirm: usize,
    pub id_overlap_x44_screen: usize,
    pub prose_overlap_x44_screen: usize,
    pub id_overlap_trainfit128: usize,
    pub prose_overlap_trainfit128: usize,
    pub id_overlap_trainholdout128: usize,
    pub prose_overlap_trainholdout128: usize,
    pub id_overlap_calib32: usize,
    pub prose_overlap_calib32: usize,
    pub id_overlap_confirm256: usize,
    pub prose_overlap_confirm256: usize,
    pub sansio_holdout_overlap: usize,
}

pub fn norm_prose(s: &str) -> String {
    s.split_whitespace().map(str::to_ascii_lowercase).collect::<Vec<_>>().join(" ")
}

fn collect_eval_sets() -> BTreeMap<&'static str, (BTreeSet<String>, BTreeSet<String>)> {
    let mut m = BTreeMap::new();
    let legacy = |splits: &[Split]| -> (BTreeSet<String>, BTreeSet<String>) {
        let (mut ids, mut prs) = (BTreeSet::new(), BTreeSet::new());
        for &s in splits {
            for c in generate_split(s) {
                ids.insert(c.cluster_id);
                prs.insert(norm_prose(&c.source_prose));
            }
        }
        (ids, prs)
    };
    let worlds = |ws: Vec<X44World>| -> (BTreeSet<String>, BTreeSet<String>) {
        let (mut ids, mut prs) = (BTreeSet::new(), BTreeSet::new());
        for w in ws {
            ids.insert(w.cluster_id);
            prs.insert(norm_prose(&w.rule_prose));
            prs.insert(norm_prose(&w.pre_corr_prose));
        }
        (ids, prs)
    };
    m.insert("dev", legacy(&[Split::Dev, Split::X41Dev]));
    m.insert("conf", legacy(&[Split::Confirm, Split::X41Confirm]));
    let (mut scr_i, mut scr_p) = (BTreeSet::new(), BTreeSet::new());
    for r in generate_x44_screen_roots() {
        scr_i.insert(r.cluster_id);
        scr_p.insert(norm_prose(&r.canonical_prose));
        scr_p.insert(norm_prose(&r.alpha_prose));
    }
    m.insert("scr", (scr_i, scr_p));
    m.insert("tf", worlds(generate_train_fit128_worlds()));
    m.insert("th", worlds(generate_train_holdout128_worlds()));
    m.insert("cal", worlds(generate_calib32_worlds()));
    m.insert("c256", worlds(generate_confirm256_worlds()));
    m
}

pub fn audit_x45_overlaps(ids: &[String], raw_proses: &[String], check_tf: bool) -> X45OverlapAudit {
    let sets = collect_eval_sets();
    let ho_tasks = holdout_sansio_tasks();
    let mut uniq = BTreeSet::new();
    let (mut id_d, mut id_c, mut pr_d, mut pr_c) = (0, 0, 0, 0);
    let (mut id_s, mut pr_s, mut id_tf, mut pr_tf, mut id_th, mut pr_th) = (0, 0, 0, 0, 0, 0);
    let (mut id_k, mut pr_k, mut id_w, mut pr_w, mut sio_ho) = (0, 0, 0, 0, 0);
    for (cid, pr) in ids.iter().zip(raw_proses.iter()) {
        let np = norm_prose(pr);
        uniq.insert(np.clone());
        id_d += usize::from(sets["dev"].0.contains(cid));
        pr_d += usize::from(sets["dev"].1.contains(&np));
        id_c += usize::from(sets["conf"].0.contains(cid));
        pr_c += usize::from(sets["conf"].1.contains(&np));
        id_s += usize::from(sets["scr"].0.contains(cid));
        pr_s += usize::from(sets["scr"].1.contains(&np));
        if check_tf {
            id_tf += usize::from(sets["tf"].0.contains(cid));
            pr_tf += usize::from(sets["tf"].1.contains(&np));
        }
        id_th += usize::from(sets["th"].0.contains(cid));
        pr_th += usize::from(sets["th"].1.contains(&np));
        id_k += usize::from(sets["cal"].0.contains(cid));
        pr_k += usize::from(sets["cal"].1.contains(&np));
        id_w += usize::from(sets["c256"].0.contains(cid));
        pr_w += usize::from(sets["c256"].1.contains(&np));
        if ho_tasks.iter().any(|t| cid == t.task_id || pr.contains(t.struct_name)) {
            sio_ho += 1;
        }
    }
    X45OverlapAudit {
        train_count: ids.len(),
        unique_train_prose: uniq.len(),
        id_overlap_dev: id_d + id_s + id_k + id_tf + id_th,
        id_overlap_confirm: id_c + id_w + sio_ho,
        prose_overlap_dev: pr_d + pr_s + pr_k + pr_tf + pr_th,
        prose_overlap_confirm: pr_c + pr_w,
        id_overlap_x44_screen: id_s,
        prose_overlap_x44_screen: pr_s,
        id_overlap_trainfit128: id_tf,
        prose_overlap_trainfit128: pr_tf,
        id_overlap_trainholdout128: id_th,
        prose_overlap_trainholdout128: pr_th,
        id_overlap_calib32: id_k,
        prose_overlap_calib32: pr_k,
        id_overlap_confirm256: id_w,
        prose_overlap_confirm256: pr_w,
        sansio_holdout_overlap: sio_ho,
    }
}
