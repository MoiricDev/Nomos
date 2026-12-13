use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;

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
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next() % ((hi - lo + 1) as u64)) as usize
    }
    fn shuffle<T>(&mut self, a: &mut [T]) {
        for i in (1..a.len()).rev() {
            let j = self.range(0, i);
            a.swap(i, j);
        }
    }
}
type GraphKey = (usize, Vec<(usize, usize, usize)>);

struct Topology {
    family: &'static str,
    n: usize,
    edges: Vec<(usize, usize)>,
    critical: usize,
    dead: usize,
}

fn add_suffix(t: &mut Topology, count: usize, rng: &mut Rng, random_dag: bool) {
    let target = target(t);
    let start = t.n;
    t.n += count;
    for v in start..t.n {
        t.edges.push((target, v));
    }
    t.dead = t.edges.len() - count;
    if random_dag {
        for u in start..t.n {
            for v in u + 1..t.n {
                if rng.next().is_multiple_of(3) {
                    t.edges.push((u, v));
                }
            }
        }
    } else {
        for v in start..t.n - 1 {
            t.edges.push((v, v + 1));
        }
    }
}
fn target(t: &Topology) -> usize {
    match t.family {
        "direct_short" => 1,
        "lanes_short" => 4,
        "fork_short" => 6,
        "braid_short" => 4,
        "lanes_long" => 10,
        "fork_long" => 14,
        "braid_long" => 7,
        _ => unreachable!(),
    }
}
fn topology(family: &'static str, depth: usize, rng: &mut Rng) -> Topology {
    let (n, edges) = match family {
        "direct_short" => (2, vec![(0, 1)]),
        "lanes_short" => (5, vec![(0, 1), (1, 2), (1, 3), (2, 4), (3, 4)]),
        "fork_short" => (
            7,
            vec![
                (0, 1),
                (1, 2),
                (1, 3),
                (1, 4),
                (1, 5),
                (2, 6),
                (3, 6),
                (4, 6),
                (5, 6),
            ],
        ),
        "braid_short" => (5, vec![(0, 1), (1, 2), (1, 3), (2, 4), (3, 4)]),
        "lanes_long" => (
            11,
            vec![
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 4),
                (4, 10),
                (1, 5),
                (5, 6),
                (6, 7),
                (7, 10),
            ],
        ),
        "fork_long" => {
            let mut e = vec![(0, 1)];
            for lane in 0..4 {
                let base = 2 + lane * 3;
                e.push((1, base));
                e.push((base, base + 1));
                e.push((base + 1, base + 2));
                e.push((base + 2, 14));
            }
            (15, e)
        }
        "braid_long" => (
            8,
            vec![
                (0, 1),
                (1, 2),
                (1, 3),
                (2, 4),
                (2, 5),
                (3, 4),
                (3, 5),
                (4, 6),
                (5, 6),
                (6, 7),
            ],
        ),
        _ => unreachable!(),
    };
    let mut t = Topology {
        family,
        n,
        edges,
        critical: 0,
        dead: 0,
    };
    if family == "direct_short" {
        // A direct useful route has only one possible useful arc; a varied outward-only suffix
        // provides distinct whole-graph instances without changing any source-target route.
        let suffix_nodes = rng.range(4, 8);
        add_suffix(&mut t, suffix_nodes, rng, true);
    } else if family == "braid_short" {
        // Depth-three lanes cannot take a meaningful inter-lane crossover without creating a
        // longer route; distinguish this family with a two-arc dead suffix beyond the target.
        add_suffix(&mut t, 2, rng, false);
    } else {
        add_suffix(&mut t, 1, rng, false);
    }
    t.critical = 0;
    debug_assert!(t.n <= 32 && t.edges.len() <= 64);
    debug_assert_eq!(route_depths(&t), (depth, depth));
    t
}
fn route_depths(t: &Topology) -> (usize, usize) {
    let mut lo = vec![usize::MAX; t.n];
    let mut hi = vec![0; t.n];
    lo[0] = 0;
    for u in 0..t.n {
        if lo[u] == usize::MAX {
            continue;
        }
        for &(a, b) in &t.edges {
            if a == u {
                lo[b] = lo[b].min(lo[u] + 1);
                hi[b] = hi[b].max(hi[u] + 1);
            }
        }
    }
    (lo[target(t)], hi[target(t)])
}
fn shortest(t: &Topology, weights: &[usize]) -> usize {
    let mut dist = vec![usize::MAX; t.n];
    dist[0] = 0;
    for u in 0..t.n {
        if dist[u] == usize::MAX {
            continue;
        }
        for (i, &(a, b)) in t.edges.iter().enumerate() {
            if a == u {
                dist[b] = dist[b].min(dist[a] + weights[i]);
            }
        }
    }
    dist[target(t)]
}
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn make_root(
    seed: &str,
    split: &str,
    family: &'static str,
    depth: usize,
    ordinal: usize,
    rng: &mut Rng,
    used_graphs: &mut HashSet<GraphKey>,
) -> serde_json::Value {
    loop {
        let t = topology(family, depth, rng);
        let mut weights: Vec<usize> = (0..t.edges.len()).map(|_| rng.range(1, 9)).collect();
        let low = rng.range(1, 8);
        weights[t.critical] = low;
        weights[t.dead] = low + 1;
        let signature = |weights: &[usize]| {
            let edges: Vec<_> = t
                .edges
                .iter()
                .zip(weights)
                .map(|(&(u, v), &w)| (u, v, w))
                .collect();
            (t.n, edges)
        };
        let mut swapped = weights.clone();
        swapped.swap(t.critical, t.dead);
        let positive = signature(&weights);
        let negative = signature(&swapped);
        if used_graphs.contains(&positive) || used_graphs.contains(&negative) {
            continue;
        }
        let threshold = shortest(&t, &weights);
        if shortest(&t, &swapped) != threshold + 1 {
            continue;
        }
        used_graphs.insert(positive);
        used_graphs.insert(negative);
        let root =
            digest(format!("{seed}\0{split}\0{family}\0{ordinal}\0{}", rng.next()).as_bytes());
        let mut permutation: Vec<usize> = (0..t.n).collect();
        rng.shuffle(&mut permutation);
        let source = permutation[0];
        let sink = permutation[target(&t)];
        let mut order: Vec<usize> = (0..t.edges.len()).collect();
        rng.shuffle(&mut order);
        let graph_value = |ws: &[usize]| {
            let edges: Vec<_> = order
                .iter()
                .map(|&i| json!([permutation[t.edges[i].0], permutation[t.edges[i].1], ws[i]]))
                .collect();
            json!({"n":t.n,"edges":edges,"source":source,"target":sink,"threshold":threshold})
        };
        let cases = json!([
            {"id":digest(format!("{seed}\0{root}\0positive").as_bytes()),"graph":graph_value(&weights),"yes":true,"optimal_cost":threshold},
            {"id":digest(format!("{seed}\0{root}\0negative").as_bytes()),"graph":graph_value(&swapped),"yes":false,"optimal_cost":threshold+1}
        ]);
        return json!({"root":root,"split":split,"family":family,"depth":depth,"cases":cases});
    }
}
fn main() {
    let mut args = std::env::args().skip(1);
    let seed = args.next().expect("usage: x20-fixtures SEED NEW_OUTPUT");
    let dest = PathBuf::from(args.next().expect("missing output destination"));
    assert!(args.next().is_none(), "unexpected argument");
    fs::create_dir(&dest).expect("output directory must be new");
    let mut writers = std::collections::BTreeMap::new();
    for split in ["train", "dev", "test"] {
        writers.insert(
            split.to_owned(),
            BufWriter::new(
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(dest.join(format!("{split}.jsonl")))
                    .unwrap(),
            ),
        );
    }
    let mut rng = Rng::new(&seed);
    let mut used_graphs = HashSet::new();
    let mut index = 0usize;
    let emit = |split: &'static str,
                family: &'static str,
                depth: usize,
                count: usize,
                rng: &mut Rng,
                writers: &mut std::collections::BTreeMap<String, BufWriter<std::fs::File>>,
                used: &mut HashSet<GraphKey>,
                index: &mut usize| {
        for _ in 0..count {
            let row = make_root(&seed, split, family, depth, *index, rng, used);
            *index += 1;
            let w = writers.get_mut(split).unwrap();
            serde_json::to_writer(&mut *w, &row).unwrap();
            w.write_all(b"\n").unwrap();
        }
    };
    emit(
        "train",
        "direct_short",
        1,
        160,
        &mut rng,
        &mut writers,
        &mut used_graphs,
        &mut index,
    );
    emit(
        "train",
        "lanes_short",
        3,
        160,
        &mut rng,
        &mut writers,
        &mut used_graphs,
        &mut index,
    );
    emit(
        "dev",
        "lanes_short",
        3,
        32,
        &mut rng,
        &mut writers,
        &mut used_graphs,
        &mut index,
    );
    emit(
        "dev",
        "fork_short",
        3,
        32,
        &mut rng,
        &mut writers,
        &mut used_graphs,
        &mut index,
    );
    for family in ["lanes_short", "fork_short", "braid_short"] {
        emit(
            "test",
            family,
            3,
            32,
            &mut rng,
            &mut writers,
            &mut used_graphs,
            &mut index,
        );
    }
    for family in ["lanes_long", "fork_long", "braid_long"] {
        emit(
            "test",
            family,
            5,
            32,
            &mut rng,
            &mut writers,
            &mut used_graphs,
            &mut index,
        );
    }
    for w in writers.values_mut() {
        w.flush().unwrap();
    }
}
