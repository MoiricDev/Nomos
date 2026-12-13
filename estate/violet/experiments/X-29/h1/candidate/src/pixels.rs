// A fixed raster-only diagnostic. It uses color, silhouette and perspective cues.
use crate::clevr::{Scene, inferred_scene};
use serde_json::json;
use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

const COLORS: [&str; 8] = [
    "gray", "red", "blue", "green", "brown", "purple", "cyan", "yellow",
];

fn classify([r, g, b]: [u8; 3], background: u8) -> Option<usize> {
    let (r, g, b) = (i16::from(r), i16::from(g), i16::from(b));
    let high = r.max(g).max(b);
    let low = r.min(g).min(b);
    if high - low < (high / 7).max(8) {
        return (high < i16::from(background) - 25 && high > 35).then_some(0);
    }
    let color = if high == r {
        if g + 15 < b {
            5
        } else if g * 10 > r * 8 && b * 10 < r * 7 {
            7
        } else if g * 10 > r * 5 && b * 10 < g * 8 {
            4
        } else {
            1
        }
    } else if high == g {
        if b * 10 > g * 7 && r * 10 < g * 8 {
            6
        } else if r * 10 > g * 8 && b * 10 < g * 7 {
            7
        } else {
            3
        }
    } else if g * 10 > b * 7 && r * 10 < b * 8 {
        6
    } else if r * 10 > b * 6 && g * 8 < b * 5 {
        5
    } else {
        2
    };
    Some(color)
}

struct Region {
    color: usize,
    points: Vec<(usize, usize)>,
}

fn objects(cells: &[Option<usize>], width: usize, height: usize) -> Vec<Region> {
    let mut assigned = vec![false; width * height];
    let mut results = Vec::new();
    for start in 0..cells.len() {
        let Some(color) = cells[start] else { continue };
        if assigned[start] {
            continue;
        }
        let mut queue = VecDeque::from([start]);
        assigned[start] = true;
        let mut points = Vec::new();
        while let Some(index) = queue.pop_front() {
            let (x, y) = (index % width, index / width);
            points.push((x, y));
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let Some(nx) = x.checked_add_signed(dx).filter(|&n| n < width) else {
                    continue;
                };
                let Some(ny) = y.checked_add_signed(dy).filter(|&n| n < height) else {
                    continue;
                };
                let next = ny * width + nx;
                if !assigned[next] && cells[next] == Some(color) {
                    assigned[next] = true;
                    queue.push_back(next);
                }
            }
        }
        if (55..=3200).contains(&points.len()) {
            results.push(Region { color, points });
        }
    }
    results
}

pub fn infer(path: &Path) -> Option<Scene> {
    let decoder = png::Decoder::new(BufReader::new(File::open(path).ok()?));
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?.min(4 * 1024 * 1024)];
    let info = reader.next_frame(&mut buffer).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return None,
    };
    if info.bit_depth != png::BitDepth::Eight || w != 480 || h != 320 {
        return None;
    }
    const SAMPLE: usize = 2;
    let (width, height) = (w / SAMPLE, h / SAMPLE);
    let sample = |x: usize, y: usize| -> [u8; 3] {
        let offset = (y * SAMPLE * w + x * SAMPLE) * channels;
        buffer[offset..offset + 3].try_into().unwrap()
    };
    let mut labels = Vec::with_capacity(width * height);
    for y in 0..height {
        let mut boundary: Vec<_> = (0..12)
            .flat_map(|x| [sample(x, y)[0], sample(width - x - 1, y)[0]])
            .collect();
        boundary.sort_unstable();
        let background = boundary[boundary.len() / 2];
        for x in 0..width {
            labels.push(classify(sample(x, y), background));
        }
    }
    let mut regions = objects(&labels, width, height);
    regions.sort_by_key(|region| std::cmp::Reverse(region.points.len()));
    regions.truncate(14);
    let mut locations = Vec::new();
    let mut inferred = Vec::new();
    for region in regions {
        let (left, right, top, bottom) = region
            .points
            .iter()
            .fold((width, 0, height, 0), |(l, r, t, b), &(x, y)| {
                (l.min(x), r.max(x), t.min(y), b.max(y))
            });
        let (rw, rh) = (right + 1 - left, bottom + 1 - top);
        if rw < 8 || rh < 8 || rw * 2 > rh * 5 || rh * 2 > rw * 5 || top < 14 || bottom > 149 {
            continue;
        }
        let fill = region.points.len() as f32 / (rw * rh) as f32;
        if fill < 0.48 {
            continue;
        }
        let depth_adjusted = rw.max(rh) as f32 / (0.75 + bottom as f32 / 300.0);
        let size = if depth_adjusted >= 29.0 {
            "large"
        } else {
            "small"
        };
        let shape = if fill > 0.87 {
            "cube"
        } else if rh * 10 > rw * 11 {
            "cylinder"
        } else {
            "sphere"
        };
        let mut lightness: Vec<_> = region
            .points
            .iter()
            .map(|&(x, y)| *sample(x, y).iter().max().unwrap())
            .collect();
        lightness.sort_unstable();
        let lighter = lightness[lightness.len() * 95 / 100];
        let darker = lightness[lightness.len() * 10 / 100];
        let material = if lighter.saturating_sub(darker) > 48 {
            "metal"
        } else {
            "rubber"
        };
        inferred.push([size, COLORS[region.color], material, shape]);
        locations.push(((left + right) / 2, bottom));
    }
    let relationships: BTreeMap<_, Vec<Vec<_>>> = ["left", "right", "front", "behind"]
        .into_iter()
        .map(|direction| {
            let rows = locations
                .iter()
                .map(|&(x, y)| {
                    locations
                        .iter()
                        .enumerate()
                        .filter(|&(_, &(tx, ty))| match direction {
                            "left" => tx + 4 < x,
                            "right" => tx > x + 4,
                            "front" => ty > y + 4,
                            _ => ty + 4 < y,
                        })
                        .map(|(i, _)| i)
                        .collect()
                })
                .collect();
            (direction, rows)
        })
        .collect();
    inferred_scene(&json!({"objects": inferred, "relationships": relationships}))
}
