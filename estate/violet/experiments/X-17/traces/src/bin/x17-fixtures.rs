use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;

const DOMAIN: i32 = 4;
const SLOPES: &[(i32, i32, &str)] = &[
    (1, 0, "train"),
    (0, 1, "train"),
    (1, 1, "train"),
    (1, -1, "train"),
    (1, 2, "train"),
    (2, 1, "train"),
    (1, -2, "train"),
    (2, -1, "train"),
    (3, 1, "dev"),
    (1, 3, "dev"),
    (3, -1, "test"),
    (1, -3, "test"),
    (2, 3, "test"),
    (3, 2, "test"),
    (2, -3, "test"),
    (3, -2, "test"),
];

struct Rng {
    seed: [u8; 32],
    counter: u64,
    block: [u8; 32],
    offset: usize,
}
impl Rng {
    fn new(seed: &[u8]) -> Self {
        Self {
            seed: Sha256::digest(seed).into(),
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
        let n = u64::from_le_bytes(self.block[self.offset..self.offset + 8].try_into().unwrap());
        self.offset += 8;
        n
    }
    fn range(&mut self, low: i32, high: i32) -> i32 {
        low + (self.next() % ((high - low + 1) as u64)) as i32
    }
    fn bit(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

#[derive(Clone, Copy)]
struct Params {
    ax: i32,
    ay: i32,
    c: i32,
    m: i32,
    n: i32,
    h: i32,
    cross: i32,
    delta: i32,
    inclusive: bool,
}

fn q(p: Params, x: i32, y: i32) -> i32 {
    p.m * x + p.n * y + p.h + p.cross * x * y
}
fn truth(p: Params, inclusive: bool) -> Vec<i32> {
    let mut out = Vec::with_capacity(81);
    for x in -DOMAIN..=DOMAIN {
        for y in -DOMAIN..=DOMAIN {
            let t = p.ax * x + p.ay * y - p.c;
            out.push(
                q(p, x, y)
                    + if if inclusive { t >= 0 } else { t > 0 } {
                        0
                    } else {
                        p.delta
                    },
            );
        }
    }
    out
}
fn emit_q(p: Params, alternate: bool) -> String {
    let mut terms = if alternate {
        vec![
            format!("{} * x", p.m),
            format!("{} * y", p.n),
            p.h.to_string(),
        ]
    } else {
        vec![
            format!("x * {}", p.m),
            format!("y * {}", p.n),
            p.h.to_string(),
        ]
    };
    if p.cross != 0 {
        terms.push(if alternate {
            format!("x * y * {}", p.cross)
        } else {
            format!("{} * x * y", p.cross)
        });
    }
    if alternate {
        terms.reverse();
    }
    terms
        .into_iter()
        .map(|t| {
            if t.starts_with('-') {
                format!("- {}", t.trim_start_matches('-'))
            } else {
                format!("+ {t}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
        .trim_start_matches("+ ")
        .to_string()
}
fn source(p: Params, role: &str, alt: bool) -> String {
    let q = emit_q(p, alt);
    let (guard, yes, no) = if role == "equivalent" {
        // Complement the predicate and exchange arms while rewriting q's operand order.
        let op = if p.inclusive { "< 0" } else { "<= 0" };
        (
            format!("({} * x + {} * y - {}) {op}", p.ax, p.ay, p.c),
            format!("({q}) + ({})", p.delta),
            format!("({q})"),
        )
    } else {
        let op = if if role == "near" {
            !p.inclusive
        } else {
            p.inclusive
        } {
            ">="
        } else {
            ">"
        };
        (
            format!("({} * x + {} * y - {}) {op} 0", p.ax, p.ay, p.c),
            format!("({q})"),
            format!("({q}) + ({})", p.delta),
        )
    };
    format!("fn eval(x: i32, y: i32) -> i32 {{\n    if {guard} {{ {yes} }} else {{ {no} }}\n}}\n")
}
fn digest_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let seed = args
        .next()
        .expect("usage: x17-fixtures <seed> <new-destination>");
    let dest = PathBuf::from(args.next().expect("missing destination"));
    assert!(args.next().is_none(), "unexpected extra argument");
    fs::create_dir(&dest).expect("destination must not exist; create its parent first");
    let mut writers = std::collections::BTreeMap::new();
    for split in ["train", "dev", "test"] {
        let path = dest.join(format!("{split}.jsonl"));
        writers.insert(
            split.to_owned(),
            BufWriter::new(
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .unwrap(),
            ),
        );
    }
    let mut rng = Rng::new(seed.as_bytes());
    let mut behaviors = HashSet::<Vec<i32>>::new();
    let mut sources = HashSet::<String>::new();
    for &(ax, ay, split) in SLOPES {
        let mut made = 0;
        while made < 32 {
            let c = rng.range(-3, 3);
            if !(-DOMAIN..=DOMAIN).any(|x| (-DOMAIN..=DOMAIN).any(|y| ax * x + ay * y == c)) {
                continue;
            }
            let m = if rng.bit() {
                rng.range(1, 3)
            } else {
                -rng.range(1, 3)
            };
            let n = if rng.bit() {
                rng.range(1, 3)
            } else {
                -rng.range(1, 3)
            };
            let p = Params {
                ax,
                ay,
                c,
                m,
                n,
                h: rng.range(-4, 4),
                cross: if rng.bit() { rng.range(-1, 1) } else { 0 },
                delta: if rng.bit() {
                    rng.range(1, 5)
                } else {
                    -rng.range(1, 5)
                },
                inclusive: rng.bit(),
            };
            let a = truth(p, p.inclusive);
            let near = truth(p, !p.inclusive);
            if a == near || behaviors.contains(&a) || behaviors.contains(&near) {
                continue;
            }
            let members = [
                ("anchor", source(p, "anchor", false)),
                ("equivalent", source(p, "equivalent", true)),
                ("near", source(p, "near", false)),
            ];
            if members.iter().any(|(_, s)| sources.contains(s)) {
                continue;
            }
            let mut serialized = Vec::new();
            for (role, src) in &members {
                sources.insert(src.clone());
                let id = digest_hex(format!("{seed}\0{made}\0{role}\0{src}").as_bytes());
                serialized.push(json!({"id":id,"role":role,"source":src}));
            }
            behaviors.insert(a);
            behaviors.insert(near);
            let row = json!({"root":digest_hex(format!("{seed}\0{ax}\0{ay}\0{made}\0{}",rng.next()).as_bytes()),"family":format!("slope_{ax}_{ay}"),"split":split,"params":{"a":ax,"b":ay,"c":c,"m":m,"n":n,"h":p.h,"cross":p.cross,"delta":p.delta,"inclusive":p.inclusive},"members":serialized});
            let w = writers.get_mut(split).unwrap();
            serde_json::to_writer(&mut *w, &row).unwrap();
            w.write_all(b"\n").unwrap();
            made += 1;
        }
    }
    for writer in writers.values_mut() {
        writer.flush().unwrap();
    }
}
