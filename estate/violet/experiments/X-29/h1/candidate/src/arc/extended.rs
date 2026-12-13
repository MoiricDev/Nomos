use std::collections::VecDeque;

use serde::Serialize;

use super::Grid;

type Cell = (usize, usize);

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Key {
    Top,
    Bottom,
    Left,
    Right,
    Area,
    Width,
    Height,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Extended {
    Select {
        diagonal: bool,
        key: Key,
        largest: bool,
        crop: bool,
    },
    Rectangles {
        diagonal: bool,
        preserve_filled: bool,
    },
    Count {
        diagonal: bool,
        width: usize,
        color: u8,
    },
    Tile {
        vertical: bool,
        times: usize,
    },
    Line {
        horizontal: bool,
        keep_start: bool,
        move_toward: bool,
    },
    Stripe {
        horizontal: bool,
    },
    Fill {
        placement: Placement,
        color: u8,
    },
    Ray {
        direction: usize,
        diagonal: bool,
    },
    Pack {
        diagonal: bool,
        vertical: bool,
        key: Key,
        gap: usize,
    },
    CompletePeriod {
        horizontal: bool,
        period: usize,
    },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Placement {
    Center,
    All,
    Vertical,
    Horizontal,
}

#[derive(Clone)]
struct Object {
    color: u8,
    cells: Vec<Cell>,
    top: usize,
    bottom: usize,
    left: usize,
    right: usize,
}

impl Object {
    fn add(&mut self, cell: Cell) {
        self.cells.push(cell);
        self.top = self.top.min(cell.0);
        self.bottom = self.bottom.max(cell.0);
        self.left = self.left.min(cell.1);
        self.right = self.right.max(cell.1);
    }

    fn key(&self, key: Key) -> usize {
        match key {
            Key::Top => self.top,
            Key::Bottom => self.bottom,
            Key::Left => self.left,
            Key::Right => self.right,
            Key::Area => self.cells.len(),
            Key::Width => self.right - self.left + 1,
            Key::Height => self.bottom - self.top + 1,
        }
    }

    fn crop(&self) -> Grid {
        let mut output = vec![vec![0; self.key(Key::Width)]; self.key(Key::Height)];
        for &(y, x) in &self.cells {
            output[y - self.top][x - self.left] = self.color;
        }
        output
    }
}

fn objects(input: &Grid, diagonal: bool, background: bool) -> Vec<Object> {
    let (h, w) = (input.len(), input[0].len());
    let mut done = vec![vec![false; w]; h];
    let mut output = Vec::new();
    let neighbors = [
        (0, 1),
        (0, -1),
        (1, 0),
        (-1, 0),
        (1, 1),
        (-1, -1),
        (1, -1),
        (-1, 1),
    ];
    let neighbors = &neighbors[..if diagonal { 8 } else { 4 }];
    for y in 0..h {
        for x in 0..w {
            let color = input[y][x];
            if (color == 0) != background || done[y][x] {
                continue;
            }
            let mut object = Object {
                color,
                cells: Vec::new(),
                top: y,
                bottom: y,
                left: x,
                right: x,
            };
            let mut frontier = VecDeque::from([(y, x)]);
            done[y][x] = true;
            while let Some(cell) = frontier.pop_front() {
                object.add(cell);
                for &(dy, dx) in neighbors {
                    let Some(ny) = cell.0.checked_add_signed(dy).filter(|&n| n < h) else {
                        continue;
                    };
                    let Some(nx) = cell.1.checked_add_signed(dx).filter(|&n| n < w) else {
                        continue;
                    };
                    if !done[ny][nx] && input[ny][nx] == color {
                        done[ny][nx] = true;
                        frontier.push_back((ny, nx));
                    }
                }
            }
            output.push(object);
        }
    }
    output
}

fn retain(input: &Grid, objects: impl Iterator<Item = Object>) -> Grid {
    let mut answer = vec![vec![0; input[0].len()]; input.len()];
    for object in objects {
        for (y, x) in object.cells {
            answer[y][x] = object.color;
        }
    }
    answer
}

fn transpose(grid: &Grid) -> Grid {
    (0..grid[0].len())
        .map(|x| grid.iter().map(|row| row[x]).collect())
        .collect()
}

fn action_on_axis(
    input: &Grid,
    horizontal: bool,
    operation: impl FnOnce(Grid) -> Option<Grid>,
) -> Option<Grid> {
    let oriented = if horizontal {
        input.clone()
    } else {
        transpose(input)
    };
    let output = operation(oriented)?;
    Some(if horizontal {
        output
    } else {
        transpose(&output)
    })
}

impl Extended {
    pub(super) fn execute(&self, input: &Grid) -> Option<Grid> {
        let (h, w) = (input.len(), input[0].len());
        match *self {
            Self::Select {
                diagonal,
                key,
                largest,
                crop,
            } => {
                let objects = objects(input, diagonal, false);
                let edge = if largest {
                    objects.iter().map(|o| o.key(key)).max()?
                } else {
                    objects.iter().map(|o| o.key(key)).min()?
                };
                let mut selected = objects.into_iter().filter(|o| o.key(key) == edge);
                if crop {
                    let chosen = selected.next()?;
                    if selected.next().is_some() {
                        return None;
                    }
                    Some(chosen.crop())
                } else {
                    Some(retain(input, selected))
                }
            }
            Self::Rectangles {
                diagonal,
                preserve_filled,
            } => Some(retain(
                input,
                objects(input, diagonal, false).into_iter().filter(|o| {
                    (o.cells.len() == o.key(Key::Width) * o.key(Key::Height)) == preserve_filled
                }),
            )),
            Self::Count {
                diagonal,
                width,
                color,
            } => {
                let count = objects(input, diagonal, false).len();
                if count > width {
                    return None;
                }
                let mut row = vec![0; width];
                row[..count].fill(color);
                Some(vec![row])
            }
            Self::Tile { vertical, times } => {
                if (if vertical { h } else { w }) * times > 30 {
                    return None;
                }
                Some(if vertical {
                    (0..times).flat_map(|_| input.iter().cloned()).collect()
                } else {
                    input.iter().map(|row| row.repeat(times)).collect()
                })
            }
            Self::Line {
                horizontal,
                keep_start,
                move_toward,
            } => action_on_axis(input, horizontal, |oriented| {
                let mut dividers = oriented
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row[0] != 0 && row.iter().all(|&c| c == row[0]));
                let (index, divider) = dividers.next()?;
                if dividers.next().is_some() {
                    return None;
                }
                let divider = divider.clone();
                let mut output = oriented.clone();
                if move_toward {
                    let mut mobile = oriented;
                    mobile[index].fill(0);
                    let objects = objects(&mobile, false, false);
                    let width = output[0].len();
                    let height = output.len();
                    output = vec![vec![0; width]; height];
                    output[index] = divider;
                    for object in objects {
                        if object.top < index && object.bottom >= index {
                            return None;
                        }
                        let shift = if object.bottom < index {
                            index as isize - object.bottom as isize - 1
                        } else {
                            index as isize - object.top as isize + 1
                        };
                        for (y, x) in object.cells {
                            let ny = y.checked_add_signed(shift).filter(|&n| n < height)?;
                            if output[ny][x] != 0 {
                                return None;
                            }
                            output[ny][x] = object.color;
                        }
                    }
                } else {
                    for (y, row) in output.iter_mut().enumerate() {
                        if (keep_start && y > index) || (!keep_start && y < index) {
                            row.fill(0);
                        }
                    }
                }
                Some(output)
            }),
            Self::Stripe { horizontal } => action_on_axis(input, horizontal, |mut output| {
                for row in &mut output {
                    let mut counts = [0; 10];
                    for &value in row.iter() {
                        counts[value as usize] += 1;
                    }
                    let mode =
                        (0..10).max_by_key(|&color| (counts[color], std::cmp::Reverse(color)))?;
                    row.fill(mode as u8);
                }
                Some(output)
            }),
            Self::Fill { placement, color } => {
                let mut output = input.clone();
                let interior = objects(input, false, true)
                    .into_iter()
                    .filter(|o| o.top > 0 && o.left > 0 && o.bottom + 1 < h && o.right + 1 < w);
                for object in interior {
                    let middle_y = (object.top + object.bottom) / 2;
                    let middle_x = (object.left + object.right) / 2;
                    for (y, x) in object.cells {
                        let paint = match placement {
                            Placement::Center => y == middle_y && x == middle_x,
                            Placement::All => true,
                            Placement::Vertical => x == middle_x,
                            Placement::Horizontal => y == middle_y,
                        };
                        if paint {
                            output[y][x] = color;
                        }
                    }
                }
                Some(output)
            }
            Self::Ray {
                direction,
                diagonal,
            } => {
                let mut output = input.clone();
                let (dy, dx) = [(-1, 0), (1, 0), (0, -1), (0, 1)][direction];
                for object in objects(input, diagonal, false) {
                    let (mut y, mut x) = match direction {
                        0 => (object.top, (object.left + object.right) / 2),
                        1 => (object.bottom, (object.left + object.right) / 2),
                        2 => ((object.top + object.bottom) / 2, object.left),
                        _ => ((object.top + object.bottom) / 2, object.right),
                    };
                    while let (Some(ny), Some(nx)) = (
                        y.checked_add_signed(dy).filter(|&n| n < h),
                        x.checked_add_signed(dx).filter(|&n| n < w),
                    ) {
                        if output[ny][nx] != 0 {
                            break;
                        }
                        output[ny][nx] = object.color;
                        y = ny;
                        x = nx;
                    }
                }
                Some(output)
            }
            Self::Pack {
                diagonal,
                vertical,
                key,
                gap,
            } => {
                let mut objects = objects(input, diagonal, false);
                let mut cursor = objects
                    .iter()
                    .map(|o| if vertical { o.top } else { o.left })
                    .min()?;
                objects.sort_by_key(|o| o.key(key));
                let mut output = vec![vec![0; w]; h];
                for object in objects {
                    for &(y, x) in &object.cells {
                        let ny = if vertical { cursor + y - object.top } else { y };
                        let nx = if vertical {
                            x
                        } else {
                            cursor + x - object.left
                        };
                        if ny >= h || nx >= w || output[ny][nx] != 0 {
                            return None;
                        }
                        output[ny][nx] = object.color;
                    }
                    cursor += gap
                        + if vertical {
                            object.key(Key::Height)
                        } else {
                            object.key(Key::Width)
                        };
                }
                Some(output)
            }
            Self::CompletePeriod { horizontal, period } => {
                action_on_axis(input, horizontal, |mut oriented| {
                    let (_, _, left, right) = super::bounding_box(&oriented, None)?;
                    if right + 1 - left <= period {
                        return None;
                    }
                    for row in &mut oriented {
                        let mut residue = vec![0; period];
                        for x in left..=right {
                            let previous = &mut residue[(x - left) % period];
                            if row[x] == 0 {
                                continue;
                            }
                            if *previous != 0 && *previous != row[x] {
                                return None;
                            }
                            *previous = row[x];
                        }
                        for x in left..=right {
                            row[x] = residue[(x - left) % period];
                        }
                    }
                    Some(oriented)
                })
            }
        }
    }
}

pub(super) fn library(examples: &[(Grid, Grid)]) -> Vec<Extended> {
    let first = &examples[0].1;
    let colors: Vec<u8> = (1..=9)
        .filter(|color| first.iter().flatten().any(|c| c == color))
        .collect();
    let mut options = Vec::new();
    for horizontal in [true, false] {
        for keep_start in [true, false] {
            options.push(Extended::Line {
                horizontal,
                keep_start,
                move_toward: false,
            });
        }
        options.push(Extended::Line {
            horizontal,
            keep_start: false,
            move_toward: true,
        });
        options.push(Extended::Stripe { horizontal });
        for times in [2, 3] {
            options.push(Extended::Tile {
                vertical: !horizontal,
                times,
            });
        }
        for period in 2..=8 {
            options.push(Extended::CompletePeriod { horizontal, period });
        }
    }
    for diagonal in [false, true] {
        for key in [
            Key::Top,
            Key::Bottom,
            Key::Left,
            Key::Right,
            Key::Area,
            Key::Width,
            Key::Height,
        ] {
            for largest in [true, false] {
                for crop in [true, false] {
                    options.push(Extended::Select {
                        diagonal,
                        key,
                        largest,
                        crop,
                    });
                }
            }
        }
        for preserve_filled in [true, false] {
            options.push(Extended::Rectangles {
                diagonal,
                preserve_filled,
            });
        }
        for direction in 0..4 {
            options.push(Extended::Ray {
                direction,
                diagonal,
            });
        }
        for vertical in [false, true] {
            for key in [Key::Width, Key::Height, Key::Area] {
                for gap in 0..=2 {
                    options.push(Extended::Pack {
                        diagonal,
                        vertical,
                        key,
                        gap,
                    });
                }
            }
        }
        if first.len() == 1 {
            for &color in &colors {
                options.push(Extended::Count {
                    diagonal,
                    width: first[0].len(),
                    color,
                });
            }
        }
    }
    for color in colors {
        for placement in [
            Placement::Center,
            Placement::All,
            Placement::Vertical,
            Placement::Horizontal,
        ] {
            options.push(Extended::Fill { placement, color });
        }
    }
    debug_assert!(options.len() <= 200);
    options
}
