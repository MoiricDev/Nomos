//! Boolean AST builders for the 3 `X-17` fresh probe families (`<= 350` LOC).
#![forbid(unsafe_code)]

#[derive(Clone, Copy)]
pub(super) enum Cmp {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Copy)]
pub(super) enum Var {
    A,
    B,
}

#[derive(Clone)]
pub(super) enum Expr {
    Flag,
    Cmp(Var, Cmp, i64),
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
}

impl Expr {
    pub(super) fn eval(&self, a: i64, b: i64, flag: bool) -> bool {
        match self {
            Self::Flag => flag,
            Self::Cmp(v, op, rhs) => {
                let lhs = match v {
                    Var::A => a,
                    Var::B => b,
                };
                match op {
                    Cmp::Eq => lhs == *rhs,
                    Cmp::Lt => lhs < *rhs,
                    Cmp::Le => lhs <= *rhs,
                    Cmp::Gt => lhs > *rhs,
                    Cmp::Ge => lhs >= *rhs,
                }
            }
            Self::Not(e) => !e.eval(a, b, flag),
            Self::And(l, r) => l.eval(a, b, flag) && r.eval(a, b, flag),
            Self::Or(l, r) => l.eval(a, b, flag) || r.eval(a, b, flag),
        }
    }

    pub(super) fn fmt_body(&self) -> String {
        match self {
            Self::Flag => "(flag)".into(),
            Self::Cmp(v, op, rhs) => {
                let vn = match v {
                    Var::A => "a",
                    Var::B => "b",
                };
                let on = match op {
                    Cmp::Eq => "==",
                    Cmp::Lt => "<",
                    Cmp::Le => "<=",
                    Cmp::Gt => ">",
                    Cmp::Ge => ">=",
                };
                format!("({vn} {on} {rhs})")
            }
            Self::Not(e) => format!("!{}", e.fmt_body()),
            Self::And(l, r) => format!("({} && {})", l.fmt_body(), r.fmt_body()),
            Self::Or(l, r) => format!("({} || {})", l.fmt_body(), r.fmt_body()),
        }
    }
}

fn cmp(v: Var, op: Cmp, k: i64) -> Expr {
    Expr::Cmp(v, op, k)
}
fn not(e: Expr) -> Expr {
    Expr::Not(Box::new(e))
}
fn and(l: Expr, r: Expr) -> Expr {
    Expr::And(Box::new(l), Box::new(r))
}
fn or(l: Expr, r: Expr) -> Expr {
    Expr::Or(Box::new(l), Box::new(r))
}
fn flg() -> Expr {
    Expr::Flag
}
fn coords_64(i: usize) -> (i64, i64) {
    let idx = i % 64;
    ((idx % 8) as i64 - 7, (idx / 8) as i64 + 1)
}

pub(super) fn fmt_fn(name: &str, expr: &Expr) -> String {
    format!(
        "pub fn {name}(a: i64, b: i64, flag: bool) -> bool {{ {} }}",
        expr.fmt_body()
    )
}

pub(super) fn build_comparator_boundary(i: usize, equal_bag: bool) -> (Expr, Expr, Expr) {
    let (t1, t2) = coords_64(i);
    if equal_bag {
        let c_t1 = and(not(cmp(Var::A, Cmp::Gt, t1)), not(cmp(Var::B, Cmp::Ge, t2)));
        let c_t2 = and(not(cmp(Var::A, Cmp::Ge, t1)), not(cmp(Var::B, Cmp::Gt, t2)));
        let anchor = or(and(flg(), c_t1), and(not(flg()), c_t2));
        let equiv = or(
            and(
                and(flg(), cmp(Var::A, Cmp::Le, t1)),
                cmp(Var::B, Cmp::Lt, t2),
            ),
            and(
                and(not(flg()), cmp(Var::A, Cmp::Lt, t1)),
                cmp(Var::B, Cmp::Le, t2),
            ),
        );
        let near = or(
            and(
                and(flg(), cmp(Var::A, Cmp::Lt, t1)),
                cmp(Var::B, Cmp::Le, t2),
            ),
            and(
                and(not(flg()), cmp(Var::A, Cmp::Le, t1)),
                cmp(Var::B, Cmp::Lt, t2),
            ),
        );
        (anchor, equiv, near)
    } else {
        let anchor = or(
            and(cmp(Var::A, Cmp::Le, t1), cmp(Var::B, Cmp::Lt, t2)),
            and(flg(), cmp(Var::B, Cmp::Eq, t2)),
        );
        let equiv = or(
            and(not(cmp(Var::A, Cmp::Gt, t1)), not(cmp(Var::B, Cmp::Ge, t2))),
            and(
                flg(),
                and(cmp(Var::B, Cmp::Ge, t2), cmp(Var::B, Cmp::Le, t2)),
            ),
        );
        let near = or(
            and(cmp(Var::A, Cmp::Lt, t1), cmp(Var::B, Cmp::Lt, t2)),
            and(flg(), cmp(Var::B, Cmp::Eq, t2)),
        );
        (anchor, equiv, near)
    }
}

pub(super) fn build_polarity_scope(i: usize, equal_bag: bool) -> (Expr, Expr, Expr) {
    let (t1, t2) = coords_64(i);
    if equal_bag {
        let p_a = and(cmp(Var::A, Cmp::Eq, t1), cmp(Var::B, Cmp::Eq, t2));
        let p_b = and(cmp(Var::A, Cmp::Eq, t2), cmp(Var::B, Cmp::Eq, t1));
        let a_eq = and(
            and(not(cmp(Var::A, Cmp::Lt, t1)), not(cmp(Var::A, Cmp::Gt, t1))),
            and(cmp(Var::B, Cmp::Ge, t2), cmp(Var::B, Cmp::Le, t2)),
        );
        let b_eq = and(
            and(not(cmp(Var::A, Cmp::Lt, t2)), not(cmp(Var::A, Cmp::Gt, t2))),
            and(cmp(Var::B, Cmp::Ge, t1), cmp(Var::B, Cmp::Le, t1)),
        );
        let anchor = or(and(flg(), a_eq), and(not(flg()), b_eq));
        let equiv = or(and(flg(), p_a.clone()), and(not(flg()), p_b.clone()));
        let near = or(and(not(flg()), p_a), and(flg(), p_b));
        (anchor, equiv, near)
    } else {
        let inner = and(cmp(Var::A, Cmp::Ge, t1), cmp(Var::B, Cmp::Le, t2));
        let anchor = and(
            or(cmp(Var::B, Cmp::Gt, t2 - 1), flg()),
            not(and(not(flg()), inner.clone())),
        );
        let equiv = and(
            or(not(cmp(Var::B, Cmp::Le, t2 - 1)), flg()),
            or(
                flg(),
                or(cmp(Var::A, Cmp::Lt, t1), cmp(Var::B, Cmp::Gt, t2)),
            ),
        );
        let near = and(
            or(cmp(Var::B, Cmp::Gt, t2 - 1), flg()),
            not(and(flg(), inner)),
        );
        (anchor, equiv, near)
    }
}

pub(super) fn build_cross_clause(i: usize, equal_bag: bool) -> (Expr, Expr, Expr) {
    let (t1, t2) = coords_64(i);
    if equal_bag {
        let anchor = and(
            and(not(cmp(Var::A, Cmp::Lt, t1)), not(cmp(Var::A, Cmp::Gt, t1))),
            and(not(not(cmp(Var::B, Cmp::Eq, t2))), flg()),
        );
        let equiv = or(
            and(
                and(flg(), cmp(Var::A, Cmp::Ge, t1)),
                and(cmp(Var::A, Cmp::Le, t1), cmp(Var::B, Cmp::Eq, t2)),
            ),
            and(
                cmp(Var::B, Cmp::Gt, t2),
                and(cmp(Var::A, Cmp::Eq, t1), cmp(Var::B, Cmp::Lt, t2)),
            ),
        );
        let near = or(
            and(
                and(flg(), cmp(Var::A, Cmp::Ge, t1)),
                and(cmp(Var::A, Cmp::Lt, t1), cmp(Var::B, Cmp::Eq, t2)),
            ),
            and(
                cmp(Var::B, Cmp::Gt, t2),
                and(cmp(Var::A, Cmp::Eq, t1), cmp(Var::B, Cmp::Le, t2)),
            ),
        );
        (anchor, equiv, near)
    } else {
        let anchor = or(
            and(
                cmp(Var::A, Cmp::Eq, t1),
                and(cmp(Var::B, Cmp::Le, t2), flg()),
            ),
            and(
                cmp(Var::A, Cmp::Gt, t1),
                and(cmp(Var::A, Cmp::Lt, t1), cmp(Var::B, Cmp::Eq, t2)),
            ),
        );
        let equiv = and(
            not(not(and(
                cmp(Var::A, Cmp::Ge, t1),
                not(cmp(Var::A, Cmp::Gt, t1)),
            ))),
            and(not(cmp(Var::B, Cmp::Gt, t2)), flg()),
        );
        let near = or(
            and(
                cmp(Var::A, Cmp::Eq, t1),
                and(cmp(Var::B, Cmp::Lt, t2), flg()),
            ),
            and(
                cmp(Var::A, Cmp::Gt, t1),
                and(cmp(Var::A, Cmp::Lt, t1), cmp(Var::B, Cmp::Eq, t2)),
            ),
        );
        (anchor, equiv, near)
    }
}
