//! Check the diagnostic assumptions before putting a learned representation on trial.
fn main() {
    let domain: Vec<(i32, i32)> =
        (-4..=4).flat_map(|x| (-4..=4).map(move |y| (x, y))).collect();
    let behavior = |program: fn(i32, i32) -> i32| -> Vec<i32> {
        domain.iter().map(|&(x, y)| program(x, y)).collect()
    };
    let positive = behavior(|x, _| i32::from(x > 0));
    let rewritten = behavior(|x, _| i32::from(0 < x));
    let inclusive = behavior(|x, _| i32::from(x >= 0));
    assert_eq!(positive, rewritten);
    let witnesses: Vec<_> = domain.iter().zip(positive.iter().zip(&inclusive))
        .filter_map(|(&inputs, (a, b))| (a != b).then_some(inputs)).collect();
    assert_eq!(witnesses, (-4..=4).map(|y| (0, y)).collect::<Vec<_>>());
    let plus = behavior(|x, y| x + y);
    let minus = behavior(|x, y| x - y);
    let swapped = behavior(|x, y| y + x);
    assert_eq!(plus, swapped);
    let four_visible_examples = [(-2, 0), (-1, 0), (1, 0), (2, 0)];
    for input in four_visible_examples {
        let i = domain.iter().position(|&pair| pair == input).unwrap();
        assert_eq!(plus[i], minus[i]);
    }
    let hidden_witness = domain.iter().position(|&pair| pair == (0, 1)).unwrap();
    assert_eq!((plus[hidden_witness], minus[hidden_witness]), (1, -1));
    println!(r#"{{"domain_pairs":81,"equivalent_rewrite_disagreements":0,"boundary_witnesses":9,"public_trace_agreements":4,"witness":[0,1],"witness_outputs":[1,-1]}}"#);
}
