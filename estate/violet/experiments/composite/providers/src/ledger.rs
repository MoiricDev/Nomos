use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Error, ProviderResult, digest, json_bytes, read};

const PROVIDER_LIMIT: usize = 320;

pub struct CaseLedger {
    root: PathBuf,
    stage: PathBuf,
    receipt: PathBuf,
    _case_lock: File,
}

fn private_dir(path: &Path) -> ProviderResult<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|_| Error("ledger_directory_failed"))
}

fn locked(path: &Path) -> ProviderResult<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map_err(|_| Error("ledger_lock_failed"))?;
    file.lock().map_err(|_| Error("ledger_lock_failed"))?;
    Ok(file)
}

fn sync_directory(path: &Path) -> ProviderResult<()> {
    File::open(path)
        .and_then(|file| file.sync_all())
        .map_err(|_| Error("ledger_sync_failed"))
}

fn timestamp() -> ProviderResult<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error("clock_failed"))?
        .as_secs())
}

impl CaseLedger {
    pub fn open(archive: &Path, stage: &str, id: &str) -> ProviderResult<Self> {
        let root = archive.join("attempts");
        let stage = root.join(stage);
        private_dir(&stage)?;
        // The parent directory must survive a crash along with its newly created child.
        sync_directory(archive.parent().ok_or(Error("ledger_directory_failed"))?)?;
        sync_directory(archive)?;
        sync_directory(&root)?;
        let name = digest(id.as_bytes());
        let receipt = stage.join(format!("{name}.json"));
        let case_lock = locked(&stage.join(format!("{name}.lock")))?;
        Ok(Self {
            root,
            stage,
            receipt,
            _case_lock: case_lock,
        })
    }

    pub fn existing(&self, identity: &Value) -> ProviderResult<Option<Value>> {
        if !self
            .receipt
            .try_exists()
            .map_err(|_| Error("ledger_read_failed"))?
        {
            return Ok(None);
        }
        let mut row: Value = serde_json::from_slice(&read(&self.receipt, 512 * 1024)?)
            .map_err(|_| Error("ledger_read_failed"))?;
        if identity
            .as_object()
            .ok_or(Error("invalid_identity"))?
            .iter()
            .any(|(k, v)| row[k] != *v)
        {
            return Err(Error("ledger_input_conflict"));
        }
        match row["status"].as_str() {
            Some("reserved") => {
                // The case lock excludes live calls. A reserved attempt here ended without a receipt.
                row["status"] = json!("interrupted");
                row["error"] = json!("reservation_without_terminal_receipt");
                self.complete(&mut row)?;
            }
            Some("completed" | "failed" | "interrupted") => (),
            _ => return Err(Error("ledger_read_failed")),
        }
        Ok(Some(row))
    }

    pub fn reserve(&self, mut identity: Value, cap: Option<usize>) -> ProviderResult<Value> {
        let _global = locked(&self.root.join("budget.lock"))?;
        if let Some(cap) = cap {
            let count = count_receipts(&self.stage)?;
            let mut total = 0;
            for stage in [
                "qualification",
                "development",
                "bounded",
                "humanevalfix",
                "swe",
            ] {
                let directory = self.root.join(stage);
                if directory
                    .try_exists()
                    .map_err(|_| Error("ledger_read_failed"))?
                {
                    total += count_receipts(&directory)?;
                }
            }
            if count >= cap || total >= PROVIDER_LIMIT {
                return Err(Error("luna_budget_exhausted"));
            }
            identity["stage_attempt"] = json!(count + 1);
            identity["luna_attempt"] = json!(total + 1);
        }
        identity["status"] = json!("reserved");
        identity["reserved_at_unix"] = json!(timestamp()?);
        output(&self.receipt, &json_bytes(&identity))?;
        Ok(identity)
    }

    pub fn complete(&self, receipt: &mut Value) -> ProviderResult<()> {
        receipt["finished_at_unix"] = json!(timestamp()?);
        write_atomic(&self.receipt, &json_bytes(receipt), true)
    }
}

fn count_receipts(directory: &Path) -> ProviderResult<usize> {
    let mut count = 0;
    for entry in std::fs::read_dir(directory).map_err(|_| Error("ledger_read_failed"))? {
        let entry = entry.map_err(|_| Error("ledger_read_failed"))?;
        if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            count += 1;
        }
    }
    Ok(count)
}

fn write_atomic(destination: &Path, data: &[u8], replace: bool) -> ProviderResult<()> {
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| Error("output_write_failed"))?;
    temp.write_all(data)
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|_| Error("output_write_failed"))?;
    if replace {
        temp.persist(destination)
            .map_err(|_| Error("output_write_failed"))?;
    } else {
        match temp.persist_noclobber(destination) {
            Ok(_) => (),
            Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => {
                if read(destination, data.len() as u64)? != data {
                    return Err(Error("output_conflict"));
                }
            }
            Err(_) => return Err(Error("output_write_failed")),
        }
    }
    sync_directory(parent)
}

pub fn output(destination: &Path, data: &[u8]) -> ProviderResult<()> {
    write_atomic(destination, data, false)
}

pub struct OutputLock {
    pub existing: bool,
    _file: File,
}

impl OutputLock {
    pub fn acquire(archive: &Path, destination: &Path) -> ProviderResult<Self> {
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()
            .map_err(|_| Error("output_directory_missing"))?;
        let file_name = destination
            .file_name()
            .ok_or(Error("output_path_invalid"))?;
        let resolved = parent.join(file_name);
        let directory = archive.join("output-locks");
        private_dir(&directory)?;
        let key = digest(resolved.as_os_str().as_encoded_bytes());
        let file = locked(&directory.join(format!("{key}.lock")))?;
        let existing = match std::fs::symlink_metadata(destination) {
            Ok(metadata) if metadata.is_file() => true,
            Ok(_) => return Err(Error("output_conflict")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err(Error("output_path_invalid")),
        };
        Ok(Self {
            existing,
            _file: file,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_or_abandoned_attempts_consume_budget_and_are_reusable() {
        let stage = "qualification";
        let dir = tempfile::tempdir().unwrap();
        let first = json!({"id":"first", "input_sha256":"a"});
        let use_ledger = |id| CaseLedger::open(dir.path(), stage, id).unwrap();
        {
            let attempt = use_ledger("first");
            assert!(attempt.existing(&first).unwrap().is_none());
            assert_eq!(
                attempt.reserve(first.clone(), Some(1)).unwrap()["luna_attempt"],
                1
            );
        }
        assert_eq!(
            use_ledger("first").existing(&first).unwrap().unwrap()["status"],
            "interrupted"
        );
        assert_eq!(
            use_ledger("first").existing(&json!({"id":"first", "input_sha256":"b"})),
            Err(Error("ledger_input_conflict"))
        );
        assert_eq!(
            use_ledger("second").reserve(json!({"id":"second"}), Some(1)),
            Err(Error("luna_budget_exhausted"))
        );
    }

    #[test]
    fn existing_output_is_reusable_only_with_matching_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result.json");
        output(&path, b"first").unwrap();
        output(&path, b"first").unwrap();
        assert_eq!(output(&path, b"other"), Err(Error("output_conflict")));
        assert_eq!(std::fs::read(path).unwrap(), b"first");
    }
}
