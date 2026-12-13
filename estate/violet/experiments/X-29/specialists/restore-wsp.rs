//! Reverse one frozen WSP BF16 column in a private checkpoint copy.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, ExitCode};

const WIDTH: usize = 896;
const CHANNELS: u64 = 4864;
const CHANNEL: u64 = 247;
const TENSOR_OFFSET: u64 = 32_288 + 749_467_392;
const TARGET_SHA: &str = "604afc08e72937fd4bc84a4748c412c7b65239661779049f713edc99ae3feabd";
const PARENT_SHA: &str = "f9523886352217ded3aeeef552b381af79d568c6d49a4b9e423288cea56b0a44";
const EDIT_SHA: &str = "f2016366beda12e2f53ff2a525c6162ec6820ef83939dc689296f78522870100";

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn hash(path: &Path) -> Outcome<String> {
    let output = Command::new("sha256sum").arg("--").arg(path).output()?;
    if !output.status.success() {
        return Err("sha256sum failed".into());
    }
    Ok(std::str::from_utf8(&output.stdout)?
        .split_once(' ')
        .ok_or("invalid SHA-256 output")?
        .0
        .to_owned())
}

fn restore(target: &Path, edit_path: &Path, output: &Path) -> Outcome<()> {
    let source = target.join("model.safetensors");
    if hash(&source)? != TARGET_SHA || hash(edit_path)? != EDIT_SHA {
        return Err("frozen target checkpoint or WSP manifest changed".into());
    }
    let edit = fs::read(edit_path)?;
    if edit.len() != 12 + 4 * WIDTH
        || &edit[..8] != b"VWSPEDIT"
        || u64::from(u32::from_le_bytes(edit[8..12].try_into()?)) != CHANNEL
    {
        return Err("unexpected WSP manifest".into());
    }
    fs::create_dir(output)?;
    let file = output.join("model.safetensors");
    let status = Command::new("cp")
        .args(["--reflink=auto", "--"])
        .arg(&source)
        .arg(&file)
        .status()?;
    if !status.success() {
        return Err("target checkpoint copy failed".into());
    }
    let mut fork = OpenOptions::new().read(true).write(true).open(&file)?;
    let (before, after) = edit[12..].split_at(2 * WIDTH);
    let mut replaced = 0;
    for row in 0..WIDTH {
        let offset = TENSOR_OFFSET + 2 * (row as u64 * CHANNELS + CHANNEL);
        let range = 2 * row..2 * row + 2;
        let new = &after[range.clone()];
        let old = &before[range];
        let mut seen = [0; 2];
        fork.seek(SeekFrom::Start(offset))?;
        fork.read_exact(&mut seen)?;
        if seen != new {
            return Err(format!("edited word differs at row {row}").into());
        }
        fork.seek(SeekFrom::Start(offset))?;
        fork.write_all(old)?;
        replaced += usize::from(old != new);
    }
    fork.sync_all()?;
    if replaced != 895 || hash(&file)? != PARENT_SHA || hash(&source)? != TARGET_SHA {
        return Err("restored checkpoint or unchanged target digest disagrees".into());
    }
    for name in [
        "config.json",
        "generation_config.json",
        "tokenizer.json",
        "tokenizer_config.json",
    ] {
        fs::copy(target.join(name), output.join(name))?;
    }
    File::open(output)?.sync_all()?;
    println!(
        "{{\"restored_sha256\":\"{PARENT_SHA}\",\"target_sha256\":\"{TARGET_SHA}\",\"edit_manifest_sha256\":\"{EDIT_SHA}\",\"replaced_words\":{replaced},\"verified_column_words\":{WIDTH},\"channel\":{CHANNEL}}}"
    );
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [target, edit, output] = arguments.as_slice() else {
        eprintln!("usage: restore-wsp TARGET_CHECKPOINT EDIT_MANIFEST OUTPUT_CHECKPOINT");
        return ExitCode::FAILURE;
    };
    match restore(Path::new(target), Path::new(edit), Path::new(output)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
