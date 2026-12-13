use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const FRAMES: usize = 31;
const CHANNELS: usize = 3;
const WIDTH: usize = 256;
const HEIGHT: usize = 144;
const SOURCE_WIDTH: usize = 2 * WIDTH;
const SOURCE_HEIGHT: usize = 2 * HEIGHT;
const SOURCE_ROW_BYTES: usize = SOURCE_WIDTH * CHANNELS;
const SOURCE_FRAME_BYTES: usize = SOURCE_ROW_BYTES * SOURCE_HEIGHT;
const SOURCE_BYTES: usize = FRAMES * SOURCE_FRAME_BYTES;
const ROW_BYTES: usize = WIDTH * CHANNELS;
const FRAME_BYTES: usize = ROW_BYTES * HEIGHT;
const CROP_WIDTH: usize = WIDTH / 2;
const CROP_HEIGHT: usize = HEIGHT / 2;

fn project_frame(
    source: &[u8],
    x0: usize,
    y0: usize,
    full: &mut [u8],
    low_detail: &mut [u8],
    native_detail: &mut [u8],
) {
    for (y, row) in full.chunks_exact_mut(ROW_BYTES).enumerate() {
        let top = 2 * y * SOURCE_ROW_BYTES;
        let bottom = top + SOURCE_ROW_BYTES;
        for (x, pixel) in row.chunks_exact_mut(CHANNELS).enumerate() {
            for (channel, value) in pixel.iter_mut().enumerate() {
                let left = 2 * x * CHANNELS + channel;
                let right = left + CHANNELS;
                let sum = u16::from(source[top + left])
                    + u16::from(source[top + right])
                    + u16::from(source[bottom + left])
                    + u16::from(source[bottom + right]);
                *value = ((sum + 2) / 4) as u8;
            }
        }
    }

    for (y, (low_row, native_row)) in low_detail
        .chunks_exact_mut(ROW_BYTES)
        .zip(native_detail.chunks_exact_mut(ROW_BYTES))
        .enumerate()
    {
        let native_start = (2 * y0 + y) * SOURCE_ROW_BYTES + 2 * x0 * CHANNELS;
        native_row.copy_from_slice(&source[native_start..native_start + ROW_BYTES]);

        let low_start = (y0 + y / 2) * ROW_BYTES + x0 * CHANNELS;
        let low_source = &full[low_start..low_start + CROP_WIDTH * CHANNELS];
        for (pixel, pair) in low_source
            .chunks_exact(CHANNELS)
            .zip(low_row.chunks_exact_mut(2 * CHANNELS))
        {
            let (left, right) = pair.split_at_mut(CHANNELS);
            left.copy_from_slice(pixel);
            right.copy_from_slice(pixel);
        }
    }
}

fn invalid_input(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn coordinate(value: &OsStr, name: &str, max: usize) -> io::Result<usize> {
    value
        .to_str()
        .filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|&value| value <= max)
        .ok_or_else(|| invalid_input(format!("{name} must be an integer from 0 to {max}")))
}

fn output_path(arg: &OsStr) -> io::Result<PathBuf> {
    let path = Path::new(arg);
    let raw = arg.as_encoded_bytes();
    let malformed = || invalid_input(format!("invalid output file path {path:?}"));
    let file_name = path.file_name().ok_or_else(malformed)?;
    if raw.ends_with(b"/") || raw.ends_with(b"/.") || raw.contains(&0) {
        return Err(malformed());
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()?;
    if !parent.is_dir() {
        return Err(malformed());
    }
    let target = parent.join(file_name);
    match target.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(target),
        Err(error) => Err(error),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("output already exists at {target:?}"),
        )),
    }
}

fn read_source(path: &Path) -> io::Result<Vec<u8>> {
    let wrong_extent = || {
        invalid_input(format!(
            "SOURCE_RGB must contain exactly {SOURCE_BYTES} bytes"
        ))
    };
    let metadata = path.metadata()?;
    if !metadata.is_file() {
        return Err(invalid_input("SOURCE_RGB must be a regular file"));
    }
    if metadata.len() != SOURCE_BYTES as u64 {
        return Err(wrong_extent());
    }
    let mut source = Vec::with_capacity(SOURCE_BYTES + 1);
    File::open(path)?
        .take(SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut source)?;
    if source.len() != SOURCE_BYTES {
        return Err(wrong_extent());
    }
    Ok(source)
}

fn write_outputs(source: &[u8], x0: usize, y0: usize, paths: &[PathBuf; 3]) -> io::Result<()> {
    let mut files = Vec::with_capacity(paths.len());
    let result: io::Result<()> = (|| {
        for path in paths {
            files.push(File::create_new(path)?);
        }
        let mut full = vec![0; FRAME_BYTES];
        let mut low_detail = vec![0; FRAME_BYTES];
        let mut native_detail = vec![0; FRAME_BYTES];
        for frame in source.chunks_exact(SOURCE_FRAME_BYTES) {
            project_frame(
                frame,
                x0,
                y0,
                &mut full,
                &mut low_detail,
                &mut native_detail,
            );
            for (file, view) in files.iter_mut().zip([&full, &low_detail, &native_detail]) {
                file.write_all(view)?;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        let created = files.len();
        drop(files);
        let cleanup_errors: Vec<_> = paths[..created]
            .iter()
            .filter_map(|path| {
                fs::remove_file(path)
                    .err()
                    .map(|error| format!("{path:?} ({error})"))
            })
            .collect();
        if cleanup_errors.is_empty() {
            return Err(error);
        }
        return Err(io::Error::other(format!(
            "{error}. Could not remove incomplete outputs {}",
            cleanup_errors.join(", ")
        )));
    }
    Ok(())
}

fn run() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [source, x0, y0, full, low_detail, native_detail] = args.as_slice() else {
        return Err(invalid_input("expected exactly six arguments"));
    };
    let x0 = coordinate(x0, "X0", WIDTH - CROP_WIDTH)?;
    let y0 = coordinate(y0, "Y0", HEIGHT - CROP_HEIGHT)?;
    let paths = [
        output_path(full)?,
        output_path(low_detail)?,
        output_path(native_detail)?,
    ];
    if paths[0] == paths[1] || paths[0] == paths[2] || paths[1] == paths[2] {
        return Err(invalid_input("output paths must be distinct"));
    }
    let source = read_source(Path::new(source))?;
    write_outputs(&source, x0, y0, &paths)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!(
                "{error}\nUsage: project_pixels SOURCE_RGB X0 Y0 FULL_RGB LOW_DETAIL_RGB NATIVE_DETAIL_RGB"
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_each_channel_with_half_up_rounding() {
        let mut source = vec![255; SOURCE_FRAME_BYTES];
        source[..6].copy_from_slice(&[0, 0, 0, 0, 1, 1]);
        source[SOURCE_ROW_BYTES..SOURCE_ROW_BYTES + 6].copy_from_slice(&[0, 0, 1, 1, 1, 1]);
        let mut full = vec![0; FRAME_BYTES];
        let mut low_detail = vec![0; FRAME_BYTES];
        let mut native_detail = vec![0; FRAME_BYTES];
        project_frame(
            &source,
            0,
            0,
            &mut full,
            &mut low_detail,
            &mut native_detail,
        );

        assert_eq!(&full[..6], &[0, 1, 1, 255, 255, 255]);
        assert_eq!(&low_detail[..6], &[0, 1, 1, 0, 1, 1]);
        assert_eq!(&low_detail[ROW_BYTES..ROW_BYTES + 6], &low_detail[..6]);
        assert_eq!(&native_detail[..6], &[0, 0, 0, 0, 1, 1]);
    }

    #[test]
    fn both_crops_cover_the_same_rectangle_through_the_source_edge() {
        fn pixel(x: usize, y: usize) -> [u8; 3] {
            [(x / 2) as u8, (y / 2) as u8, ((x % 2) + 2 * (y % 2)) as u8]
        }

        let mut source = vec![0; SOURCE_FRAME_BYTES];
        for (i, target) in source.chunks_exact_mut(3).enumerate() {
            target.copy_from_slice(&pixel(i % 512, i / 512));
        }
        for (x0, y0) in [(11, 7), (128, 72)] {
            let mut full = vec![0; 256 * 144 * 3];
            let mut low_detail = vec![0; 256 * 144 * 3];
            let mut native_detail = vec![0; 256 * 144 * 3];
            project_frame(
                &source,
                x0,
                y0,
                &mut full,
                &mut low_detail,
                &mut native_detail,
            );

            for i in 0..256 * 144 {
                let (x, y) = (i % 256, i / 256);
                let index = i * 3;
                assert_eq!(&full[index..index + 3], &[x as u8, y as u8, 2]);
                assert_eq!(
                    &low_detail[index..index + 3],
                    &[(x0 + x / 2) as u8, (y0 + y / 2) as u8, 2]
                );
                assert_eq!(
                    &native_detail[index..index + 3],
                    &pixel(2 * x0 + x, 2 * y0 + y)
                );
            }
        }
    }
}
