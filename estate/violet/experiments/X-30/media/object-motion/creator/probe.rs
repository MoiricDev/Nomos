//! Find a compact source-red Dot in each original RGB24 frame independently.
//!
//! Build with `rustc --edition=2024 -O probe.rs -o probe` (Rust 1.100.0).
//! Usage: `probe RGB24_FILE [FRAME_COUNT]`. Indexes refer to input order.
//! Bounds are half-open in pixels. Centroids are unweighted, rounded to the
//! nearest milli-pixel, with integer pixel coordinates at pixel centers.

use std::env;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::process::ExitCode;

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;
const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;
const MAX_FRAMES: usize = 96;

// 3b1b/manim@4f42f62b3cad4967a8de34506b8c7b1f27c4221a constants.py.
// Subtracting the blue component cancels a common additive RGB offset.
const SOURCE_RED: [i32; 3] = [252, 98, 85];
const SOURCE_CHROMA: i32 = SOURCE_RED[0] - SOURCE_RED[2];
const SOURCE_GREEN_OFFSET: i32 = SOURCE_RED[1] - SOURCE_RED[2];

// Dot radius 0.05 of the eight-unit source height gives a native diameter
// of nine pixels. Allow undersized compressed cores and affine stretch.
const MIN_SIDE: usize = 5 * HEIGHT / 720;
const MAX_SIDE: usize = 24 * HEIGHT / 720;
const MIN_PIXELS: usize = 12 * HEIGHT * HEIGHT / (720 * 720);
const MAX_PIXELS: usize = 360 * HEIGHT * HEIGHT / (720 * 720);

fn source_red(rgb: &[u8]) -> bool {
    let blue = i32::from(rgb[2]);
    let chroma = i32::from(rgb[0]) - blue;
    let green_offset = i32::from(rgb[1]) - blue;

    // Chroma within 60–125% of the palette. Hue is the green fraction of
    // red-minus-blue chroma, allowing a 16-percentage-point deviation.
    chroma * 100 >= SOURCE_CHROMA * 60
        && chroma * 100 <= SOURCE_CHROMA * 125
        && (green_offset * SOURCE_CHROMA - SOURCE_GREEN_OFFSET * chroma).abs() * 100
            <= SOURCE_CHROMA * chroma * 16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Candidate {
    bbox: [usize; 4],
    centroid_mpx: [u64; 2],
    pixels: usize,
    fill_permille: usize,
}

#[derive(Default)]
struct FrameReport {
    red_pixels: usize,
    red_components: usize,
    rejected_size: usize,
    rejected_aspect: usize,
    rejected_fill: usize,
    eligible_count: usize,
    first_eligible: Option<Candidate>,
}

fn inspect_frame(rgb: &[u8]) -> FrameReport {
    let mut mask: Vec<bool> = rgb.chunks_exact(3).map(source_red).collect();
    let mut report = FrameReport::default();
    let mut stack = Vec::new();
    for seed in 0..mask.len() {
        if !mask[seed] {
            continue;
        }
        mask[seed] = false;
        stack.push(seed);
        let mut min_x = WIDTH;
        let mut min_y = HEIGHT;
        let mut max_x = 0;
        let mut max_y = 0;
        let mut sum_x = 0u64;
        let mut sum_y = 0u64;
        let mut pixels = 0;
        while let Some(i) = stack.pop() {
            let x = i % WIDTH;
            let y = i / WIDTH;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            sum_x += x as u64;
            sum_y += y as u64;
            pixels += 1;

            for neighbor_y in y.saturating_sub(1)..=(y + 1).min(HEIGHT - 1) {
                for neighbor_x in x.saturating_sub(1)..=(x + 1).min(WIDTH - 1) {
                    let neighbor = neighbor_y * WIDTH + neighbor_x;
                    if mask[neighbor] {
                        mask[neighbor] = false;
                        stack.push(neighbor);
                    }
                }
            }
        }

        report.red_pixels += pixels;
        report.red_components += 1;
        let width = max_x - min_x + 1;
        let height = max_y - min_y + 1;
        let short_side = width.min(height);
        let long_side = width.max(height);
        let box_pixels = width * height;
        if !(MIN_PIXELS..=MAX_PIXELS).contains(&pixels)
            || short_side < MIN_SIDE
            || long_side > MAX_SIDE
        {
            report.rejected_size += 1;
        } else if long_side * 2 > short_side * 5 {
            report.rejected_aspect += 1;
        } else if pixels * 100 < box_pixels * 33 || pixels * 100 > box_pixels * 96 {
            report.rejected_fill += 1;
        } else {
            report.eligible_count += 1;
            let n = pixels as u64;
            report.first_eligible.get_or_insert(Candidate {
                bbox: [min_x, min_y, max_x + 1, max_y + 1],
                centroid_mpx: [(sum_x * 1000 + n / 2) / n, (sum_y * 1000 + n / 2) / n],
                pixels,
                fill_permille: pixels * 1000 / box_pixels,
            });
        }
    }
    report
}

impl FrameReport {
    fn write_json(&self, frame_index: usize, mut out: impl Write) -> io::Result<()> {
        let (status, reason) = match self.eligible_count {
            0 => ("abstain", r#""no_candidate""#),
            1 => ("detected", "null"),
            _ => ("abstain", r#""ambiguous""#),
        };
        write!(
            out,
            r#"{{"frame_index":{frame_index},"status":"{status}","reason":{reason},"red_pixels":{},"red_components":{},"eligible_count":{},"rejected":{{"size":{},"aspect":{},"fill":{}}},"candidate":"#,
            self.red_pixels,
            self.red_components,
            self.eligible_count,
            self.rejected_size,
            self.rejected_aspect,
            self.rejected_fill,
        )?;
        match (self.eligible_count, self.first_eligible) {
            (1, Some(candidate)) => {
                let [xmin, ymin, xmax, ymax] = candidate.bbox;
                let [x, y] = candidate.centroid_mpx;
                writeln!(
                    out,
                    r#"{{"bbox":[{xmin},{ymin},{xmax},{ymax}],"centroid_mpx":[{x},{y}],"pixels":{},"fill_permille":{}}}}}"#,
                    candidate.pixels, candidate.fill_permille,
                )
            }
            _ => writeln!(out, "null}}"),
        }
    }
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn frame_count(length: u64, expected: Option<usize>) -> io::Result<usize> {
    let frame_bytes = FRAME_BYTES as u64;
    if length == 0 || !length.is_multiple_of(frame_bytes) {
        return Err(invalid_input("expected whole 1280x720 RGB24 frames"));
    }
    let count = length / frame_bytes;
    if count > MAX_FRAMES as u64 {
        return Err(invalid_input("input exceeds the 96-frame cap"));
    }
    let count = count as usize;
    if expected.is_some_and(|expected| count != expected) {
        return Err(invalid_input("input frame count does not match FRAME_COUNT"));
    }
    Ok(count)
}

fn probe_frames(mut rgb: impl Read, count: usize, mut out: impl Write) -> io::Result<()> {
    let mut frame = vec![0; FRAME_BYTES];
    for frame_index in 0..count {
        rgb.read_exact(&mut frame)?;
        inspect_frame(&frame).write_json(frame_index, &mut out)?;
    }
    if rgb.read(&mut [0])? != 0 {
        return Err(invalid_input("input has bytes after the last frame"));
    }
    out.flush()
}

fn run() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let file = args.next().ok_or_else(|| invalid_input("missing RGB24_FILE"))?;
    let expected = args
        .next()
        .map(|arg| {
            arg.to_str()
                .and_then(|arg| arg.parse::<usize>().ok())
                .filter(|count| (1..=MAX_FRAMES).contains(count))
                .ok_or_else(|| invalid_input("FRAME_COUNT must be an integer from 1 to 96"))
        })
        .transpose()?;
    if args.next().is_some() {
        return Err(invalid_input("unexpected argument"));
    }

    let path = Path::new(&file);
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(invalid_input("RGB24_FILE must be a regular file"));
    }
    let count = frame_count(metadata.len(), expected)?;
    probe_frames(File::open(path)?, count, BufWriter::new(io::stdout().lock()))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}\nUsage: probe RGB24_FILE [FRAME_COUNT]");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE_RGB: [u8; 3] = [252, 98, 85];

    fn put(frame: &mut [u8], x: usize, y: usize, rgb: [u8; 3]) {
        let index = (y * WIDTH + x) * 3;
        frame[index..index + 3].copy_from_slice(&rgb);
    }

    fn disk(frame: &mut [u8], center: (usize, usize), rgb: [u8; 3]) {
        let (x, y) = center;
        for dy in -4isize..=4 {
            for dx in -4isize..=4 {
                if dx * dx + dy * dy <= 16 {
                    put(frame, x.wrapping_add_signed(dx), y.wrapping_add_signed(dy), rgb);
                }
            }
        }
    }

    #[test]
    fn detects_offset_palette_with_geometry_distractors() {
        let mut frame = vec![0; FRAME_BYTES];
        disk(&mut frame, (101, 91), [226, 72, 59]);
        disk(&mut frame, (154, 41), [252, 169, 85]);
        for y in 30..35 {
            for x in 30..48 {
                put(&mut frame, x, y, PALETTE_RGB);
            }
        }
        for y in 63..71 {
            for x in 88..97 {
                put(&mut frame, x, y, PALETTE_RGB);
            }
        }
        for i in 0..4 {
            put(&mut frame, 300 + i, 350 + i, PALETTE_RGB);
        }

        let report = inspect_frame(&frame);
        assert_eq!(report.red_components, 4);
        assert_eq!(report.red_pixels, 49 + 90 + 72 + 4);
        assert_eq!(report.rejected_size, 1);
        assert_eq!(report.rejected_aspect, 1);
        assert_eq!(report.rejected_fill, 1);
        assert_eq!(report.eligible_count, 1);
        assert_eq!(
            report.first_eligible,
            Some(Candidate {
                bbox: [97, 87, 106, 96],
                centroid_mpx: [101_000, 91_000],
                pixels: 49,
                fill_permille: 604,
            })
        );
    }

    #[test]
    fn retains_input_indexes_and_abstains_when_ambiguous() {
        let mut frames = vec![0; FRAME_BYTES * 3];
        disk(&mut frames[..FRAME_BYTES], (180, 190), PALETTE_RGB);
        let last = &mut frames[2 * FRAME_BYTES..];
        disk(last, (160, 90), PALETTE_RGB);
        disk(last, (115, 80), PALETTE_RGB);
        let mut output = Vec::new();
        probe_frames(frames.as_slice(), 3, &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        let rows: Vec<_> = output.lines().collect();
        assert_eq!(rows.len(), 3);
        assert!(rows[0].starts_with(r#"{"frame_index":0,"status":"detected""#));
        assert!(rows[0].contains(r#""centroid_mpx":[180000,190000]"#));
        assert!(rows[1].starts_with(r#"{"frame_index":1,"status":"abstain","reason":"no_candidate""#));
        assert!(rows[2].starts_with(r#"{"frame_index":2,"status":"abstain","reason":"ambiguous""#));
        assert!(rows[2].contains(r#""eligible_count":2"#));
        assert!(rows[2].ends_with(r#""candidate":null}"#));
    }

    #[test]
    fn requires_exact_bounded_frame_count() {
        let frame_bytes = FRAME_BYTES as u64;
        assert_eq!(frame_count(frame_bytes, None).unwrap(), 1);
        assert_eq!(frame_count(frame_bytes * 96, Some(96)).unwrap(), 96);
        assert!(frame_count(0, None).is_err());
        assert!(frame_count(frame_bytes - 1, None).is_err());
        assert!(frame_count(frame_bytes + 1, None).is_err());
        assert!(frame_count(frame_bytes, Some(2)).is_err());
        assert!(frame_count(frame_bytes * 97, None).is_err());
    }
}
