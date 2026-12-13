#![forbid(unsafe_code)]
//! Thin green-infra storage adapter composing upstream `hephaestus-core`,
//! `hephaestus-store`, `hephaestus-store-object`, and `hephaestus-store-sqlite`.

pub mod catalog;
pub mod client;

pub use hephaestus_core::{MonoTime, bundler, oauth, quota};
pub use hephaestus_store::{CatalogStore, ObjectBackend, StoreError};
pub use hephaestus_store_object::{
    GoogleDriveStore, ObjectStoreBackend, ObjectStoreConfig, PackedCasEngine,
};
pub use hephaestus_store_sqlite::{LTX_SNAPSHOT_MAGIC, SqliteStore, restore_ltx_snapshot_zstd};
