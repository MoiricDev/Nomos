use drive_store::client::{DriveStoreError, PackedDriveStore};
use hephaestus_core::{ChangeId, CommitId, IdError, OpId, RepoId};
use hephaestus_store::{CatalogStore, CommitRef as HephaestusCommitRef, StoreError};
use hephaestus_store_sqlite::SqliteStore;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VcsStoreError {
    #[error("Hephaestus SQLite store error: {0}")]
    Store(#[from] StoreError),

    #[error("invalid VCS identifier: {0}")]
    InvalidId(#[from] IdError),

    #[error("backing Drive store error: {0}")]
    Drive(#[from] DriveStoreError),

    #[error("invalid BLAKE3 hex hash: {0}")]
    InvalidHash(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRef {
    pub repo: String,
    pub bookmark: String,
    pub change_id: String,
    pub commit_id: String,
    pub tree_blob_hash: String,
}

/// Authoritative VCS ref + content-addressed blob server backed by
/// `hephaestus_store_sqlite::SqliteStore` (`spawn_blocking`, WAL `page_size=16384`)
/// and `PackedDriveStore`.
pub struct VcsStore {
    refs_db: SqliteStore,
    blobs: PackedDriveStore,
}

impl VcsStore {
    pub fn open(refs_path: Option<&Path>, blobs: PackedDriveStore) -> Result<Self, VcsStoreError> {
        let refs_db = match refs_path {
            Some(path) => SqliteStore::open(path)?,
            None => SqliteStore::open_in_memory()?,
        };
        Ok(Self { refs_db, blobs })
    }

    pub async fn put_blob(&self, data: Vec<u8>) -> Result<String, VcsStoreError> {
        let hash = self.blobs.put_blob(data, false).await?;
        Ok(hex::encode(hash))
    }

    pub async fn flush(&self) -> Result<Option<String>, VcsStoreError> {
        let fid = self.blobs.flush_bundle().await?;
        let _ = self.blobs.checkpoint_wal().await;
        let _ = self.refs_db.checkpoint_wal().await;
        Ok(fid)
    }

    pub async fn stats(&self) -> Result<(u64, u64, u64, usize), VcsStoreError> {
        let s = self.blobs.stats().await?;
        let pending = self.blobs.pending_bytes().await;
        Ok((s.inline_count, s.packed_count, s.bundle_count, pending))
    }

    pub async fn get_blob(&self, hash_hex: &str) -> Result<Option<Vec<u8>>, VcsStoreError> {
        let raw = hex::decode(hash_hex).map_err(|_| VcsStoreError::InvalidHash(hash_hex.into()))?;
        let hash: [u8; 32] = raw
            .try_into()
            .map_err(|_| VcsStoreError::InvalidHash(hash_hex.into()))?;
        Ok(self.blobs.get_blob(&hash).await?)
    }

    pub async fn record_push(&self, commit: &CommitRef) -> Result<(), VcsStoreError> {
        let _ = self.flush().await?;
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis().min(u128::from(u64::MAX)) as u64)
            .unwrap_or(0);
        let op_seed = format!("op-{}", commit.commit_id);
        let h_ref = HephaestusCommitRef {
            repo_id: RepoId::parse(&commit.repo)?,
            bookmark: commit.bookmark.clone(),
            change_id: ChangeId::parse(&commit.change_id)?,
            commit_id: CommitId::parse(&commit.commit_id)?,
            op_id: OpId::parse(&op_seed)?,
            tree_blob_hash: commit.tree_blob_hash.clone(),
            updated_ms: now_ms,
        };
        self.refs_db.upsert_ref(&h_ref).await?;
        Ok(())
    }

    pub async fn list_refs(&self, repo: &str) -> Result<Vec<CommitRef>, VcsStoreError> {
        let repo_id = RepoId::parse(repo)?;
        let rows = self.refs_db.list_refs(&repo_id).await?;
        Ok(rows
            .into_iter()
            .map(|r| CommitRef {
                repo: r.repo_id.to_string(),
                bookmark: r.bookmark,
                change_id: r.change_id.to_string(),
                commit_id: r.commit_id.to_string(),
                tree_blob_hash: r.tree_blob_hash,
            })
            .collect())
    }
}
