use std::cmp::Ordering;

const DOWNSCALE: usize = 4;
const PATCH_RADIUS: usize = 3;
const PATCH_WIDTH: usize = 2 * PATCH_RADIUS + 1;
const PATCH_AREA: u32 = (PATCH_WIDTH * PATCH_WIDTH) as u32;
const SEARCH_X: usize = 4;
const SEARCH_Y: usize = 6;
const SEARCH_WIDTH: usize = 2 * SEARCH_X + 1;
const SEARCH_HEIGHT: usize = 2 * SEARCH_Y + 1;
const TEXTURE_MAD: u32 = 8;
const MAX_MATCH_MAE: u32 = 18;
const MIN_STATIC_GAIN: u32 = 3;
const MIN_UNIQUE_GAIN: u32 = 1;

pub struct GrayFrame {
    width: usize,
    height: usize,
    samples: Vec<u8>,
}

impl GrayFrame {
    pub fn supports_extent(width: usize, height: usize) -> bool {
        width.div_ceil(DOWNSCALE) >= PATCH_WIDTH + 2 * SEARCH_X
            && height.div_ceil(DOWNSCALE) >= PATCH_WIDTH + 2 * SEARCH_Y
    }

    pub fn from_rgb(width: usize, height: usize, rgb: &[u8]) -> Self {
        let mut samples =
            Vec::with_capacity(width.div_ceil(DOWNSCALE) * height.div_ceil(DOWNSCALE));
        for y in (0..height).step_by(DOWNSCALE) {
            let bottom = (y + DOWNSCALE).min(height);
            for x in (0..width).step_by(DOWNSCALE) {
                let right = (x + DOWNSCALE).min(width);
                let mut sum = 0u32;
                for row in y..bottom {
                    let pixels = &rgb[3 * (row * width + x)..3 * (row * width + right)];
                    for pixel in pixels.chunks_exact(3) {
                        sum += 77 * u32::from(pixel[0])
                            + 150 * u32::from(pixel[1])
                            + 29 * u32::from(pixel[2]);
                    }
                }
                let divisor = 256 * ((bottom - y) * (right - x)) as u32;
                samples.push(((sum + divisor / 2) / divisor) as u8);
            }
        }
        Self {
            width: width.div_ceil(DOWNSCALE),
            height: height.div_ceil(DOWNSCALE),
            samples,
        }
    }

    fn patch_rows(&self, x: usize, y: usize) -> impl Iterator<Item = &[u8]> {
        (y - PATCH_RADIUS..=y + PATCH_RADIUS).map(move |row| {
            let start = row * self.width + x - PATCH_RADIUS;
            &self.samples[start..start + PATCH_WIDTH]
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Votes {
    pub down: u64,
    pub up: u64,
}

impl Votes {
    pub fn add(&mut self, other: Self) {
        self.down += other.down;
        self.up += other.up;
    }

    pub fn flipped(self) -> Self {
        Self {
            down: self.up,
            up: self.down,
        }
    }

    pub fn score(self) -> f64 {
        let total = self.down + self.up;
        if total == 0 {
            return 0.0;
        }
        (self.down as f64 - self.up as f64) / total as f64
    }

    pub fn direction(self) -> Option<u8> {
        match self.down.cmp(&self.up) {
            Ordering::Greater => Some(43),
            Ordering::Less => Some(45),
            Ordering::Equal => None,
        }
    }
}

fn patch_cost(
    source: &GrayFrame,
    target: &GrayFrame,
    x: usize,
    y: usize,
    tx: usize,
    ty: usize,
) -> u32 {
    source
        .patch_rows(x, y)
        .zip(target.patch_rows(tx, ty))
        .map(|(left, right)| {
            left.iter()
                .zip(right)
                .map(|(a, b)| u32::from(a.abs_diff(*b)))
                .sum::<u32>()
        })
        .sum()
}

fn match_patch(source: &GrayFrame, target: &GrayFrame, x: usize, y: usize) -> Option<Ordering> {
    let values = || source.patch_rows(x, y).flatten().copied().map(u32::from);
    let sum: u32 = values().sum();
    let texture: u32 = values()
        .map(|value| (PATCH_AREA * value).abs_diff(sum))
        .sum();
    if texture < TEXTURE_MAD * PATCH_AREA * PATCH_AREA {
        return None;
    }

    let mut costs = [[0; SEARCH_WIDTH]; SEARCH_HEIGHT];
    let mut best = (u32::MAX, 0, 0);
    for (row, candidates) in costs.iter_mut().enumerate() {
        for (col, cost) in candidates.iter_mut().enumerate() {
            *cost = patch_cost(source, target, x, y, x - SEARCH_X + col, y - SEARCH_Y + row);
            if *cost < best.0 {
                best = (*cost, row, col);
            }
        }
    }

    let (cost, row, col) = best;
    let dy = row.abs_diff(SEARCH_Y);
    let dx = col.abs_diff(SEARCH_X);
    let stationary = costs[SEARCH_Y][SEARCH_X];
    let gain = stationary - cost;
    if dy == 0
        || 2 * dy < dx
        || cost > MAX_MATCH_MAE * PATCH_AREA
        || gain < MIN_STATIC_GAIN * PATCH_AREA
        || 5 * gain < stationary
    {
        return None;
    }

    // Treat offsets within one pixel of the minimum as the same match basin.
    let required_margin = (MIN_UNIQUE_GAIN * PATCH_AREA).max(cost.div_ceil(10));
    let ambiguous = costs.iter().enumerate().any(|(other_row, candidates)| {
        candidates
            .iter()
            .enumerate()
            .any(|(other_col, &other_cost)| {
                (row.abs_diff(other_row) > 1 || col.abs_diff(other_col) > 1)
                    && other_cost - cost < required_margin
            })
    });
    if ambiguous {
        return None;
    }

    Some(row.cmp(&SEARCH_Y))
}

fn scan_pair(source: &GrayFrame, target: &GrayFrame) -> Votes {
    let x_margin = PATCH_RADIUS + SEARCH_X;
    let y_margin = PATCH_RADIUS + SEARCH_Y;
    let mut votes = Votes::default();
    for y in (y_margin..source.height - y_margin).step_by(PATCH_WIDTH) {
        for x in (x_margin..source.width - x_margin).step_by(PATCH_WIDTH) {
            match match_patch(source, target, x, y) {
                Some(Ordering::Greater) => votes.down += 1,
                Some(Ordering::Less) => votes.up += 1,
                _ => {}
            }
        }
    }
    votes
}

pub fn pair_votes(previous: &GrayFrame, next: &GrayFrame) -> Votes {
    let mut votes = scan_pair(previous, next);
    votes.add(scan_pair(next, previous).flipped());
    votes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_texture_and_its_reverse_vote_for_opposite_directions() {
        let (width, height) = (128usize, 112usize);
        let mut seed = 1u32;
        let texture: Vec<_> = (0..width * height / (DOWNSCALE * DOWNSCALE))
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .collect();

        let frame = |dx, dy| {
            let sample = |x: usize, y: usize| {
                x.checked_sub(dx)
                    .zip(y.checked_sub(dy))
                    .map_or(0, |(x, y)| {
                        texture[(y / DOWNSCALE) * (width / DOWNSCALE) + x / DOWNSCALE]
                    })
            };
            let rgb: Vec<_> = (0..height)
                .flat_map(|y| (0..width).flat_map(move |x| [sample(x, y); 3]))
                .collect();
            GrayFrame::from_rgb(width, height, &rgb)
        };

        let original = frame(0, 0);
        let shifted = frame(4, 8);
        let forward = pair_votes(&original, &shifted);
        let reverse = pair_votes(&shifted, &original);
        assert_eq!(forward.direction(), Some(43));
        assert_eq!(reverse.direction(), Some(45));
        assert_eq!(reverse, forward.flipped());
        assert_eq!(reverse.score(), -forward.score());
        assert_eq!(pair_votes(&original, &original), Votes::default());
    }
}
