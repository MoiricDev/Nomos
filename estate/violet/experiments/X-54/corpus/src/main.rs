#![forbid(unsafe_code)]
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
mod donors;
mod practice;
mod assemble;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Sample {
    episode: String,
    family: String,
    turn: usize,
    role: String,
    origin: String,
    row: Value,
}
fn digest(bytes: &[u8]) -> String { format!("{:x}",Sha256::digest(bytes)) }
fn emit(path: &Path, rows: impl IntoIterator<Item = Value>) -> Result<()> {
    let mut w = BufWriter::new(File::create_new(path)?);
    for row in rows { serde_json::to_writer(&mut w,&row)?; w.write_all(b"\n")?; }
    w.flush()?;
    Ok(())
}
fn save(path: &Path, value: &Value) -> Result<()> {
    let mut f = File::create_new(path)?;
    writeln!(f,"{}",serde_json::to_string_pretty(value)?)?;
    Ok(())
}
fn samples(path: &Path) -> Result<Vec<Sample>> {
    BufReader::new(File::open(path)?).lines().map(|line| Ok(serde_json::from_str(&line?)?)).collect()
}
fn jsonlines(path: &Path) -> Result<Vec<Value>> {
    BufReader::new(File::open(path)?).lines().map(|line| Ok(serde_json::from_str(&line?)?)).collect()
}
fn array<'a>(v: &'a Value, k:&str)->Result<&'a Vec<Value>> {v[k].as_array().with_context(||format!("missing array {k}"))}
fn string<'a>(v: &'a Value,k:&str)->Result<&'a str>{v[k].as_str().with_context(||format!("missing string {k}"))}
fn dialogue(episode:&str,family:&str,turn:usize,origin:&str,prompt:Vec<Value>,reply:&str)->Sample {
    Sample{episode:episode.into(),family:family.into(),turn,role:"dialogue".into(),origin:origin.into(),row:json!({
        "prompt":prompt,"completion":[{"role":"assistant","content":reply}]})}
}
fn role_sample(episode:&str,family:&str,turn:usize,role:&str,origin:&str,mut row:Value)->Sample{
    let fields=json!({"split":"train","episode":episode,"family":family,"turn":turn,"role":role,"origin":origin});
    row.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    Sample{episode:episode.into(),family:family.into(),turn,role:role.into(),origin:origin.into(),row}
}
fn main()->Result<()> {
    let args:Vec<_>=std::env::args_os().skip(1).map(PathBuf::from).collect();
    match args.as_slice() {
        [cmd,role,item,input] if cmd==Path::new("project")=>{println!("{}",practice::project(role.to_str().context("role")?,item.to_str().context("item")?,&serde_json::from_slice(&fs::read(input)?)?)?);Ok(())},
        [cmd,sgd,manifest,oa,dest] if cmd==Path::new("donors")=>donors::run(sgd,manifest,oa,dest),
        [cmd,dest] if cmd==Path::new("fixtures")=>practice::fixtures(dest),
        [cmd,xtask,fixtures,out] if cmd==Path::new("replay")=>practice::export(xtask,fixtures,out),
        [cmd,pool,out] if cmd==Path::new("arm-a")=>assemble::write("a",pool,None,None,out),
        [cmd,pool,replay,out] if cmd==Path::new("arm-b")=>assemble::write("b",pool,Some(replay),None,out),
        [cmd,pool,replay,interactive,out] if cmd==Path::new("arm-c")=>assemble::write("c",pool,Some(replay),Some(interactive),out),
        _=>bail!("usage: x54-corpus donors SGD_ROOT PINNED_INVENTORY OASST_TRAIN OUTPUT | fixtures DIR | replay XTASK FIXTURE_DIR OUTPUT | arm-a DONORS OUT | arm-b DONORS REPLAY OUT | arm-c DONORS REPLAY INTERACTIVE OUT"),
    }
}
