//! Thin Drive CAS facade delegating to upstream `hephaestus-store-object`.

use crate::catalog::{CatalogError, CatalogStats, DriveCatalog};
use hephaestus_core::BlobDigest;
use hephaestus_store::StoreError;
use hephaestus_store_object::{GoogleDriveStore, PackedCasEngine};
use std::sync::Arc;
use thiserror::Error;

pub use hephaestus_store_object::{DriveHttpClient, GOOGLE_DRIVE_BASE_URL};

#[derive(Debug, Error)]
pub enum DriveStoreError {
    #[error("catalog error: {0}")]
    Catalog(#[from] CatalogError),

    #[error("hephaestus store error: {0}")]
    Store(#[from] StoreError),
}

/// Content-addressed packed Drive store backed by upstream [`PackedCasEngine`] + [`GoogleDriveStore`].
pub struct PackedDriveStore {
    catalog: DriveCatalog,
    http: DriveHttpClient,
    target_bundle_bytes: usize,
    jitter_seed: u64,
    engine: PackedCasEngine,
}

impl PackedDriveStore {
    pub fn new(
        catalog: DriveCatalog,
        http: DriveHttpClient,
        target_bundle_bytes: usize,
        jitter_seed: u64,
    ) -> Self {
        let drive = GoogleDriveStore::new(http.clone(), jitter_seed);
        let engine = PackedCasEngine::new(
            catalog.clone().into_upstream_arc(),
            Arc::new(drive),
            target_bundle_bytes,
        );
        Self {
            catalog,
            http,
            target_bundle_bytes,
            jitter_seed,
            engine,
        }
    }

    pub fn with_fast_test_retries(mut self) -> Self {
        let drive =
            GoogleDriveStore::new(self.http.clone(), self.jitter_seed).with_fast_test_retries();
        self.engine = PackedCasEngine::new(
            self.catalog.clone().into_upstream_arc(),
            Arc::new(drive),
            self.target_bundle_bytes,
        );
        self
    }

    pub async fn put_blob(
        &self,
        data: Vec<u8>,
        force_pack: bool,
    ) -> Result<[u8; 32], DriveStoreError> {
        let digest = self.engine.put_blob(data, force_pack).await?;
        Ok(digest.0)
    }

    pub async fn flush_bundle(&self) -> Result<Option<String>, DriveStoreError> {
        Ok(self.engine.flush_bundle().await?)
    }

    pub async fn get_blob(&self, hash: &[u8; 32]) -> Result<Option<Vec<u8>>, DriveStoreError> {
        let digest = BlobDigest(*hash);
        Ok(self.engine.get_blob(&digest).await?)
    }

    pub async fn pending_bytes(&self) -> usize {
        self.engine.pending_bytes().await
    }

    pub async fn checkpoint_wal(&self) -> Result<(), DriveStoreError> {
        Ok(self.catalog.checkpoint_wal_passive().await?)
    }

    pub async fn stats(&self) -> Result<CatalogStats, DriveStoreError> {
        Ok(self.engine.stats().await?.0.into())
    }
}
