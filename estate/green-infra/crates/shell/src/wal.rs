use green_reconciler::engine::WalRecord;
use std::future::Future;
use std::path::Path;
use thiserror::Error;
use tokio::fs::{File, OpenOptions};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Error)]
pub enum WalError {
    #[error("WAL I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("WAL JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Durable write-ahead log sink supporting Group Commit batching.
pub trait WalStorage: Send {
    fn commit_batch(
        &mut self,
        deltas: &[WalRecord],
    ) -> impl Future<Output = Result<(), WalError>> + Send;
}

/// In-memory WAL adapter for unit and runtime tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryWal {
    pub batches_committed: usize,
    pub records: Vec<WalRecord>,
}

impl WalStorage for MemoryWal {
    async fn commit_batch(&mut self, deltas: &[WalRecord]) -> Result<(), WalError> {
        if deltas.is_empty() {
            return Ok(());
        }
        self.batches_committed += 1;
        self.records.extend(deltas.iter().cloned());
        Ok(())
    }
}

/// Append-only newline-delimited JSON WAL performing one `sync_data` per batch.
pub struct JsonlFileWal {
    file: File,
    pub batches_committed: usize,
    pub records_committed: usize,
}

impl JsonlFileWal {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, WalError> {
        if let Some(parent) = path.as_ref().parent().filter(|p| !p.as_os_str().is_empty()) {
            tokio::fs::create_dir_all(parent).await?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await?;
        Ok(Self {
            file,
            batches_committed: 0,
            records_committed: 0,
        })
    }

    /// Loads WAL records from `path`, returning empty if absent and safely ignoring
    /// a torn trailing line that lacked a newline terminator on crash.
    pub async fn load_records(path: impl AsRef<Path>) -> Result<Vec<WalRecord>, WalError> {
        let content = match tokio::fs::read_to_string(path).await {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(WalError::Io(err)),
        };

        let ends_with_newline = content.ends_with('\n');
        let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
        let mut records = Vec::with_capacity(lines.len());

        for (idx, line) in lines.iter().enumerate() {
            let is_unterminated_tail = idx + 1 == lines.len() && !ends_with_newline;
            match serde_json::from_str::<WalRecord>(line) {
                Ok(rec) => records.push(rec),
                Err(_) if is_unterminated_tail => break,
                Err(err) => return Err(WalError::Json(err)),
            }
        }
        Ok(records)
    }
}

impl WalStorage for JsonlFileWal {
    async fn commit_batch(&mut self, deltas: &[WalRecord]) -> Result<(), WalError> {
        if deltas.is_empty() {
            return Ok(());
        }
        let mut buf = Vec::with_capacity(deltas.len() * 192);
        for rec in deltas {
            serde_json::to_writer(&mut buf, rec)?;
            buf.push(b'\n');
        }
        self.file.write_all(&buf).await?;
        self.file.flush().await?;
        self.file.sync_data().await?;
        self.batches_committed += 1;
        self.records_committed += deltas.len();
        Ok(())
    }
}
