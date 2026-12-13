fn solve(input: &str) -> String {
    use std::fmt::Write;

    let mut tokens = input.split_ascii_whitespace().map(|token| token.parse::<usize>().unwrap());
    let vertices = tokens.next().unwrap();
    let edges = tokens.next().unwrap();
    let set_queries = tokens.next().unwrap();
    let endpoint_queries = tokens.next().unwrap();
    let mut outgoing = vec![Vec::new(); vertices];
    for _ in 0..edges {
        let from = tokens.next().unwrap();
        let to = tokens.next().unwrap();
        outgoing[from].push(to);
    }

    let mut output = String::new();
    let walk = |start: usize| {
        let mut reachable = vec![false; vertices];
        let mut pending = vec![start];
        reachable[start] = true;
        while let Some(vertex) = pending.pop() {
            for &next in &outgoing[vertex] {
                if !reachable[next] {
                    reachable[next] = true;
                    pending.push(next);
                }
            }
        }
        reachable
    };
    for start in tokens.by_ref().take(set_queries) {
        let reachable = walk(start);
        let mut ordered = reachable.iter().enumerate().filter(|&(_, found)| *found);
        write!(output, "{}", ordered.next().unwrap().0).unwrap();
        for (vertex, _) in ordered {
            write!(output, ",{vertex}").unwrap();
        }
        output.push('\n');
    }
    for _ in 0..endpoint_queries {
        let start = tokens.next().unwrap();
        let end = tokens.next().unwrap();
        writeln!(output, "{}", walk(start)[end]).unwrap();
    }
    output
}
