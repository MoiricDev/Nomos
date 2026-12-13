#[path = "../confirmation/expression.rs"]
mod expression;
#[path = "../confirmation/generate.rs"]
mod generate;
#[path = "../confirmation/stream.rs"]
mod stream;
use expression::Case;
use generate::{Seen, Stratum};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(Deserialize, Serialize)]
struct Request {
    id: String,
    case: Case,
}
#[derive(Serialize)]
struct Oracle {
    id: String,
    group: String,
    case: Case,
    expected: Vec<i32>,
    original_bits: String,
    valid_bits: Vec<String>,
    stratum: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    fixture_id: Option<String>,
}
#[derive(Serialize)]
struct Identity {
    id: String,
    stratum: &'static str,
    #[serde(flatten)]
    grouping: Grouping,
}
#[derive(Deserialize, Serialize)]
struct Grouping {
    root: String,
    projection: String,
    behavior: String,
}
fn hash_parts(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p)
    }
    h.finalize().into()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn digest(v: &impl Serialize) -> Result<String> {
    Ok(hex(&hash_parts(&[&serde_json::to_vec(
        &serde_json::to_value(v)?,
    )?])))
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("invalid {k}").into())
}
fn binding(v: &Value) -> Result<Vec<u8>> {
    let b = fs::read(text(v, "path")?)?;
    if hex(&hash_parts(&[&b])) != text(v, "sha256")? {
        return Err("artifact digest mismatch".into());
    }
    Ok(b)
}
fn validate(d: &Value, key: &[u8], commitment: &str) -> Result<()> {
    if text(d, "schema")? != "violet/composite-confirmation-freeze/v1"
        || text(d, "decision")? != "advance"
        || d.get("development_cases").and_then(Value::as_u64) != Some(32)
    {
        return Err("selection not frozen for complete development gate".into());
    }
    let revision = text(d, "campaign_revision")?;
    if revision.len() != 40 || !revision.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid campaign revision".into());
    }
    if text(d, "confirmation_key_sha256")? != commitment
        || text(d, "confirmation_key_sha256")? != hex(&hash_parts(&[key]))
        || key.len() != 32
    {
        return Err("key commitment mismatch".into());
    }
    text(d, "chosen_arm")?;
    binding(d.get("candidate").ok_or("candidate missing")?)?;
    let controls = d
        .get("controls")
        .and_then(Value::as_array)
        .ok_or("controls missing")?;
    if controls.len() < 2 {
        return Err("two controls required".into());
    }
    let mut arms = std::collections::HashSet::new();
    arms.insert(text(d, "chosen_arm")?);
    for c in controls {
        if !arms.insert(text(c, "arm")?) {
            return Err("duplicate control arm".into());
        }
        binding(c)?;
    }
    let packets = d
        .get("development_packets")
        .and_then(Value::as_array)
        .ok_or("packets missing")?;
    if packets.len() != 2 {
        return Err("two dev blocks required".into());
    }
    for p in packets {
        binding(p)?;
    }
    binding(d.get("source").ok_or("source artifact missing")?)?;
    let record: Value = serde_json::from_slice(&binding(
        d.get("decision_record").ok_or("decision record missing")?,
    )?)?;
    if record.get("decision") != d.get("decision")
        || record.get("chosen_arm") != d.get("chosen_arm")
        || record.get("campaign_revision") != d.get("campaign_revision")
        || record.get("candidate_sha256") != d.get("candidate").and_then(|x| x.get("sha256"))
        || record.get("controls") != d.get("controls")
        || record.get("development_packets") != d.get("development_packets")
    {
        return Err("decision record does not bind frozen selection".into());
    }
    Ok(())
}
fn read_identities(path: &Value, expected: usize, historical: bool, seen: &mut Seen) -> Result<()> {
    let bytes = binding(path)?;
    let values: Vec<Value> = if historical {
        serde_json::from_slice::<Value>(&bytes)?
            .get("identities")
            .and_then(Value::as_array)
            .ok_or("historical identities missing")?
            .clone()
    } else {
        std::str::from_utf8(&bytes)?
            .lines()
            .map(serde_json::from_str)
            .collect::<std::result::Result<_, _>>()?
    };
    if values.len() != expected {
        return Err("exclusion count mismatch".into());
    }
    for v in values {
        let g: Grouping = serde_json::from_value(
            json!({"root":text(&v,"root")?,"projection":text(&v,"projection")?,"behavior":text(&v,"behavior")?}),
        )?;
        if [&g.root, &g.projection, &g.behavior]
            .iter()
            .any(|x| x.len() != 64 || !x.bytes().all(|c| c.is_ascii_hexdigit()))
            || !seen.insert_historical(&g)
        {
            return Err("invalid or duplicate excluded identity".into());
        }
    }
    Ok(())
}
fn write_rows<T: Serialize>(p: &Path, rows: impl IntoIterator<Item = T>) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(p)?;
    for r in rows {
        writeln!(f, "{}", serde_json::to_string(&r)?)?
    }
    f.sync_all()?;
    Ok(())
}
fn run() -> Result<()> {
    let a: Vec<String> = env::args().collect();
    if a.len() != 5 {
        return Err(
            "usage: confirmation FROZEN_JSON FROZEN_SHA256 KEY_FILE NEW_PRIVATE_DIRECTORY".into(),
        );
    }
    let raw = fs::read(&a[1])?;
    if hex(&hash_parts(&[&raw])) != a[2] {
        return Err("freeze digest mismatch".into());
    }
    let d: Value = serde_json::from_slice(&raw)?;
    let key = fs::read(&a[3])?;
    validate(
        &d,
        &key,
        "c96981d6429e737330f0c58303c1a538a450a03e07cd773abd81cbe73556be48",
    )?;
    let exclusions = d.get("exclusions").ok_or("exclusions missing")?;
    let mut seen = Seen::default();
    read_identities(
        exclusions.get("historical").ok_or("historical missing")?,
        640,
        true,
        &mut seen,
    )?;
    read_identities(
        exclusions.get("train").ok_or("train missing")?,
        512,
        false,
        &mut seen,
    )?;
    read_identities(
        exclusions.get("development").ok_or("development missing")?,
        128,
        false,
        &mut seen,
    )?;
    let out = Path::new(&a[4]);
    let mut b = fs::DirBuilder::new();
    b.mode(0o700).create(out)?;
    for slots in 3..=6 {
        let stratum = if slots <= 4 {
            Stratum::Matched
        } else {
            Stratum::Shift
        };
        let block = generate::generate(
            &key,
            slots,
            &format!("composite/confirmation/slots-{slots}"),
            &[(stratum, 22)],
            &mut seen,
        )?;
        let rows = block.rows;
        write_rows(
            &out.join(format!("{slots}-public.jsonl")),
            rows.iter().map(|r| &r.request),
        )?;
        write_rows(
            &out.join(format!("{slots}-oracle.jsonl")),
            rows.iter().map(|r| &r.oracle),
        )?;
        write_rows(
            &out.join(format!("{slots}-identities.jsonl")),
            rows.iter().map(|r| &r.identity),
        )?;
    }
    write_rows(
        &out.join("freeze.jsonl"),
        [
            json!({"freeze_sha256":a[2],"counts":{"3":22,"4":22,"5":22,"6":22},"status":"private-generated-not-released"}),
        ],
    )?;
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("confirmation: {e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn freeze_stage_rejects_missing_and_mismatched_key() {
        let key = [3u8; 32];
        assert!(validate(&json!({}), &key, "bad").is_err());
        let d = json!({"schema":"violet/composite-confirmation-freeze/v1","decision":"advance","development_cases":32,"campaign_revision":"0123456789012345678901234567890123456789","confirmation_key_sha256":"bad","chosen_arm":"x"});
        assert!(validate(&d, &key, "bad").is_err());
    }
    #[test]
    fn freeze_binds_decision_and_artifact_bytes() {
        let dir =
            std::env::temp_dir().join(format!("violet-freeze-selftest-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let make = |name: &str| {
            let path = dir.join(name);
            std::fs::write(&path, name).unwrap();
            json!({"path":path.to_str().unwrap(),"sha256":hex(&hash_parts(&[name.as_bytes()]))})
        };
        let candidate = make("candidate");
        let mut c1 = make("control1");
        c1["arm"] = json!("luna");
        let mut c2 = make("control2");
        c2["arm"] = json!("local");
        let controls = json!([c1, c2]);
        let packets = json!([make("packet1"), make("packet2")]);
        let source = make("source");
        let revision = "0123456789012345678901234567890123456789";
        let record = json!({"decision":"advance","chosen_arm":"candidate","campaign_revision":revision,"candidate_sha256":candidate["sha256"],"controls":controls,"development_packets":packets});
        let path = dir.join("record");
        let bytes = serde_json::to_vec(&record).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let key = [7u8; 32];
        let commitment = hex(&hash_parts(&[&key]));
        let d = json!({"schema":"violet/composite-confirmation-freeze/v1","decision":"advance","development_cases":32,"campaign_revision":revision,"confirmation_key_sha256":commitment,"chosen_arm":"candidate","candidate":candidate,"controls":controls,"development_packets":packets,"source":source,"decision_record":{"path":path.to_str().unwrap(),"sha256":hex(&hash_parts(&[&bytes]))}});
        assert!(validate(&d, &key, &commitment).is_ok());
        let mut rejected = d.clone();
        rejected["decision"] = json!("stop");
        assert!(validate(&rejected, &key, &commitment).is_err());
        std::fs::write(dir.join("candidate"), "changed").unwrap();
        assert!(validate(&d, &key, &commitment).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[allow(dead_code)]
    mod independent {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/bin/audit.rs"));
    }
    #[test]
    fn synthetic_full_audit_rejects_projection_tamper() {
        let dir =
            std::env::temp_dir().join(format!("violet-audit-selftest-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let generated = dir.join("generated");
        std::fs::create_dir(&generated).unwrap();
        let mut seen = Seen::default();
        for width in 3..=6 {
            let typ = if width <= 4 {
                Stratum::Matched
            } else {
                Stratum::Shift
            };
            let block = generate::generate(
                &[0x93; 32],
                width,
                &format!("synthetic/{width}"),
                &[(typ, 22)],
                &mut seen,
            )
            .unwrap();
            write_rows(
                &generated.join(format!("{width}-public.jsonl")),
                block.rows.iter().map(|r| &r.request),
            )
            .unwrap();
            write_rows(
                &generated.join(format!("{width}-oracle.jsonl")),
                block.rows.iter().map(|r| &r.oracle),
            )
            .unwrap();
            write_rows(
                &generated.join(format!("{width}-identities.jsonl")),
                block.rows.iter().map(|r| &r.identity),
            )
            .unwrap();
        }
        let mut next = 0u64;
        let mut exclusions = serde_json::Map::new();
        for (name, count) in [("historical", 640), ("train", 512), ("development", 128)] {
            let mut data = Vec::new();
            for _ in 0..count {
                next += 1;
                data.push(json!({"root":format!("{next:064x}"),"projection":format!("{:064x}",next+2000),"behavior":format!("{:064x}",next+4000)}));
            }
            let path = dir.join(name);
            let bytes = if name == "historical" {
                serde_json::to_vec(&json!({"identities":data})).unwrap()
            } else {
                data.iter()
                    .map(|v| format!("{v}\n"))
                    .collect::<String>()
                    .into_bytes()
            };
            std::fs::write(&path, &bytes).unwrap();
            exclusions.insert(
                name.to_string(),
                json!({"path":path.to_str().unwrap(),"sha256":hex(&hash_parts(&[&bytes]))}),
            );
        }
        let freeze = serde_json::to_vec(&json!({"exclusions":exclusions})).unwrap();
        let frozen = dir.join("freeze.json");
        std::fs::write(&frozen, &freeze).unwrap();
        let sha = hex(&hash_parts(&[&freeze]));
        write_rows(
            &generated.join("freeze.jsonl"),
            [json!({"freeze_sha256":sha})],
        )
        .unwrap();
        let report = dir.join("audit.json");
        let mut args = vec![
            "audit".to_string(),
            generated.to_str().unwrap().into(),
            frozen.to_str().unwrap().into(),
            sha,
            report.to_str().unwrap().into(),
        ];
        independent::run_args(&args).unwrap();
        let r: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
        assert_eq!(r["cases"], 88);
        let p = generated.join("3-public.jsonl");
        let mut bytes = std::fs::read(&p).unwrap();
        let offset = bytes.iter().position(|b| *b == b'{').unwrap();
        bytes[offset] = b'[';
        std::fs::write(&p, bytes).unwrap();
        args[4] = dir.join("bad.json").to_str().unwrap().into();
        assert!(independent::run_args(&args).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn synthetic_generation_has_requested_width_and_three_branch_family() {
        let mut seen = Seen::default();
        for n in 3..=6 {
            let typ = if n <= 4 {
                Stratum::Matched
            } else {
                Stratum::Shift
            };
            let b = generate::generate(&[7; 32], n, &format!("test/{n}"), &[(typ, 22)], &mut seen)
                .unwrap();
            assert_eq!(b.rows.len(), 22);
            let value = serde_json::to_value(&b.rows[0].request).unwrap();
            assert_eq!(value["case"]["choices"].as_array().unwrap().len(), n);
            fn branches(v: &Value) -> usize {
                match v {
                    Value::Object(m) => {
                        usize::from(m.get("node") == Some(&json!("branch")))
                            + m.values().map(branches).sum::<usize>()
                    }
                    Value::Array(a) => a.iter().map(branches).sum(),
                    _ => 0,
                }
            }
            assert_eq!(branches(&value["case"]["ast"]), 3);
        }
    }
}
