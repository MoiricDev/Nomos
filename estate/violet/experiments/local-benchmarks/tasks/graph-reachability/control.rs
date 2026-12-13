fn solve(input: &str) -> String {
    let mut tokens = input.split_ascii_whitespace().map(|token| token.parse::<usize>().unwrap());
    tokens.next().unwrap();
    let edges = tokens.next().unwrap();
    let sets = tokens.next().unwrap();
    let endpoints = tokens.next().unwrap();
    let mut queries = tokens.skip(edges * 2);
    let mut output = String::new();
    for start in queries.by_ref().take(sets) {
        output.push_str(&format!("{start}\n"));
    }
    for _ in 0..endpoints {
        let start = queries.next().unwrap();
        let end = queries.next().unwrap();
        output.push_str(if start == end { "true\n" } else { "false\n" });
    }
    output
}
