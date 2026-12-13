//! Thin async SQLite WAL `fileId` catalog facade delegating to upstream `hephaestus-store-sqlite`.

use hephaestus_core::{BlobDigest, SealedBundle};
use hephaestus_store::{
    BlobLocation as UpstreamBlobLocation, CatalogStats as UpstreamCatalogStats, CatalogStore,
    StoreError,
};
use hephaestus_store_sqlite::{SqliteStore, restore_ltx_snapshot_zstd};
use std::path::Path;
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("hephaestus catalog error: {0}")]
    Store(#[from] StoreError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlobLocation {
    Inline(Vec<u8>),
    Packed {
        gdrive_file_id: String,
        bundle_id: String,
        byte_offset: u64,
        byte_len: u32,
    },
}

impl From<UpstreamBlobLocation> for BlobLocation {
    fn from(loc: UpstreamBlobLocation) -> Self {
        match loc {
            UpstreamBlobLocation::Inline(bytes) => Self::Inline(bytes),
            UpstreamBlobLocation::Packed {
                object_id,
                bundle_id,
                byte_offset,
                byte_len,
            } => Self::Packed {
                gdrive_file_id: object_id,
                bundle_id,
                byte_offset,
                byte_len,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogStats {
    pub inline_count: u64,
    pub packed_count: u64,
    pub bundle_count: u64,
}

impl From<UpstreamCatalogStats> for CatalogStats {
    fn from(s: UpstreamCatalogStats) -> Self {
        Self {
            inline_count: s.inline_count,
            packed_count: s.packed_count,
            bundle_count: s.bundle_count,
        }
    }
}

/// Authoritative SQLite WAL `fileId` catalog (`page_size = 16384`) backed by `SqliteStore`
/// (all blocking SQLite operations run on `tokio::task::spawn_blocking`).
#[derive(Clone)]
pub struct DriveCatalog {
    inner: SqliteStore,
}

impl DriveCatalog {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CatalogError> {
        Ok(Self {
            inner: SqliteStore::open(path)?,
        })
    }

    pub fn open_in_memory() -> Result<Self, CatalogError> {
        Ok(Self {
            inner: SqliteStore::open_in_memory()?,
        })
    }

    pub(crate) fn into_upstream_arc(self) -> Arc<dyn CatalogStore> {
        Arc::new(self.inner)
    }

    pub fn page_size(&self) -> Result<u32, CatalogError> {
        Ok(self.inner.page_size()?)
    }

    pub async fn put_inline(&self, hash: &[u8; 32], data: &[u8]) -> Result<(), CatalogError> {
        let digest = BlobDigest(*hash);
        self.inner.put_inline(&digest, data).await?;
        Ok(())
    }

    pub async fn contains(&self, hash: &[u8; 32]) -> Result<bool, CatalogError> {
        let digest = BlobDigest(*hash);
        Ok(self.inner.contains_blob(&digest).await?)
    }

    pub async fn lookup(&self, hash: &[u8; 32]) -> Result<Option<BlobLocation>, CatalogError> {
        let digest = BlobDigest(*hash);
        Ok(self
            .inner
            .lookup_blob(&digest)
            .await?
            .map(BlobLocation::from))
    }

    pub async fn record_bundle(
        &mut self,
        bundle: &SealedBundle,
        gdrive_file_id: &str,
    ) -> Result<(), CatalogError> {
        self.inner.record_bundle(bundle, gdrive_file_id).await?;
        Ok(())
    }

    pub async fn checkpoint_wal_passive(&self) -> Result<(), CatalogError> {
        self.inner.checkpoint_wal().await?;
        Ok(())
    }

    pub async fn stats(&self) -> Result<CatalogStats, CatalogError> {
        Ok(self.inner.stats().await?.into())
    }

    pub async fn export_snapshot_zstd(
        &self,
        _stage_path: impl AsRef<Path>,
    ) -> Result<Vec<u8>, CatalogError> {
        Ok(self.inner.export_ltx_snapshot_zstd().await?)
    }

    pub fn restore_snapshot_zstd(
        zstd_bytes: &[u8],
        dest_path: impl AsRef<Path>,
    ) -> Result<Self, CatalogError> {
        Ok(Self {
            inner: restore_ltx_snapshot_zstd(zstd_bytes, dest_path)?,
        })
    }
}
