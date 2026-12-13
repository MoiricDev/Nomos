#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::process::{Command, ExitCode, Stdio};

fn run() -> io::Result<ExitCode> {
    // The local packager appends a tar.gz and its fixed-size length to this ELF.
    let mut file = File::open(std::env::current_exe()?)?;
    file.seek(SeekFrom::End(-16))?;
    let mut trailer = [0u8; 16];
    file.read_exact(&mut trailer)?;
    let size = std::str::from_utf8(&trailer)
        .ok()
        .and_then(|s| i64::from_str_radix(s, 16).ok())
        .filter(|s| *s > 0 && *s <= i64::MAX - 16)
        .ok_or_else(|| io::Error::other("invalid training archive size"))?;
    file.seek(SeekFrom::End(-(16 + size)))?;
    let work = std::env::temp_dir().join(format!("x54-job-{}", std::process::id()));
    fs::create_dir(&work)?;
    let mut tar = Command::new("tar")
        .args(["--extract", "--gzip", "--no-same-owner", "--file=-"])
        .current_dir(&work)
        .stdin(Stdio::piped())
        .spawn()?;
    io::copy(&mut file.take(size as u64), &mut tar.stdin.take().unwrap())?;
    if !tar.wait()?.success() {
        return Err(io::Error::other("invalid training archive"));
    }
    let status = Command::new("bash")
        .arg("run.sh")
        .args(std::env::args_os().skip(1))
        .current_dir(work)
        .status()?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

fn main() -> io::Result<ExitCode> {
    run()
}
