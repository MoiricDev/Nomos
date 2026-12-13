use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;

const DOMAIN: i32 = 4;
const ATTEMPT_CAP: usize = 100_000;
const FAMILIES: &[(i32, i32, &str)] = &[
    (1, 1, "train"),
    (1, -1, "train"),
    (1, 2, "train"),
    (1, -2, "train"),
    (2, 1, "train"),
    (2, -1, "train"),
    (1, 3, "train"),
    (1, -3, "train"),
    (3, 1, "dev"),
    (3, -1, "dev"),
    (2, 3, "test"),
    (2, -3, "test"),
    (3, 2, "test"),
    (3, -2, "test"),
    (-1, 1, "test"),
    (-1, -1, "test"),
];

struct Rng {
    seed: [u8; 32],
    counter: u64,
    block: [u8; 32],
    offset: usize,
}
impl Rng {
    fn new(seed: &str) -> Self {
        Self {
            seed: Sha256::digest(seed.as_bytes()).into(),
            counter: 0,
            block: [0; 32],
            offset: 32,
        }
    }
    fn next(&mut self) -> u64 {
        if self.offset + 8 > 32 {
            let mut h = Sha256::new();
            h.update(self.seed);
            h.update(self.counter.to_le_bytes());
            self.block = h.finalize().into();
            self.counter += 1;
            self.offset = 0;
        }
        let v = u64::from_le_bytes(self.block[self.offset..self.offset + 8].try_into().unwrap());
        self.offset += 8;
        v
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i32
    }
}
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
struct Params {
    v: [i32; 9],
}
impl Params {
    fn a(self) -> i32 {
        self.v[0]
    }
    fn b(self) -> i32 {
        self.v[1]
    }
    fn c(self) -> i32 {
        self.v[2]
    }
    fn m(self) -> i32 {
        self.v[3]
    }
    fn n(self) -> i32 {
        self.v[4]
    }
    fn k(self) -> i32 {
        self.v[5]
    }
    fn l(self) -> i32 {
        self.v[6]
    }
    fn d(self) -> i32 {
        self.v[7]
    }
    fn e(self) -> i32 {
        self.v[8]
    }
}
#[derive(Clone)]
struct Grammar {
    slots: [i32; 4],
    behavior: Vec<i32>,
}
fn guard(p: Params, x: i32, y: i32) -> i32 {
    p.a() * x + p.b() * y - p.c()
}
fn cmp(slot: i32, z: i32) -> bool {
    match slot {
        0 => z >= 0,
        1 => z > 0,
        2 => z <= 0,
        3 => z < 0,
        _ => unreachable!(),
    }
}
fn sign(slot: i32, v: i32) -> i32 {
    if slot == 0 { v } else { -v }
}
fn eval(p: Params, s: [i32; 4], x: i32, y: i32) -> i32 {
    let base = p.m() * x + sign(s[1], p.n()) * y;
    if cmp(s[0], guard(p, x, y)) {
        base + sign(s[2], p.k() * x * y + p.d())
    } else {
        base + sign(s[3], p.l() * x * y + p.e())
    }
}
fn behavior(p: Params, s: [i32; 4]) -> Vec<i32> {
    let mut out = Vec::with_capacity(81);
    for x in -DOMAIN..=DOMAIN {
        for y in -DOMAIN..=DOMAIN {
            out.push(eval(p, s, x, y));
        }
    }
    out
}
fn grammars(p: Params) -> Option<Vec<Grammar>> {
    let mut result = Vec::with_capacity(32);
    let mut seen = HashSet::new();
    for c in 0..4 {
        for a in 0..2 {
            for b in 0..2 {
                for d in 0..2 {
                    let slots = [c, a, b, d];
                    let full = behavior(p, slots);
                    if !seen.insert(full.clone()) {
                        return None;
                    }
                    result.push(Grammar {
                        slots,
                        behavior: full,
                    });
                }
            }
        }
    }
    Some(result)
}
fn coords() -> Vec<(i32, i32)> {
    (-DOMAIN..=DOMAIN)
        .flat_map(|x| (-DOMAIN..=DOMAIN).map(move |y| (x, y)))
        .collect()
}
fn probe_signature(p: Params, s: [i32; 4], panel: &[(i32, i32)]) -> Vec<i32> {
    panel.iter().map(|&(x, y)| eval(p, s, x, y)).collect()
}
fn identified_panel(p: Params, gs: &[Grammar]) -> Option<Vec<(i32, i32)>> {
    let corners = [(-4, -4), (-4, 4), (4, -4), (4, 4)];
    let eq: Vec<_> = coords()
        .into_iter()
        .filter(|&(x, y)| guard(p, x, y) == 0 && !corners.contains(&(x, y)))
        .collect();
    let mut panel = corners.to_vec();
    if let Some(&w) = eq.first() {
        panel.push(w);
    }
    if let Some(&w) = eq.get(1) {
        panel.push(w);
    }
    if panel.len() < 6 {
        let fallback = (0, 0);
        if !panel.contains(&fallback) {
            panel.push(fallback);
        }
        for pt in coords() {
            if panel.len() == 6 {
                break;
            }
            if !panel.contains(&pt) {
                panel.push(pt);
            }
        }
    }
    if panel.len() == 6 && admissible_panel(gs, &panel, "identified", p) {
        return Some(panel);
    }
    // If the canonical corner/equality panel is ambiguous, search lexicographically for a
    // deterministic alternate pair. This search depends only on p and all 32 grammar vectors.
    let candidates: Vec<_> = coords()
        .into_iter()
        .filter(|pt| !corners.contains(pt))
        .collect();
    let corner_has_equality = corners.iter().any(|&(x, y)| guard(p, x, y) == 0);
    for i in 0..candidates.len() {
        for j in i + 1..candidates.len() {
            let pair = [candidates[i], candidates[j]];
            if !corner_has_equality && !pair.iter().any(|&(x, y)| guard(p, x, y) == 0) {
                continue;
            }
            let mut alt = corners.to_vec();
            alt.extend(pair);
            if admissible_panel(gs, &alt, "identified", p) {
                return Some(alt);
            }
        }
    }
    None
}
fn admissible_panel(gs: &[Grammar], panel: &[(i32, i32)], stratum: &str, p: Params) -> bool {
    let mut classes = BTreeMap::<Vec<i32>, usize>::new();
    for g in gs {
        *classes
            .entry(probe_signature(p, g.slots, panel))
            .or_default() += 1;
    }
    match stratum {
        "identified" => classes.values().all(|&n| n == 1),
        "ambiguous" => classes.values().all(|&n| (2..=8).contains(&n)),
        _ => unreachable!(),
    }
}
fn valid_guard(p: Params) -> bool {
    if p.a() == 0 || p.b() == 0 {
        return false;
    }
    let mut positive = false;
    let mut negative = false;
    let mut zero = false;
    for x in -DOMAIN..=DOMAIN {
        for y in -DOMAIN..=DOMAIN {
            match guard(p, x, y).cmp(&0) {
                std::cmp::Ordering::Greater => positive = true,
                std::cmp::Ordering::Less => negative = true,
                std::cmp::Ordering::Equal => zero = true,
            }
        }
    }
    positive && negative && zero
}
fn draw_params(a: i32, b: i32, rng: &mut Rng) -> Params {
    let signed = |r: &mut Rng, max: i32| {
        let v = r.range(1, max);
        if r.next() & 1 == 0 { v } else { -v }
    };
    Params {
        v: [
            a,
            b,
            rng.range(-3, 3),
            signed(rng, 3),
            signed(rng, 3),
            signed(rng, 3),
            signed(rng, 3),
            signed(rng, 5),
            signed(rng, 5),
        ],
    }
}
fn draw_slots(p: Params, rng: &mut Rng) -> [i32; 4] {
    let preferred = |r: &mut Rng, sign: i32| {
        if r.next().is_multiple_of(4) {
            1 - sign
        } else {
            sign
        }
    };
    [
        rng.range(0, 3),
        preferred(rng, if p.n() < 0 { 1 } else { 0 }),
        preferred(rng, if p.k() < 0 { 1 } else { 0 }),
        preferred(rng, if p.l() < 0 { 1 } else { 0 }),
    ]
}
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn make_row(
    seed: &str,
    ordinal: usize,
    [a, b]: [i32; 2],
    (split, stratum): (&str, &str),
    rng: &mut Rng,
    seen_params: &mut HashSet<Params>,
    seen_targets: &mut HashSet<Vec<i32>>,
) -> serde_json::Value {
    for _attempt in 0..ATTEMPT_CAP {
        let p = draw_params(a, b, rng);
        if seen_params.contains(&p) || !valid_guard(p) {
            continue;
        }
        let Some(gs) = grammars(p) else { continue };
        let panel = if stratum == "identified" {
            let Some(panel) = identified_panel(p, &gs) else {
                continue;
            };
            panel
        } else {
            vec![(-4, 0), (-3, 0), (-1, 0), (1, 0), (3, 0), (4, 0)]
        };
        if panel.len() != 6
            || (stratum == "ambiguous" && !admissible_panel(&gs, &panel, stratum, p))
        {
            continue;
        }
        // Draw only after answer-independent panel selection and grammar-wide admissibility.
        let slots = draw_slots(p, rng);
        let target = gs
            .iter()
            .find(|g| g.slots == slots)
            .expect("registered grammar slots")
            .behavior
            .clone();
        if seen_targets.contains(&target) {
            continue;
        }
        let probes: Vec<_> = panel
            .iter()
            .map(|&(x, y)| json!([x, y, eval(p, slots, x, y)]))
            .collect();
        seen_params.insert(p);
        seen_targets.insert(target);
        let family = format!("slope_{a}_{b}");
        let id = digest(
            format!(
                "{seed}\0{ordinal}\0{family}\0{}",
                p.v.iter().map(i32::to_string).collect::<Vec<_>>().join(",")
            )
            .as_bytes(),
        );
        return json!({"id":id,"family":family,"split":split,"stratum":stratum,"p":p.v,"slots":slots,"probes":probes});
    }
    panic!(
        "failed closed: no admissible {stratum} case for slope ({a},{b}) after {ATTEMPT_CAP} attempts"
    )
}
fn main() {
    let mut args = std::env::args().skip(1);
    let seed = args.next().expect("usage: x18-fixtures SEED NEW_OUTPUT");
    let dest = PathBuf::from(args.next().expect("missing output destination"));
    assert!(args.next().is_none(), "unexpected argument");
    fs::create_dir(&dest).expect("output destination must not exist");
    let mut rows = std::collections::BTreeMap::<String, Vec<serde_json::Value>>::new();
    let mut rng = Rng::new(&seed);
    let mut seen_params = HashSet::new();
    let mut seen_targets = HashSet::new();
    let mut ordinal = 0usize;
    for &(a, b, split) in FAMILIES {
        let per_stratum = if split == "train" { 24 } else { 12 };
        for stratum in ["identified", "ambiguous"] {
            for _ in 0..per_stratum {
                let row = make_row(
                    &seed,
                    ordinal,
                    [a, b],
                    (split, stratum),
                    &mut rng,
                    &mut seen_params,
                    &mut seen_targets,
                );
                ordinal += 1;
                rows.entry(split.to_owned()).or_default().push(row);
            }
        }
    }
    for split in ["train", "dev", "test"] {
        let path = dest.join(format!("{split}.jsonl"));
        let mut writer = BufWriter::new(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .unwrap(),
        );
        for row in rows.get(split).unwrap() {
            serde_json::to_writer(&mut writer, row).unwrap();
            writer.write_all(b"\n").unwrap();
        }
        writer.flush().unwrap();
    }
}
