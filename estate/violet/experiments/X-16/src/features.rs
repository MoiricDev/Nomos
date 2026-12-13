use std::collections::BTreeMap;

use crate::case::{Slot, bit};

pub type Features = BTreeMap<String, i8>;

pub fn context(slot: &Slot) -> String {
    let [first, second] = slot.canonical_choices();
    format!(
        "{}|{}|{}|{}|{}",
        slot.kind,
        slot.path.len(),
        slot.parent,
        first,
        second
    )
}

fn unary(slot: &Slot) -> [String; 5] {
    let [first, second] = slot.canonical_choices();
    [
        format!("U|type|{}", slot.kind),
        format!("U|depth|{}", slot.path.len()),
        format!("U|parent|{}", slot.parent),
        format!("U|choices|{first}|{second}"),
        format!("U|context|{}", context(slot)),
    ]
}

fn pair(a: &Slot, b: &Slot) -> String {
    let shared = a
        .path
        .iter()
        .zip(&b.path)
        .take_while(|(a, b)| a == b)
        .count();
    let distance = (a.path.len() + b.path.len() - 2 * shared).min(3);
    let (left, right, nesting) = if shared == a.path.len() {
        (a.kind, b.kind, "ancestor")
    } else if shared == b.path.len() {
        (b.kind, a.kind, "ancestor")
    } else {
        let [left, right] = if a.kind <= b.kind {
            [a.kind, b.kind]
        } else {
            [b.kind, a.kind]
        };
        (
            left,
            right,
            if distance == 2 {
                "siblings"
            } else {
                "disjoint"
            },
        )
    };
    format!("P|{left}|{right}|{nesting}|{distance}")
}

pub struct Design {
    unary: Vec<[String; 5]>,
    pairs: Vec<(usize, usize, String)>,
}

impl Design {
    pub fn new(slots: &[Slot], interactions: bool) -> Self {
        let unary = slots.iter().map(unary).collect();
        let mut pairs = Vec::new();
        if interactions {
            for (index, slot) in slots.iter().enumerate() {
                for (other, other_slot) in slots.iter().enumerate().skip(index + 1) {
                    pairs.push((index, other, pair(slot, other_slot)));
                }
            }
        }
        Self { unary, pairs }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.unary
            .iter()
            .flatten()
            .map(String::as_str)
            .chain(self.pairs.iter().map(|(_, _, name)| name.as_str()))
    }

    pub fn features(&self, slots: &[Slot], mask: usize) -> Features {
        let spins = slots
            .iter()
            .enumerate()
            .map(|(slot, choice)| choice.spin(bit(mask, slots.len(), slot)))
            .collect::<Vec<_>>();
        let mut features = Features::new();
        for (keys, &spin) in self.unary.iter().zip(&spins) {
            for key in keys {
                *features.entry(key.clone()).or_default() += spin;
            }
        }
        for (i, j, key) in &self.pairs {
            *features.entry(key.clone()).or_default() += spins[*i] * spins[*j];
        }
        features.retain(|_, value| *value != 0);
        features
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relisted_alternatives_preserve_features_of_the_same_rendering() {
        let slots = [
            Slot {
                kind: "arithmetic",
                path: vec![],
                parent: "root".into(),
                alternatives: ["+".into(), "-".into()],
            },
            Slot {
                kind: "value",
                path: vec![0],
                parent: "[+,-]".into(),
                alternatives: ["x".into(), "y".into()],
            },
            Slot {
                kind: "comparison",
                path: vec![1, 0],
                parent: "if".into(),
                alternatives: ["<".into(), ">=".into()],
            },
        ];
        let mut relisted = slots.clone();
        relisted[1].alternatives.swap(0, 1);
        for mask in 0..8 {
            assert_eq!(
                Design::new(&slots, true).features(&slots, mask),
                Design::new(&relisted, true).features(&relisted, mask ^ 0b010),
            );
        }
    }
}
