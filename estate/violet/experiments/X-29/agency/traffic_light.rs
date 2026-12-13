use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::{env, fs};

type Set = BTreeSet<usize>;

struct Graph {
    edges: Vec<Set>,
    is_red: Vec<bool>,
    start: usize,
}

struct Lasso {
    prefix: Vec<usize>,
    cycle: Vec<usize>,
}

impl Graph {
    fn search(&self, start: usize, red_allowed: bool) -> Vec<Option<usize>> {
        let mut parents = vec![None; self.edges.len()];
        parents[start] = Some(start);
        let mut queue = VecDeque::from([start]);
        while let Some(state) = queue.pop_front() {
            for &next in &self.edges[state] {
                if (red_allowed || !self.is_red[next]) && parents[next].is_none() {
                    parents[next] = Some(state);
                    queue.push_back(next);
                }
            }
        }
        parents
    }

    fn path(parents: &[Option<usize>], target: usize) -> Vec<usize> {
        let mut path = vec![target];
        let mut state = target;
        loop {
            let parent = parents[state].expect("target is reachable from path start");
            if parent == state {
                break;
            }
            path.push(parent);
            state = parent;
        }
        path.reverse();
        path
    }

    fn violation(&self) -> Option<Lasso> {
        let reachable = self.search(self.start, true);
        for (state, parent) in reachable.iter().enumerate() {
            if parent.is_none() || self.is_red[state] {
                continue;
            }
            for &next in &self.edges[state] {
                if self.is_red[next] {
                    continue;
                }
                let back = self.search(next, false);
                if back[state].is_some() {
                    let mut cycle = vec![state];
                    cycle.extend(Self::path(&back, state));
                    return Some(Lasso {
                        prefix: Self::path(&reachable, state),
                        cycle,
                    });
                }
            }
        }
        None
    }

    fn direct_fixed_point(&self) -> bool {
        let reachable = self.search(self.start, true);
        let mut inevitable = self.is_red.clone();
        loop {
            let next: Vec<_> = self
                .edges
                .iter()
                .enumerate()
                .map(|(state, successors)| {
                    inevitable[state] || successors.iter().all(|&state| inevitable[state])
                })
                .collect();
            if next == inevitable {
                break;
            }
            inevitable = next;
        }
        reachable
            .iter()
            .zip(inevitable)
            .all(|(parent, must_see_red)| parent.is_none() || must_see_red)
    }

    fn quotient(&self, blocks: &[usize]) -> Self {
        let size = 1 + blocks.iter().max().unwrap();
        let mut edges = vec![Set::new(); size];
        let mut labels = vec![None; size];
        for (state, successors) in self.edges.iter().enumerate() {
            let block = blocks[state];
            if let Some(label) = labels[block].replace(self.is_red[state]) {
                assert_eq!(label, self.is_red[state], "quotient must preserve red");
            }
            edges[block].extend(successors.iter().map(|&next| blocks[next]));
        }
        Self {
            edges,
            is_red: labels.into_iter().map(Option::unwrap).collect(),
            start: blocks[self.start],
        }
    }

    fn can_follow(&self, blocks: &[usize], lasso: &Lasso) -> bool {
        let step = |frontier: &Set, block: usize| -> Set {
            frontier
                .iter()
                .flat_map(|&state| &self.edges[state])
                .copied()
                .filter(|&next| blocks[next] == block)
                .collect()
        };
        let mut frontier = Set::from([self.start]);
        for &block in &lasso.prefix[1..] {
            frontier = step(&frontier, block);
        }
        // A repeated nonempty frontier at the cycle boundary guarantees
        // concrete paths through arbitrarily many repetitions.
        let mut previous = BTreeSet::new();
        while !frontier.is_empty() {
            if !previous.insert(frontier.clone()) {
                return true;
            }
            for &block in &lasso.cycle[1..] {
                frontier = step(&frontier, block);
            }
        }
        false
    }

    fn refine(&self, blocks: &[usize]) -> Vec<usize> {
        let mut classes = BTreeMap::new();
        self.edges
            .iter()
            .zip(blocks)
            .map(|(successors, &block)| {
                let signature = successors
                    .iter()
                    .map(|&state| blocks[state])
                    .collect::<Set>();
                let next_id = classes.len();
                *classes.entry((block, signature)).or_insert(next_id)
            })
            .collect()
    }
}

fn read_graph<'a>(fields: &[&'a str]) -> (Graph, Vec<usize>, Vec<&'a str>) {
    let (names, blocks): (Vec<_>, Vec<_>) = fields[4]
        .split(',')
        .map(|item| {
            let (name, block) = item.split_once('=').unwrap();
            (name, block.parse::<usize>().unwrap())
        })
        .unzip();
    let index = |value: &str| names.iter().position(|&name| name == value).unwrap();
    let is_red = names
        .iter()
        .map(|name| fields[2].split(',').any(|label| label == *name))
        .collect::<Vec<_>>();
    let mut edges = vec![Set::new(); names.len()];
    for edge in fields[3].split(',') {
        let (source, target) = edge.split_once('>').unwrap();
        edges[index(source)].insert(index(target));
    }
    assert!(edges.iter().all(|successors| !successors.is_empty()));
    let graph = Graph {
        edges,
        is_red,
        start: index(fields[1]),
    };
    (graph, blocks, names)
}

fn describe_trace(trace: &[usize], show: impl Fn(usize) -> String) -> String {
    trace
        .iter()
        .map(|&state| show(state))
        .collect::<Vec<_>>()
        .join(">")
}

fn verify_case(fields: &[&str]) {
    let (graph, mut blocks, names) = read_graph(fields);
    let id = fields[0];
    let actl = graph.direct_fixed_point();
    println!("{id}\tconcrete\t{actl}\t{}", graph.edges.len());

    for round in 0..graph.edges.len() {
        let quotient = graph.quotient(&blocks);
        let size = quotient.edges.len();
        let Some(lasso) = quotient.violation() else {
            println!("{id}\tresult\ttrue\t{round}\t{size}");
            return;
        };
        let prefix = describe_trace(&lasso.prefix, |state| state.to_string());
        let cycle = describe_trace(&lasso.cycle, |state| state.to_string());
        if graph.can_follow(&blocks, &lasso) {
            let concrete = graph
                .violation()
                .expect("concretizable lasso implies a concrete lasso");
            let concrete_prefix = describe_trace(&concrete.prefix, |state| names[state].to_owned());
            let concrete_cycle = describe_trace(&concrete.cycle, |state| names[state].to_owned());
            println!(
                "{id}\tconfirmed\t{round}\t{size}\t{prefix}\t{cycle}\t{concrete_prefix}\t{concrete_cycle}"
            );
            println!("{id}\tresult\tfalse\t{round}\t{size}");
            return;
        }
        println!("{id}\tspurious\t{round}\t{size}\t{prefix}\t{cycle}");
        blocks = graph.refine(&blocks);
        let refined_size = blocks.iter().copied().max().unwrap() + 1;
        if refined_size <= size {
            break;
        }
    }
    println!("{id}\tresult\tunresolved");
}

fn main() {
    let path = env::args_os()
        .nth(1)
        .expect("usage: traffic-light FIXTURE.tsv");
    let input = fs::read_to_string(path).expect("read public graph fixture");
    for line in input
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 5, "expected five tab-separated fields");
        verify_case(&fields);
    }
}
