//! Read frozen predictions and independently apply each proposed edit.
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
};

#[derive(Clone, Copy, Debug, Ord, PartialEq, PartialOrd, Eq)]
enum Op {
    Insert,
    Substitute,
    Delete,
}

impl Op {
    fn parse(value: &str) -> Self {
        match value {
            "ins" => Self::Insert,
            "sub" => Self::Substitute,
            "del" => Self::Delete,
            _ => panic!("unknown operation {value}"),
        }
    }
}

fn tokens(line: &str) -> Vec<i32> {
    line.split(',')
        .map(|value| value.parse().unwrap())
        .collect()
}

fn apply(input: &[i32], op: Op, position: usize, token: i32) -> Vec<i32> {
    assert!(position < input.len());
    let ordinary = (2..1024).contains(&token);
    let mut output = input.to_vec();
    match op {
        Op::Insert => {
            assert!(ordinary);
            output.insert(position + 1, token);
        }
        Op::Substitute => {
            assert!(position > 0 && ordinary && input[position] != token);
            output[position] = token;
        }
        Op::Delete => {
            assert!(position > 0 && token == -1);
            output.remove(position);
        }
    }
    output
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let targets = fs::read_to_string(&args[1]).unwrap();
    let predictions = fs::read_to_string(&args[2]).unwrap();
    let arms = ["full", "swap", "bigram"];
    let mut grouped = BTreeMap::new();
    for row in predictions.lines() {
        let [id, arm, rank, op, position, token]: [&str; 6] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        assert!(arms.contains(&arm));
        let edits: &mut Vec<(Op, usize, i32)> = grouped.entry((id, arm)).or_default();
        assert_eq!(rank.parse::<usize>().unwrap(), edits.len() + 1);
        edits.push((
            Op::parse(op),
            position.parse().unwrap(),
            token.parse().unwrap(),
        ));
    }

    assert_eq!(targets.lines().count(), 18);
    println!("id\ttrue_operation\tarm\ttop1\ttop5\ttop1_type");
    for row in targets.lines() {
        let [id, operation, source, target]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let (source, target) = (tokens(source), tokens(target));
        let known_op = Op::parse(operation);
        assert_eq!(target.len(), 128);
        assert_eq!(source[0], 1);
        assert_eq!(target[0], 1);
        assert_ne!(source, target);
        let length_difference = target.len() as isize - source.len() as isize;
        assert_eq!(
            length_difference,
            match known_op {
                Op::Insert => 1,
                Op::Substitute => 0,
                Op::Delete => -1,
            }
        );
        for arm in arms {
            let actions = grouped.remove(&(id, arm)).expect("missing case or arm");
            assert_eq!(actions.len(), 5);
            assert_eq!(actions.iter().collect::<BTreeSet<_>>().len(), 5);
            let hit: Vec<_> = actions
                .iter()
                .map(|&(op, position, token)| apply(&source, op, position, token) == target)
                .collect();
            println!(
                "{id}\t{operation}\t{arm}\t{}\t{}\t{}",
                u8::from(hit[0]),
                u8::from(hit.iter().any(|&passed| passed)),
                u8::from(actions[0].0 == known_op),
            );
        }
    }
    assert!(grouped.is_empty());
}
