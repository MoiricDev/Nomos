//! Set exactly one final RMSNorm gain to +0 in a fresh Qwen registry fork.
//! The artifact digest pins the safetensors layout, including its header.
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

const PARENT_SHA: &str = "f9523886352217ded3aeeef552b381af79d568c6d49a4b9e423288cea56b0a44";
const GAMMA_START: u64 = 32_288 + 988_063_744;
const WIDTH: usize = 896;

fn sha256(file: &Path) -> Result<String, Box<dyn Error>> {
    let output = Command::new("sha256sum").arg("--").arg(file).output()?;
    if !output.status.success() {
        return Err("sha256sum failed".into());
    }
    Ok(std::str::from_utf8(&output.stdout)?
        .split_once(' ')
        .ok_or("invalid digest")?
        .0
        .to_owned())
}

fn run(parent: &Path, variant: &Path, index: usize, expected: f32) -> Result<(), Box<dyn Error>> {
    let target = variant.join("model.safetensors");
    if index >= WIDTH
        || !expected.is_finite()
        || expected == 0.0
        || !variant.join("violet-parent.json").is_file()
    {
        return Err(
            "expected a fresh registry fork, a valid index and an original nonzero gain".into(),
        );
    }
    let first = fs::metadata(parent)?;
    let second = target.symlink_metadata()?;
    if !second.is_file()
        || (first.dev(), first.ino()) == (second.dev(), second.ino())
        || sha256(parent)? != PARENT_SHA
        || sha256(&target)? != PARENT_SHA
    {
        return Err("parent or unedited registry fork failed identity check".into());
    }
    let mut source = File::open(parent)?;
    let offset = GAMMA_START + 2 * index as u64;
    source.seek(SeekFrom::Start(offset))?;
    let mut raw = [0u8; 2];
    source.read_exact(&mut raw)?;
    let value = f32::from_bits(u32::from(u16::from_le_bytes(raw)) << 16);
    if value != expected {
        return Err(format!("gain mismatch, expected {expected}, found {value}").into());
    }
    source.rewind()?;
    let temp = variant.join(".pending-rmsnorm.safetensors");
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result: Result<(), Box<dyn Error>> = (|| {
        if io::copy(&mut (&mut source).take(offset), &mut output)? != offset {
            return Err("short prefix".into());
        }
        source.read_exact(&mut raw)?;
        output.write_all(&[0, 0])?;
        let tail = io::copy(&mut source, &mut output)?;
        if offset + 2 + tail != first.len() {
            return Err("short suffix".into());
        }
        output.sync_all()?;
        // Independently compare the untouched regions before publishing the replacement.
        for (option, boundary) in [("--bytes", offset), ("--ignore-initial", offset + 2)] {
            if !Command::new("cmp")
                .args([option, &boundary.to_string(), "--"])
                .arg(parent)
                .arg(&temp)
                .status()?
                .success()
            {
                return Err("unregistered checkpoint bytes changed".into());
            }
        }
        let mut word = [255u8; 2];
        let mut check = File::open(&temp)?;
        check.seek(SeekFrom::Start(offset))?;
        check.read_exact(&mut word)?;
        if word != [0, 0] {
            return Err("edited gain is not BF16 positive zero".into());
        }
        let digest = sha256(&temp)?;
        fs::rename(&temp, &target)?;
        File::open(variant)?.sync_all()?;
        println!(
            r#"{{"tensor":"model.norm.weight","index":{index},"before":{value},"after":0,"offset":{offset},"parent_sha256":"{PARENT_SHA}","sha256":"{digest}"}}"#
        );
        Ok(())
    })();
    if result.is_err() && temp.exists() {
        fs::remove_file(temp)?;
    }
    result
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 5 {
        return Err(
            "usage: weight-patch PARENT_SAFETENSORS FRESH_REGISTRY_FORK INDEX ORIGINAL_GAIN".into(),
        );
    }
    run(
        Path::new(&args[1]),
        Path::new(&args[2]),
        args[3].parse()?,
        args[4].parse()?,
    )
}
