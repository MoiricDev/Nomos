use super::{CHECKPOINTS, HEIGHT, MILLION, PpmBox, Predictions, WIDTH};

const W: i32 = WIDTH as i32;
const H: i32 = HEIGHT as i32;
const COARSE: usize = 7;
const FINE: usize = 9;
const MAX_PEAKS: usize = 4;
const GLOBAL_SCALES: [i32; 8] = [100, 55, 70, 85, 115, 135, 160, 190];
const ANCHOR_LIMIT: f64 = 0.40;
const RECOVERY_LIMIT: f64 = 0.31;
const RECENT_LIMIT: f64 = 0.37;
const COMBINED_LIMIT: f64 = 0.42;

#[derive(Clone, Copy)]
struct Pixel {
    luma: i32,
    red_green: i32,
    blue_green: i32,
}

pub(super) struct Image(Vec<Pixel>);

impl Image {
    pub(super) fn decode(rgb: &[u8]) -> Self {
        Self(
            rgb.chunks_exact(3)
                .map(|pixel| {
                    let r = i32::from(pixel[0]);
                    let g = i32::from(pixel[1]);
                    let b = i32::from(pixel[2]);
                    Pixel {
                        luma: (77 * r + 150 * g + 29 * b) >> 8,
                        red_green: r - g,
                        blue_green: b - g,
                    }
                })
                .collect(),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    fn distance(self, other: Self) -> i32 {
        (self.x - other.x).abs() + (self.y - other.y).abs()
    }

    fn clip(self) -> Self {
        Self {
            x: self.x.clamp(0, W - 1),
            y: self.y.clamp(0, H - 1),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Size {
    width: i32,
    height: i32,
}

impl Size {
    fn at_scale(self, scale: i32) -> Self {
        Self {
            width: ((self.width * scale + 50) / 100).clamp(1, W),
            height: ((self.height * scale + 50) / 100).clamp(1, H),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pose {
    center: Point,
    scale: i32,
}

struct Seed {
    pose: Pose,
    size: Size,
}

impl Seed {
    fn from_ppm([left, top, right, bottom]: PpmBox) -> Self {
        fn pixels(value: u32, extent: i32) -> i32 {
            ((value * extent as u32 + MILLION / 2) / MILLION) as i32
        }
        let left = pixels(left, W).min(W - 1);
        let top = pixels(top, H).min(H - 1);
        let size = Size {
            width: pixels(right, W).max(left + 1) - left,
            height: pixels(bottom, H).max(top + 1) - top,
        };
        Self {
            pose: Pose {
                center: Point {
                    x: left + size.width / 2,
                    y: top + size.height / 2,
                },
                scale: 100,
            },
            size,
        }
    }

    fn output(&self, pose: Pose) -> PpmBox {
        fn ppm(pixel: i32, extent: i32) -> u32 {
            ((pixel.clamp(0, extent) * MILLION as i32 + extent / 2) / extent) as u32
        }
        let size = self.size.at_scale(pose.scale);
        let left = pose.center.x - size.width / 2;
        let top = pose.center.y - size.height / 2;
        [
            ppm(left, W),
            ppm(top, H),
            ppm(left + size.width, W),
            ppm(top + size.height, H),
        ]
    }
}

/// Integer samples at the centers of a uniform grid in a box.
struct Grid<const SIDE: usize> {
    xs: [i32; SIDE],
    ys: [i32; SIDE],
}

impl<const SIDE: usize> Grid<SIDE> {
    fn new(size: Size) -> Self {
        fn offsets<const N: usize>(extent: i32) -> [i32; N] {
            std::array::from_fn(|index| {
                ((2 * index + 1) as i32 * extent) / (2 * N as i32) - extent / 2
            })
        }
        Self {
            xs: offsets(size.width),
            ys: offsets(size.height),
        }
    }

    fn coordinates(&self, center: Point) -> ([usize; SIDE], [usize; SIDE]) {
        (
            self.xs.map(|x| (center.x + x).clamp(0, W - 1) as usize),
            self.ys.map(|y| (center.y + y).clamp(0, H - 1) as usize),
        )
    }
}

struct Patch<const SIDE: usize> {
    pixels: [[Pixel; SIDE]; SIDE],
    sum: i32,
    stddev: f64,
    contrast_weight: f64,
}

impl<const SIDE: usize> Patch<SIDE> {
    const COUNT: i32 = (SIDE * SIDE) as i32;

    fn at(image: &Image, center: Point, size: Size) -> Self {
        let (xs, ys) = Grid::<SIDE>::new(size).coordinates(center);
        let pixels = ys.map(|y| xs.map(|x| image.0[y * WIDTH + x]));
        let mut sum = 0;
        let mut squares = 0;
        for pixel in pixels.iter().flatten() {
            sum += pixel.luma;
            squares += pixel.luma * pixel.luma;
        }
        let stddev = f64::from(Self::COUNT * squares - sum * sum).sqrt() / f64::from(Self::COUNT);
        Self {
            pixels,
            sum,
            stddev,
            contrast_weight: (stddev / 18.0).min(1.0),
        }
    }

    fn cost(&self, image: &Image, grid: &Grid<SIDE>, center: Point) -> f64 {
        let (xs, ys) = grid.coordinates(center);
        let mut sum = 0;
        let mut squares = 0;
        let mut cross = 0;
        let mut chroma = 0;
        for (reference_row, y) in self.pixels.iter().zip(ys) {
            let target_row = &image.0[y * WIDTH..(y + 1) * WIDTH];
            for (reference, x) in reference_row.iter().zip(xs) {
                let target = target_row[x];
                sum += target.luma;
                squares += target.luma * target.luma;
                cross += target.luma * reference.luma;
                chroma += (target.red_green - reference.red_green).abs()
                    + (target.blue_green - reference.blue_green).abs();
            }
        }
        let n = f64::from(Self::COUNT);
        let stddev = f64::from(Self::COUNT * squares - sum * sum).sqrt() / n;
        let magnitude = stddev * self.stddev;
        let correlation = if magnitude > 0.0 {
            (f64::from(Self::COUNT * cross - self.sum * sum) / (magnitude * n * n)).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        0.57 * self.contrast_weight * (1.0 - correlation)
            + (0.50 - 0.26 * self.contrast_weight) * f64::from((sum - self.sum).abs()) / (255.0 * n)
            + 0.43 * f64::from(chroma) / (510.0 * n)
            + 0.13 * ((stddev - self.stddev).abs() / 64.0).min(1.0)
    }
}

#[derive(Clone, Copy)]
struct Hit {
    pose: Pose,
    cost: f64,
    rank: f64,
}

impl Hit {
    fn precedes(self, other: Self, prior: Pose) -> bool {
        let key = |hit: Self| {
            (
                hit.pose.center.distance(prior.center),
                (hit.pose.scale - prior.scale).abs(),
                hit.pose.center.y,
                hit.pose.center.x,
                hit.pose.scale,
            )
        };
        self.rank
            .total_cmp(&other.rank)
            .then_with(|| key(self).cmp(&key(other)))
            .is_lt()
    }
}

fn retain_best(best: &mut Option<Hit>, hit: Hit, prior: Pose) {
    if best.is_none_or(|other| hit.precedes(other, prior)) {
        *best = Some(hit);
    }
}

/// Keep separated coarse peaks for pixel-level refinement within each scale.
fn retain_peak(peaks: &mut Vec<Hit>, hit: Hit, prior: Pose, separation: i32) {
    if let Some(overlap) = peaks
        .iter_mut()
        .find(|other| hit.pose.center.distance(other.pose.center) <= separation)
    {
        if hit.precedes(*overlap, prior) {
            *overlap = hit;
        }
        return;
    }
    if peaks.len() < MAX_PEAKS {
        peaks.push(hit);
        return;
    }
    let mut worst = 0;
    for index in 1..peaks.len() {
        if peaks[worst].precedes(peaks[index], prior) {
            worst = index;
        }
    }
    if hit.precedes(peaks[worst], prior) {
        peaks[worst] = hit;
    }
}

#[derive(Clone, Copy)]
struct Region {
    min: Point,
    max: Point,
}

impl Region {
    const IMAGE: Self = Self {
        min: Point { x: 0, y: 0 },
        max: Point { x: W - 1, y: H - 1 },
    };

    fn around(center: Point, radius: i32) -> Self {
        Self {
            min: Point {
                x: center.x - radius,
                y: center.y - radius,
            }
            .clip(),
            max: Point {
                x: center.x + radius,
                y: center.y + radius,
            }
            .clip(),
        }
    }

    fn intersect(self, other: Self) -> Self {
        Self {
            min: Point {
                x: self.min.x.max(other.min.x),
                y: self.min.y.max(other.min.y),
            },
            max: Point {
                x: self.max.x.min(other.max.x),
                y: self.max.y.min(other.max.y),
            },
        }
    }

    fn points(self, stride: usize) -> impl Iterator<Item = Point> {
        (self.min.y..=self.max.y)
            .step_by(stride)
            .flat_map(move |y| {
                (self.min.x..=self.max.x)
                    .step_by(stride)
                    .map(move |x| Point { x, y })
            })
    }
}

struct AnchorMatcher {
    seed: Seed,
    coarse: Patch<COARSE>,
    fine: Patch<FINE>,
}

impl AnchorMatcher {
    fn new(image: &Image, seed_ppm: PpmBox) -> Self {
        let seed = Seed::from_ppm(seed_ppm);
        Self {
            coarse: Patch::at(image, seed.pose.center, seed.size),
            fine: Patch::at(image, seed.pose.center, seed.size),
            seed,
        }
    }

    fn global(&self, image: &Image) -> Option<Hit> {
        let mut best = None;
        let mut used_sizes = Vec::new();
        let prior = self.seed.pose;
        // Visit 100% first so sizes collapsed by rounding keep the seed scale.
        for scale in GLOBAL_SCALES {
            let size = self.seed.size.at_scale(scale);
            if used_sizes.contains(&size) {
                continue;
            }
            used_sizes.push(size);
            let grid = Grid::new(size);
            let stride = (size.width.min(size.height) / 5).clamp(1, 3);
            let mut peaks = Vec::with_capacity(MAX_PEAKS);
            for center in Region::IMAGE.points(stride as usize).chain([prior.center]) {
                let cost = self.coarse.cost(image, &grid, center);
                let hit = Hit {
                    pose: Pose { center, scale },
                    cost,
                    rank: cost,
                };
                retain_peak(&mut peaks, hit, prior, 2 * stride);
            }
            for peak in peaks {
                for refined in [scale, scale - 6, scale + 6] {
                    let refined = refined.clamp(50, 200);
                    let grid = Grid::new(self.seed.size.at_scale(refined));
                    for center in Region::around(peak.pose.center, stride + 1).points(1) {
                        let cost = self.fine.cost(image, &grid, center);
                        let hit = Hit {
                            pose: Pose {
                                center,
                                scale: refined,
                            },
                            cost,
                            rank: cost + 0.00015 * f64::from((refined - 100).abs()),
                        };
                        if cost <= ANCHOR_LIMIT {
                            retain_best(&mut best, hit, prior);
                        }
                    }
                }
            }
        }
        best
    }

    fn local(&self, frames: &[Image], slot: usize, state: State) -> Option<Hit> {
        let age = (slot - state.slot) as i32;
        let previous = state.pose;
        let size = self.seed.size.at_scale(previous.scale);
        let radius = (size.width.min(size.height) / 4).clamp(8, 16) + 3 * (age - 1);
        let prediction = Pose {
            center: Point {
                x: previous.center.x + state.velocity.x * age,
                y: previous.center.y + state.velocity.y * age,
            }
            .clip(),
            scale: previous.scale,
        };
        let source = &frames[state.slot];
        let target = &frames[slot];
        let recent = Patch::<FINE>::at(source, previous.center, size);
        let region = Region::around(prediction.center, radius);
        let score = |center: Point, scale: i32, grid: &Grid<FINE>| {
            let recent_cost = recent.cost(target, grid, center);
            let anchor_cost = self.fine.cost(target, grid, center);
            let cost = 0.78 * recent_cost + 0.22 * anchor_cost;
            (recent_cost <= RECENT_LIMIT && cost <= COMBINED_LIMIT).then_some(Hit {
                pose: Pose { center, scale },
                cost,
                rank: cost
                    + 0.002 * f64::from(center.distance(prediction.center))
                    + 0.001 * f64::from((scale - previous.scale).abs()),
            })
        };
        let mut best = None;
        for factor in [90, 100, 110] {
            let scale = ((factor * previous.scale + 50) / 100).clamp(50, 200);
            let grid = Grid::new(self.seed.size.at_scale(scale));
            for center in region.points(1).chain([previous.center]) {
                if let Some(hit) = score(center, scale, &grid) {
                    retain_best(&mut best, hit, prediction);
                }
            }
        }
        let coarse = best?;
        for scale in [
            coarse.pose.scale,
            coarse.pose.scale - 5,
            coarse.pose.scale + 5,
        ] {
            let scale = scale.clamp(50, 200);
            let grid = Grid::new(self.seed.size.at_scale(scale));
            for center in Region::around(coarse.pose.center, 2)
                .intersect(region)
                .points(1)
            {
                if let Some(hit) = score(center, scale, &grid) {
                    retain_best(&mut best, hit, prediction);
                }
            }
        }
        let hit = best?;
        let reverse = Patch::<FINE>::at(
            target,
            hit.pose.center,
            self.seed.size.at_scale(hit.pose.scale),
        );
        let grid = Grid::new(size);
        let mut reverse_best = None;
        for center in Region::around(previous.center, 5).points(1) {
            let cost = reverse.cost(source, &grid, center);
            retain_best(
                &mut reverse_best,
                Hit {
                    pose: Pose {
                        center,
                        scale: previous.scale,
                    },
                    cost,
                    rank: cost,
                },
                previous,
            );
        }
        reverse_best
            .filter(|back| {
                back.cost <= RECENT_LIMIT && back.pose.center.distance(previous.center) <= 3
            })
            .map(|_| hit)
    }
}

#[derive(Clone, Copy)]
struct State {
    slot: usize,
    pose: Pose,
    velocity: Point,
}

impl State {
    fn at(slot: usize, pose: Pose) -> Self {
        Self {
            slot,
            pose,
            velocity: Point { x: 0, y: 0 },
        }
    }

    fn follow(self, slot: usize, pose: Pose) -> Self {
        let age = (slot - self.slot) as i32;
        Self {
            slot,
            pose,
            velocity: Point {
                x: ((pose.center.x - self.pose.center.x) / age).clamp(-12, 12),
                y: ((pose.center.y - self.pose.center.y) / age).clamp(-12, 12),
            },
        }
    }
}

pub(super) fn track(frames: &[Image], seed: PpmBox) -> (Predictions, Predictions) {
    let matcher = AnchorMatcher::new(&frames[0], seed);
    let independent: [Option<Hit>; CHECKPOINTS.len()] =
        CHECKPOINTS.map(|slot| (slot != 0).then(|| matcher.global(&frames[slot])).flatten());
    let mut anchor = independent.map(|hit| hit.map(|hit| matcher.seed.output(hit.pose)));
    anchor[0] = Some(seed);
    let mut sequential = [None; CHECKPOINTS.len()];
    sequential[0] = Some(seed);
    let mut state = State::at(0, matcher.seed.pose);
    for slot in 1..frames.len() {
        let checkpoint = CHECKPOINTS.iter().position(|&candidate| candidate == slot);
        let age = slot - state.slot;
        let local = (age <= 3)
            .then(|| matcher.local(frames, slot, state))
            .flatten();
        let found = if let Some(hit) = local {
            state = state.follow(slot, hit.pose);
            Some(hit)
        } else {
            let global = match checkpoint {
                Some(index) => independent[index],
                None if age.is_multiple_of(4) => matcher.global(&frames[slot]),
                None => None,
            };
            global
                .filter(|hit| hit.cost <= RECOVERY_LIMIT)
                .inspect(|hit| {
                    state = State::at(slot, hit.pose);
                })
        };
        if let Some(index) = checkpoint {
            sequential[index] = found.map(|hit| matcher.seed.output(hit.pose));
        }
    }
    (anchor, sequential)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OBJECT: Size = Size {
        width: 24,
        height: 18,
    };
    const START: Point = Point { x: 51, y: 42 };

    fn moving_center(slot: usize) -> Point {
        Point {
            x: START.x + 3 * slot as i32,
            y: START.y,
        }
    }

    fn synthetic(centers: &[Point]) -> Image {
        let mut rgb = [12, 18, 28].repeat(WIDTH * HEIGHT);
        for center in centers {
            for y in 0..OBJECT.height {
                for x in 0..OBJECT.width {
                    let target_x = (center.x - OBJECT.width / 2 + x) as usize;
                    let target_y = (center.y - OBJECT.height / 2 + y) as usize;
                    let index = (target_y * WIDTH + target_x) * 3;
                    rgb[index..index + 3].copy_from_slice(&[
                        (80 + (8 * x + 13 * y + 3 * x * y) % 165) as u8,
                        (35 + (5 * x + 17 * y + x * y) % 175) as u8,
                        (60 + (3 * x + 11 * y + 7 * x * y) % 160) as u8,
                    ]);
                }
            }
        }
        Image::decode(&rgb)
    }

    fn seed() -> (Seed, PpmBox) {
        let model = Seed {
            pose: Pose {
                center: START,
                scale: 100,
            },
            size: OBJECT,
        };
        let ppm = model.output(model.pose);
        (model, ppm)
    }

    #[test]
    fn global_search_finds_a_distant_texture() {
        let (_, ppm) = seed();
        let center = Point { x: 111, y: 87 };
        let base = synthetic(&[START]);
        let moved = synthetic(&[center]);
        let matcher = AnchorMatcher::new(&base, ppm);
        let hit = matcher.global(&moved).expect("matching translated patch");
        assert_eq!(hit.pose, Pose { center, scale: 100 });
        assert!(hit.cost < 1e-12);
    }

    #[test]
    fn continuation_resolves_identical_checkpoint_distractors() {
        let (model, ppm) = seed();
        let frames: Vec<_> = (0..super::super::SLOTS)
            .map(|slot| {
                let center = moving_center(slot);
                if slot > 0 && CHECKPOINTS.contains(&slot) {
                    synthetic(&[center, START])
                } else {
                    synthetic(&[center])
                }
            })
            .collect();
        let (anchor, sequential) = track(&frames, ppm);
        assert_eq!(anchor, [Some(ppm); CHECKPOINTS.len()]);
        assert_eq!(
            sequential,
            CHECKPOINTS.map(|slot| Some(model.output(Pose {
                center: moving_center(slot),
                scale: 100,
            })))
        );
    }

    #[test]
    fn unrelated_appearance_is_rejected() {
        let (_, ppm) = seed();
        let frames = [synthetic(&[START]), synthetic(&[])];
        let matcher = AnchorMatcher::new(&frames[0], ppm);
        assert!(matcher.global(&frames[1]).is_none());
        assert!(
            matcher
                .local(&frames, 1, State::at(0, matcher.seed.pose))
                .is_none()
        );
    }
}
