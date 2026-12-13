use std::fmt;

#[derive(Clone, Copy)]
enum Operand {
    X,
    Y,
    Zero,
}

impl Operand {
    fn read(self, x: i32, y: i32) -> i32 {
        match self {
            Self::X => x,
            Self::Y => y,
            Self::Zero => 0,
        }
    }
}

impl fmt::Display for Operand {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::X => out.write_str("x"),
            Self::Y => out.write_str("y"),
            Self::Zero => out.write_str("0"),
        }
    }
}

#[derive(Clone, Copy)]
enum Operator {
    Greater,
    Less,
    GreaterEqual,
    Add,
    Subtract,
}

impl Operator {
    fn apply(self, a: i32, b: i32) -> i32 {
        match self {
            Self::Greater => i32::from(a > b),
            Self::Less => i32::from(a < b),
            Self::GreaterEqual => i32::from(a >= b),
            Self::Add => a + b,
            Self::Subtract => a - b,
        }
    }

    fn result_type(self) -> &'static str {
        match self {
            Self::Greater | Self::Less | Self::GreaterEqual => "bool",
            Self::Add | Self::Subtract => "i32",
        }
    }
}

impl fmt::Display for Operator {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Greater => out.write_str(">"),
            Self::Less => out.write_str("<"),
            Self::GreaterEqual => out.write_str(">="),
            Self::Add => out.write_str("+"),
            Self::Subtract => out.write_str("-"),
        }
    }
}

struct Expression(Operand, Operator, Operand);

const CASES: [(&str, Expression); 6] = {
    use Operand::*;
    use Operator::*;
    [
        ("positive", Expression(X, Greater, Zero)),
        ("reversed_positive", Expression(Zero, Less, X)),
        ("inclusive", Expression(X, GreaterEqual, Zero)),
        ("addition", Expression(X, Add, Y)),
        ("reversed_addition", Expression(Y, Add, X)),
        ("subtraction", Expression(X, Subtract, Y)),
    ]
};

fn main() {
    let mode = std::env::args().nth(1).expect("public or oracle");
    for (id, Expression(left, operator, right)) in CASES {
        match mode.as_str() {
            "public" => println!("{id}\t{left} {operator} {right}"),
            "oracle" => {
                let outcomes = (-4..=4)
                    .flat_map(|x| {
                        (-4..=4).map(move |y| operator.apply(left.read(x, y), right.read(x, y)))
                    })
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                println!("{id}\t{}\t{outcomes}", operator.result_type());
            }
            _ => panic!("expected public or oracle"),
        }
    }
}
