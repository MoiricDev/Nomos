use std::io::{self, Read};

fn format_parents(parents: &[usize]) -> String {
    let items: Vec<_> = parents.iter().map(usize::to_string).collect();
    format!("[{}]", items.join(" "))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut question = String::new();
    io::stdin().read_to_string(&mut question)?;
    let (source, rest) = question
        .strip_prefix("bfs:\ns: ")
        .and_then(|text| text.split_once(", A: ["))
        .ok_or("invalid BFS question")?;
    let source: usize = source.parse()?;
    let (adjacency, _) = rest.split_once("], initial_trace: ").ok_or("missing matrix")?;
    let graph = adjacency
        .split(", ")
        .map(|row| {
            row.trim_matches(['[', ']'])
                .split_whitespace()
                .map(str::parse::<u8>)
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let size = graph.len();
    if source >= size || graph.iter().any(|row| row.len() != size) {
        return Err("invalid BFS graph dimensions".into());
    }

    // CLRS visits reached vertices in index order in each round. Record
    // parent changes between rounds, as requested by the text benchmark.
    let mut parents: Vec<_> = (0..size).collect();
    let mut reached = vec![false; size];
    reached[source] = true;
    let mut trace = Vec::new();
    loop {
        let previous = reached.clone();
        for (from, neighbors) in graph.iter().enumerate() {
            if previous[from] {
                for (to, edge) in neighbors.iter().enumerate() {
                    if *edge > 0 {
                        reached[to] = true;
                        if to != source && parents[to] == to {
                            parents[to] = from;
                        }
                    }
                }
            }
        }
        if reached == previous {
            break;
        }
        trace.push(format_parents(&parents));
    }
    trace.pop(); // The final hint is represented by the output field.
    println!("{} | {}\n", trace.join(", "), format_parents(&parents));
    Ok(())
}
