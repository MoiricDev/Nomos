mod extended;

use serde::Serialize;
use serde_json::{Value, json};
use std::collections::VecDeque;

type Grid = Vec<Vec<u8>>;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "operator", rename_all = "snake_case")]
enum Rule {
    Transform {
        orientation: u8,
        palette: [u8; 10],
    },
    Crop {
        color: Option<u8>,
    },
    Mask {
        color: u8,
        keep: bool,
    },
    Components {
        source: u8,
        largest: bool,
    },
    FillBox {
        source: u8,
        target: u8,
        border: bool,
    },
    Project {
        source: u8,
        target: u8,
        direction: u8,
    },
    Divider {
        source: u8,
        keep_start: bool,
        horizontal: bool,
    },
    Count {
        source: u8,
        target: u8,
        vertical: bool,
        components: bool,
    },
    Scale {
        factor: usize,
    },
    Extended {
        refiner: extended::Extended,
    },
}

fn grid(value: &Value) -> Option<Grid> {
    let value = value.get("rows").unwrap_or(value);
    let grid: Grid = serde_json::from_value(value.clone()).ok()?;
    let width = grid.first()?.len();
    (grid.len() <= 30
        && (1..=30).contains(&width)
        && grid
            .iter()
            .all(|row| row.len() == width && row.iter().all(|&pixel| pixel < 10)))
    .then_some(grid)
}

const IDENTITY: [u8; 10] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];

fn rotate(input: &Grid, orientation: u8) -> Grid {
    let mut shape = input.clone();
    if orientation >= 4 {
        for row in &mut shape {
            row.reverse();
        }
    }
    for _ in 0..orientation % 4 {
        shape = (0..shape[0].len())
            .map(|x| shape.iter().rev().map(|row| row[x]).collect())
            .collect();
    }
    shape
}

fn bounding_box(grid: &Grid, color: Option<u8>) -> Option<(usize, usize, usize, usize)> {
    let mut points = grid.iter().enumerate().flat_map(|(y, row)| {
        row.iter()
            .enumerate()
            .filter(move |&(_, &c)| color.map_or(c != 0, |target| c == target))
            .map(move |(x, _)| (y, x))
    });
    let (y, x) = points.next()?;
    Some(
        points.fold((y, y, x, x), |(top, bottom, left, right), (y, x)| {
            (top.min(y), bottom.max(y), left.min(x), right.max(x))
        }),
    )
}

fn components(grid: &Grid, color: u8) -> Vec<Vec<(usize, usize)>> {
    let width = grid[0].len();
    let height = grid.len();
    let mut done = vec![vec![false; width]; height];
    let mut groups = Vec::new();
    for y in 0..height {
        for x in 0..width {
            if done[y][x] || grid[y][x] != color {
                continue;
            }
            done[y][x] = true;
            let mut cells = vec![(y, x)];
            let mut queue = VecDeque::from([(y, x)]);
            while let Some((y, x)) = queue.pop_front() {
                for (dy, dx) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let Some(ny) = y.checked_add_signed(dy).filter(|&n| n < height) else {
                        continue;
                    };
                    let Some(nx) = x.checked_add_signed(dx).filter(|&n| n < width) else {
                        continue;
                    };
                    if !done[ny][nx] && grid[ny][nx] == color {
                        done[ny][nx] = true;
                        queue.push_back((ny, nx));
                        cells.push((ny, nx));
                    }
                }
            }
            groups.push(cells);
        }
    }
    groups
}

impl Rule {
    fn execute(&self, input: &Grid) -> Option<Grid> {
        let mut output = input.clone();
        let height = input.len();
        let width = input[0].len();
        match *self {
            Self::Extended { ref refiner } => return refiner.execute(input),
            Self::Transform {
                orientation,
                palette,
            } => {
                output = rotate(input, orientation);
                for pixel in output.iter_mut().flatten() {
                    *pixel = palette[*pixel as usize];
                }
            }
            Self::Crop { color } => {
                let (top, bottom, left, right) = bounding_box(input, color)?;
                output = input[top..=bottom]
                    .iter()
                    .map(|row| row[left..=right].to_vec())
                    .collect();
            }
            Self::Mask { color, keep } => {
                for pixel in output.iter_mut().flatten() {
                    if (*pixel == color) != keep {
                        *pixel = 0;
                    }
                }
            }
            Self::Components { source, largest } => {
                let groups = components(input, source);
                let size = if largest {
                    groups.iter().map(Vec::len).max()?
                } else {
                    groups.iter().map(Vec::len).min()?
                };
                for cells in groups.iter().filter(|cells| cells.len() != size) {
                    for &(y, x) in cells {
                        output[y][x] = 0;
                    }
                }
            }
            Self::FillBox {
                source,
                target,
                border,
            } => {
                let (top, bottom, left, right) = bounding_box(input, Some(source))?;
                for (y, row) in output.iter_mut().enumerate().take(bottom + 1).skip(top) {
                    for (x, pixel) in row.iter_mut().enumerate().take(right + 1).skip(left) {
                        if *pixel == 0
                            && (!border || y == top || y == bottom || x == left || x == right)
                        {
                            *pixel = target;
                        }
                    }
                }
            }
            Self::Project {
                source,
                target,
                direction,
            } => {
                let (dy, dx) = [(-1, 0), (1, 0), (0, -1), (0, 1)][direction as usize];
                for (y, row) in input.iter().enumerate() {
                    for (x, &pixel) in row.iter().enumerate() {
                        if pixel != source {
                            continue;
                        }
                        let (mut y, mut x) = (y as isize + dy, x as isize + dx);
                        while 0 <= y && y < height as isize && 0 <= x && x < width as isize {
                            if input[y as usize][x as usize] != 0 {
                                break;
                            }
                            output[y as usize][x as usize] = target;
                            y += dy;
                            x += dx;
                        }
                    }
                }
            }
            Self::Divider {
                source,
                keep_start,
                horizontal,
            } => {
                let split = if horizontal {
                    input
                        .iter()
                        .position(|row| row.iter().all(|&pixel| pixel == source))?
                } else {
                    (0..width).find(|&x| input.iter().all(|row| row[x] == source))?
                };
                for (y, row) in output.iter_mut().enumerate() {
                    for (x, pixel) in row.iter_mut().enumerate() {
                        let coordinate = if horizontal { y } else { x };
                        if if keep_start {
                            coordinate > split
                        } else {
                            coordinate < split
                        } {
                            *pixel = 0;
                        }
                    }
                }
            }
            Self::Count {
                source,
                target,
                vertical,
                components: by_component,
            } => {
                let number = if by_component {
                    components(input, source).len()
                } else {
                    input.iter().flatten().filter(|&&c| c == source).count()
                };
                if !(1..=30).contains(&number) {
                    return None;
                }
                output = if vertical {
                    vec![vec![target]; number]
                } else {
                    vec![vec![target; number]]
                };
            }
            Self::Scale { factor } => {
                if width * factor > 30 || height * factor > 30 {
                    return None;
                }
                output = input
                    .iter()
                    .flat_map(|row| {
                        let row: Vec<_> = row
                            .iter()
                            .flat_map(|color| std::iter::repeat_n(*color, factor))
                            .collect();
                        std::iter::repeat_n(row, factor)
                    })
                    .collect();
            }
        }
        Some(output)
    }
}

fn palette(examples: &[(Grid, Grid)], orientation: u8) -> Option<[u8; 10]> {
    let mut observed = [None; 10];
    for (input, output) in examples {
        let transformed = rotate(input, orientation);
        if transformed.len() != output.len() || transformed[0].len() != output[0].len() {
            return None;
        }
        for (&a, &b) in transformed.iter().flatten().zip(output.iter().flatten()) {
            let known = observed[a as usize].get_or_insert(b);
            if *known != b {
                return None;
            }
        }
    }
    Some(IDENTITY.map(|c| observed[c as usize].unwrap_or(c)))
}

fn rules(examples: &[(Grid, Grid)]) -> Vec<Rule> {
    let mut options = vec![Rule::Transform {
        orientation: 0,
        palette: IDENTITY,
    }];
    for orientation in 0..8 {
        if let Some(palette) = palette(examples, orientation) {
            options.push(Rule::Transform {
                orientation,
                palette,
            });
        }
    }
    options.extend([
        Rule::Crop { color: None },
        Rule::Scale { factor: 2 },
        Rule::Scale { factor: 3 },
    ]);
    let mut sources = [false; 10];
    let mut targets = [false; 10];
    for (input, output) in examples {
        for &color in input.iter().flatten() {
            sources[color as usize] = true;
        }
        for &color in output.iter().flatten() {
            targets[color as usize] = true;
        }
    }
    for source in (1..10).filter(|&c| sources[c]) {
        let source = source as u8;
        options.extend([
            Rule::Crop {
                color: Some(source),
            },
            Rule::Mask {
                color: source,
                keep: true,
            },
            Rule::Mask {
                color: source,
                keep: false,
            },
            Rule::Components {
                source,
                largest: true,
            },
            Rule::Components {
                source,
                largest: false,
            },
        ]);
        for horizontal in [true, false] {
            for keep_start in [true, false] {
                options.push(Rule::Divider {
                    source,
                    keep_start,
                    horizontal,
                });
            }
        }
        for target in (1..10).filter(|&c| targets[c]) {
            let target = target as u8;
            for border in [false, true] {
                options.push(Rule::FillBox {
                    source,
                    target,
                    border,
                });
            }
            for direction in 0..4 {
                options.push(Rule::Project {
                    source,
                    target,
                    direction,
                });
            }
            for vertical in [false, true] {
                for components in [false, true] {
                    options.push(Rule::Count {
                        source,
                        target,
                        vertical,
                        components,
                    });
                }
            }
        }
    }
    options.extend(
        extended::library(examples)
            .into_iter()
            .map(|refiner| Rule::Extended { refiner }),
    );
    options
}

fn direct(examples: &[(Grid, Grid)], query: &Grid, general: bool) -> Grid {
    if general && let Some(map) = palette(examples, 0) {
        return query
            .iter()
            .map(|row| row.iter().map(|&pixel| map[pixel as usize]).collect())
            .collect();
    }
    let best = examples
        .iter()
        .filter(|(prior, _)| prior.len() == query.len() && prior[0].len() == query[0].len())
        .max_by_key(|(prior, _)| {
            prior
                .iter()
                .flatten()
                .zip(query.iter().flatten())
                .filter(|(a, b)| a == b)
                .count()
        });
    let Some((prior, output)) = best else {
        return query.clone();
    };
    if prior == query || prior.len() != output.len() || prior[0].len() != output[0].len() {
        return output.clone();
    }
    prior
        .iter()
        .zip(output)
        .zip(query)
        .map(|((old_in, old_out), new_in)| {
            old_in
                .iter()
                .zip(old_out)
                .zip(new_in)
                .map(|((&a, &b), &c)| if a == c { b } else { c })
                .collect()
        })
        .collect()
}

pub fn solve(evidence: &Value, on: bool, general: bool) -> Option<(Value, Value)> {
    let demonstrations = evidence
        .get("train")
        .or_else(|| evidence.get("demonstrations"))?
        .as_array()?;
    let tests = evidence
        .get("test")
        .or_else(|| evidence.get("queries"))?
        .as_array()?;
    if !(1..=4).contains(&demonstrations.len()) || tests.len() != 3 {
        return None;
    }
    let examples: Vec<_> = demonstrations
        .iter()
        .map(|pair| Some((grid(pair.get("input")?)?, grid(pair.get("output")?)?)))
        .collect::<Option<_>>()?;
    let queries: Vec<_> = tests.iter().map(grid).collect::<Option<_>>()?;
    if !on {
        return Some((
            Value::Null,
            json!(
                queries
                    .iter()
                    .map(|input| direct(&examples, input, general))
                    .collect::<Vec<_>>()
            ),
        ));
    }
    let rule = rules(&examples).into_iter().find(|rule| {
        examples
            .iter()
            .all(|(input, output)| rule.execute(input).as_ref() == Some(output))
    })?;
    let outputs = queries
        .iter()
        .map(|input| rule.execute(input))
        .collect::<Option<Vec<_>>>();
    Some((json!(rule), json!(outputs)))
}
