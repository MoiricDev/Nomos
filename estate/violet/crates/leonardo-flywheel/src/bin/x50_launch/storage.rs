use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::ledger::Ledger;

pub struct Archive {
    pub root: PathBuf,
    lock: File,
}

impl Archive {
    pub fn open(root: &Path) -> Result<Self> {
        ensure!(root.is_absolute(), "campaign archive path must be absolute");
        match fs::DirBuilder::new().mode(0o700).create(root) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let meta = fs::symlink_metadata(root)?;
        ensure!(
            meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
            "campaign archive must be a private directory"
        );
        let root = root.canonicalize()?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(root.join("lock"))?;
        lock.try_lock()
            .context("campaign is already locked by another operator")?;
        Ok(Self { root, lock })
    }

    pub fn read(&self) -> Result<Ledger> {
        match fs::read(self.root.join("ledger.json")) {
            Ok(bytes) => {
                let ledger: Ledger = serde_json::from_slice(&bytes)?;
                ledger.validate()?;
                Ok(ledger)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Ledger::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn write(&self, ledger: &Ledger) -> Result<()> {
        ledger.validate()?;
        let temporary = self.root.join("ledger.pending-write");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary)?;
        serde_json::to_writer_pretty(&mut file, ledger)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(temporary, self.root.join("ledger.json"))?;
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }
}

impl Drop for Archive {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}
