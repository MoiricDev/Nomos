use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;

type Joint = (Vec<u64>, String, String);
type Member = (String, String);
type Count = [u64; 2];

#[derive(Debug, Deserialize)]
struct Inventory {
    checkpoints: Vec<ManifestRef>,
}

#[derive(Debug, Deserialize)]
struct ManifestRef {
    id: String,
    manifest: FileRef,
}

#[derive(Debug, Deserialize)]
struct FileRef {
    path: String,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    tensors: Vec<Tensor>,
}

#[derive(Debug, Deserialize)]
struct Tensor {
    name: String,
    locator: Value,
    shape: Vec<u64>,
    dtype: String,
    sha256: String,
    element_count: u64,
}

impl Tensor {
    fn identity(&self) -> Joint {
        (self.shape.clone(), self.dtype.clone(), self.sha256.clone())
    }
}

#[derive(Debug, Deserialize)]
struct Aliases {
    checkpoints: Vec<Checkpoint>,
}

#[derive(Debug, Deserialize)]
struct Checkpoint {
    id: String,
    aliases: Vec<Alias>,
}

#[derive(Debug, Deserialize)]
struct Alias {
    name: String,
    representative: String,
    same_content: bool,
}

#[derive(Debug, Deserialize)]
struct Pair {
    left: String,
    right: String,
    accounting: BTreeMap<String, [Count; 2]>,
    compatible_by_class: BTreeMap<String, Overlap>,
    without_duplicate_aliases: DedupPair,
}

#[derive(Debug, Deserialize)]
struct DedupPair {
    accounting: BTreeMap<String, [Count; 2]>,
    compatible_by_class: BTreeMap<String, Overlap>,
}

#[derive(Debug, Deserialize)]
struct Overlap {
    total: Count,
    same_bytes: Count,
}

#[derive(Debug, Deserialize)]
struct ContentClass {
    shape: Vec<u64>,
    dtype: String,
    sha256: String,
    elements_per_member: u64,
    members: Vec<Occurrence>,
}

#[derive(Debug, Deserialize)]
struct Occurrence {
    checkpoint: String,
    name: String,
    duplicate_alias: bool,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> T {
    let file = File::open(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_reader(BufReader::new(file)).unwrap()
}

fn read_rows<T: serde::de::DeserializeOwned>(path: &Path) -> impl Iterator<Item = T> {
    let file = File::open(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    BufReader::new(file)
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
}

fn manifests(survey: &Path) -> BTreeMap<String, Vec<Tensor>> {
    let mut releases = BTreeMap::new();
    for index in ["weights", "weights-supplement"] {
        let folder = survey.join(index);
        let inventory: Inventory = read_json(&folder.join("index.json"));
        for checkpoint in inventory
            .checkpoints
            .into_iter()
            .filter(|item| item.id != "cram/maze-unique/weight-edit-01")
        {
            let manifest: Manifest = read_json(&folder.join(checkpoint.manifest.path));
            let mut locators = BTreeSet::new();
            for tensor in &manifest.tensors {
                assert_eq!(tensor.element_count, tensor.shape.iter().product::<u64>());
                assert!(locators.insert(tensor.locator.to_string()));
            }
            assert!(releases.insert(checkpoint.id, manifest.tensors).is_none());
        }
    }
    assert_eq!(releases.len(), 22);
    assert_eq!(releases.values().map(Vec::len).sum::<usize>(), 2686);
    releases
}

fn bump(count: &mut Count, size: u64) {
    count[0] += 1;
    count[1] += size;
}

fn tally(filter: impl Iterator<Item = u64>) -> Count {
    let mut count = [0; 2];
    for size in filter {
        bump(&mut count, size);
    }
    count
}

fn side(
    left: &[&Tensor],
    right: &[&Tensor],
    expected: &BTreeMap<String, [Count; 2]>,
    index: usize,
) {
    let mut relevant: BTreeMap<&str, Count> = [
        ("missing_locator", [0; 2]),
        ("incompatible", [0; 2]),
        ("different_bytes", [0; 2]),
        ("same_bytes", [0; 2]),
    ]
    .into();
    for tensor in left {
        let identical = right
            .iter()
            .any(|other| tensor.locator == other.locator && tensor.identity() == other.identity());
        let compatible = right.iter().any(|other| {
            tensor.locator == other.locator
                && tensor.dtype == other.dtype
                && tensor.shape == other.shape
        });
        let named = right.iter().any(|other| tensor.locator == other.locator);
        let category = match (named, compatible, identical) {
            (true, true, true) => "same_bytes",
            (true, true, false) => "different_bytes",
            (true, false, false) => "incompatible",
            (false, false, false) => "missing_locator",
            _ => unreachable!(),
        };
        bump(relevant.get_mut(category).unwrap(), tensor.element_count);
    }
    for (class, count) in relevant {
        assert_eq!(count, expected[class][index], "{class}, side {index}");
    }
}

fn check_counts(pair: &BTreeMap<String, [Count; 2]>, classes: &BTreeMap<String, Overlap>) {
    let mut same = [0, 0];
    let mut total = [0, 0];
    for overlap in classes.values() {
        for i in 0..2 {
            same[i] += overlap.same_bytes[i];
            total[i] += overlap.total[i];
            assert!(overlap.same_bytes[i] <= overlap.total[i]);
        }
    }
    assert_eq!(same, pair["same_bytes"][0]);
    assert_eq!(
        total,
        [
            same[0] + pair["different_bytes"][0][0],
            same[1] + pair["different_bytes"][0][1]
        ]
    );
}

fn verify_pairs(
    directory: &Path,
    releases: &BTreeMap<String, Vec<Tensor>>,
    omit: &BTreeSet<Member>,
) -> usize {
    let mut checked = BTreeSet::new();
    for row in read_rows::<Pair>(&directory.join("literal-pairs.jsonl")) {
        assert!(row.left < row.right);
        let a: Vec<_> = releases[&row.left].iter().collect();
        let b: Vec<_> = releases[&row.right].iter().collect();
        side(&a, &b, &row.accounting, 0);
        side(&b, &a, &row.accounting, 1);
        check_counts(&row.accounting, &row.compatible_by_class);
        let kept = |id: &str, tensor: &&Tensor| !omit.contains(&(id.into(), tensor.name.clone()));
        let a: Vec<_> = a.into_iter().filter(|t| kept(&row.left, t)).collect();
        let b: Vec<_> = b.into_iter().filter(|t| kept(&row.right, t)).collect();
        side(&a, &b, &row.without_duplicate_aliases.accounting, 0);
        side(&b, &a, &row.without_duplicate_aliases.accounting, 1);
        check_counts(
            &row.without_duplicate_aliases.accounting,
            &row.without_duplicate_aliases.compatible_by_class,
        );
        assert!(checked.insert((row.left, row.right)));
    }
    assert_eq!(checked.len(), releases.len() * (releases.len() - 1) / 2);
    checked.len()
}

fn verify_classes(
    directory: &Path,
    releases: &BTreeMap<String, Vec<Tensor>>,
    omit: &BTreeSet<Member>,
) -> usize {
    let mut groups = BTreeMap::<Joint, BTreeSet<Member>>::new();
    for (id, tensors) in releases {
        for tensor in tensors {
            groups
                .entry(tensor.identity())
                .or_default()
                .insert((id.clone(), tensor.name.clone()));
        }
    }
    groups.retain(|_, members| members.iter().map(|m| &m.0).collect::<BTreeSet<_>>().len() > 1);
    let original = groups.len();
    for group in read_rows::<ContentClass>(&directory.join("content-classes.jsonl")) {
        assert_eq!(
            group.elements_per_member,
            group.shape.iter().product::<u64>()
        );
        let expected = groups
            .remove(&(group.shape, group.dtype, group.sha256))
            .unwrap();
        let mut actual = BTreeSet::new();
        for member in group.members {
            let key = (member.checkpoint, member.name);
            assert_eq!(member.duplicate_alias, omit.contains(&key));
            assert!(actual.insert(key));
        }
        assert_eq!(actual, expected);
    }
    assert!(groups.is_empty());
    original
}

fn verify_numerics(primary: &Path, replay: &Path) -> Count {
    let filename = "numeric-coordinates.jsonl";
    let a = read_rows::<Value>(&primary.join(filename)).collect::<Vec<_>>();
    let b = read_rows::<Value>(&replay.join(filename)).collect::<Vec<_>>();
    assert_eq!(a.len(), b.len());
    tally(a.iter().zip(&b).map(|(a, b)| {
        assert_close(a, b, "numeric-coordinate");
        a["elements"].as_u64().unwrap()
    }))
}

fn assert_close(a: &Value, b: &Value, key: &str) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(
                a.keys().collect::<Vec<_>>(),
                b.keys().collect::<Vec<_>>(),
                "{key}"
            );
            for (name, left) in a {
                assert_close(left, &b[name], name);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{key}");
            for (left, right) in a.iter().zip(b) {
                assert_close(left, right, key);
            }
        }
        (Value::Number(a), Value::Number(b)) if a.is_f64() && b.is_f64() => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!(
                (a - b).abs() <= 2e-10 * a.abs().max(b.abs()).max(1.0),
                "{key}: {a} vs {b}"
            );
        }
        (a, b) => assert_eq!(a, b, "{key}"),
    }
}

fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    assert_eq!(
        args.len(),
        3,
        "usage: check SURVEY_OBSERVATIONS PRIMARY REPLAY"
    );
    let survey = Path::new(&args[0]);
    let primary = Path::new(&args[1]);
    let replay = Path::new(&args[2]);

    let releases = manifests(survey);
    let result: Aliases = read_json(&primary.join("result.json"));
    let mut omit = BTreeSet::new();
    for row in result.checkpoints {
        let named: BTreeMap<_, _> = releases[&row.id]
            .iter()
            .map(|t| (t.name.as_str(), t))
            .collect();
        for alias in row.aliases {
            let same = named[alias.name.as_str()].identity()
                == named[alias.representative.as_str()].identity();
            assert_eq!(same, alias.same_content);
            if alias.same_content {
                omit.insert((row.id.clone(), alias.name));
            }
        }
    }
    let pairs = verify_pairs(primary, &releases, &omit);
    let classes = verify_classes(primary, &releases, &omit);
    for artifact in ["literal-pairs.jsonl", "content-classes.jsonl"] {
        assert_eq!(
            fs::read(primary.join(artifact)).unwrap(),
            fs::read(replay.join(artifact)).unwrap()
        );
    }
    let numerical = verify_numerics(primary, replay);
    let mut a: Value = read_json(&primary.join("result.json"));
    let mut b: Value = read_json(&replay.join("result.json"));
    for remove in ["numeric_engine", "artifacts"] {
        a.as_object_mut().unwrap().remove(remove);
        b.as_object_mut().unwrap().remove(remove);
    }
    assert_close(&a, &b, "result");
    println!(
        "{{\"releases\":{},\"strict_pairs\":{pairs},\"content_classes\":{classes},\"numeric_coordinates\":{},\"compared_elements_across_pairs\":{},\"verified_duplicate_aliases\":{}}}",
        releases.len(),
        numerical[0],
        numerical[1],
        omit.len()
    );
}
