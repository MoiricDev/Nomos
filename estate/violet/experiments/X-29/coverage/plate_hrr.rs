//! Reconstruct the first eight queries in Plate (1995), Table VIII.

use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::fs::File;
use std::io::{BufWriter, Write};

const WIDTH: usize = 512;
const SEED: u64 = 20_261_120;
type Vector = [f64; WIDTH];
type Memory = BTreeMap<&'static str, Vector>;

struct SplitMix64(u64);

impl SplitMix64 {
    fn uniform(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        ((z >> 11) as f64 + 1.0) / ((1_u64 << 53) as f64 + 2.0)
    }

    fn normal_vector(&mut self) -> Vector {
        std::array::from_fn(|_| {
            let magnitude = (-2.0 * self.uniform().ln()).sqrt();
            let angle = TAU * self.uniform();
            magnitude * angle.cos() / (WIDTH as f64).sqrt()
        })
    }
}

fn convolve(left: &Vector, right: &Vector) -> Vector {
    std::array::from_fn(|k| {
        left.iter()
            .enumerate()
            .map(|(j, value)| value * right[(WIDTH + k - j) % WIDTH])
            .sum()
    })
}

fn approximate_inverse(vector: &Vector) -> Vector {
    std::array::from_fn(|k| vector[(WIDTH - k) % WIDTH])
}

fn bundle(vectors: &[&Vector]) -> Vector {
    let scale = (vectors.len() as f64).sqrt();
    std::array::from_fn(|k| vectors.iter().map(|vector| vector[k]).sum::<f64>() / scale)
}

#[derive(Clone, Copy)]
struct Frame {
    name: &'static str,
    label: &'static str,
    roles: &'static [(&'static str, &'static str)],
}

const FRAMES: &[Frame] = &[
    Frame {
        name: "s1",
        label: "eat",
        roles: &[("agent_eat", "mark"), ("object_eat", "the_fish")],
    },
    Frame {
        name: "s2",
        label: "cause",
        roles: &[("agent_cause", "hunger"), ("object_cause", "s1")],
    },
    Frame {
        name: "s3",
        label: "eat",
        roles: &[("agent_eat", "john")],
    },
    Frame {
        name: "s4",
        label: "see",
        roles: &[("agent_see", "john"), ("object_see", "mark")],
    },
    Frame {
        name: "s5",
        label: "see",
        roles: &[("agent_see", "john"), ("object_see", "the_fish")],
    },
    Frame {
        name: "s6",
        label: "see",
        roles: &[("agent_see", "the_fish"), ("object_see", "john")],
    },
];

fn item_memory() -> Memory {
    let mut rng = SplitMix64(SEED);
    let mut items = Memory::new();
    for name in [
        "being", "person", "state", "food", "fish", "bread", "object", "agent", "cause", "eat",
        "see",
    ] {
        items.insert(name, rng.normal_vector());
    }
    for (name, features) in [
        ("mark", &["being", "person"][..]),
        ("john", &["being", "person"][..]),
        ("paul", &["being", "person"][..]),
        ("luke", &["being", "person"][..]),
        ("the_fish", &["food", "fish"][..]),
        ("the_bread", &["food", "bread"][..]),
        ("hunger", &["state"][..]),
        ("thirst", &["state"][..]),
        ("agent_eat", &["agent"][..]),
        ("object_eat", &["object"][..]),
        ("agent_cause", &["agent"][..]),
        ("object_cause", &["object"][..]),
        ("agent_see", &["agent"][..]),
        ("object_see", &["object"][..]),
    ] {
        let identity = rng.normal_vector();
        let mut inputs: Vec<&Vector> = features.iter().map(|feature| &items[feature]).collect();
        inputs.push(&identity);
        items.insert(name, bundle(&inputs));
    }
    for frame in FRAMES {
        let bindings: Vec<Vector> = frame
            .roles
            .iter()
            .map(|(role, filler)| convolve(&items[role], &items[filler]))
            .collect();
        let mut ingredients = vec![&items[frame.label]];
        ingredients.extend(&bindings);
        items.insert(frame.name, bundle(&ingredients));
    }
    items
}

fn cleanup(query: &Vector, items: &Memory) -> Vec<(&'static str, f64)> {
    let mut scores: Vec<_> = items
        .iter()
        .map(|(&name, candidate)| {
            let score: f64 = query.iter().zip(candidate).map(|(a, b)| a * b).sum();
            (name, score)
        })
        .collect();
    scores.sort_by(|(a, x), (b, y)| y.total_cmp(x).then_with(|| a.cmp(b)));
    scores
}

fn query_hr(
    frame: &str,
    cues: &[&str],
    items: &Memory,
    clean_intermediate: bool,
) -> Vec<(&'static str, f64)> {
    let mut value = items[frame];
    for (index, cue) in cues.iter().enumerate() {
        value = convolve(&value, &approximate_inverse(&items[cue]));
        if clean_intermediate && index + 1 < cues.len() {
            value = items[cleanup(&value, items)[0].0];
        }
    }
    cleanup(&value, items)
}

fn query_exact(frame: &str, cues: &[&str]) -> Option<&'static str> {
    let mut value = frame;
    for cue in cues {
        let slot = FRAMES
            .iter()
            .find(|candidate| candidate.name == value)?
            .roles
            .iter()
            .find(|(role, _)| role == cue || role.starts_with(&format!("{cue}_")))?;
        value = slot.1;
    }
    FRAMES
        .iter()
        .flat_map(|frame| frame.roles.iter())
        .map(|(_, filler)| *filler)
        .find(|filler| filler == &value)
}

fn verify_convolution() {
    let mut left = [0.0; WIDTH];
    left[WIDTH - 2] = 2.0;
    let mut right = [0.0; WIDTH];
    right[4] = 3.0;
    let mut expected = [0.0; WIDTH];
    expected[2] = 6.0;
    assert_eq!(convolve(&left, &right), expected);
    assert_eq!(approximate_inverse(&approximate_inverse(&left)), left);
}

fn main() -> std::io::Result<()> {
    verify_convolution();
    let destination = std::env::args_os().nth(1).expect("fresh JSONL destination");
    let output = File::create_new(destination)?;
    let mut writer = BufWriter::new(output);
    let items = item_memory();
    for (index, (frame, cues, expected)) in [
        ("s1", &["agent_eat"][..], Some("mark")),
        ("s1", &["agent"][..], Some("mark")),
        ("s1", &["object_eat"][..], Some("the_fish")),
        ("s2", &["agent_cause"][..], Some("hunger")),
        ("s2", &["object_cause"][..], Some("s1")),
        ("s2", &["object_cause", "agent_eat"][..], Some("mark")),
        ("s2", &["object_cause", "object_eat"][..], Some("the_fish")),
        ("s3", &["object_eat"][..], None),
    ]
    .iter()
    .enumerate()
    {
        let native = query_hr(frame, cues, &items, false);
        let staged = query_hr(frame, cues, &items, true);
        let exact = query_exact(frame, cues);
        assert_eq!(exact, *expected);
        let reference = expected.map_or_else(|| "null".to_owned(), |name| format!("\"{name}\""));
        writeln!(
            writer,
            "{{\"table_row\":{},\"expected\":{reference},\"native\":\"{}\",\"native_top\":{:.8},\"native_margin\":{:.8},\"intermediate_cleanup\":\"{}\",\"cleanup_top\":{:.8},\"cleanup_margin\":{:.8}}}",
            index + 1,
            native[0].0,
            native[0].1,
            native[0].1 - native[1].1,
            staged[0].0,
            staged[0].1,
            staged[0].1 - staged[1].1
        )?;
    }
    writer.flush()
}
