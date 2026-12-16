//! Single-RPC object storage port (`ObjectStore`) with zero `serde` and zero I/O types.
//!
//! Each method performs at most one object-store HTTP RPC; pagination loops and
//! upload ordering live in `nomos-app` rather than behind an adapter method.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;

use crate::{CloudError, CloudResult};

/// Validated object storage key (`bucket` + `name`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ObjectKey {
    /// Target bucket name (for example `sample-offload-cache`).
    pub bucket: String,
    /// Object path within the bucket (must be non-empty and relative).
    pub name: String,
}

impl ObjectKey {
    /// Constructs and validates an [`ObjectKey`].
    ///
    /// Complexity: $O(\lvert B \rvert + \lvert K \rvert)$ time in bucket length $\lvert B \rvert$
    /// and object name length $\lvert K \rvert$; $O(\lvert B \rvert + \lvert K \rvert)$ auxiliary space.
    pub fn new(bucket: impl Into<String>, name: impl Into<String>) -> CloudResult<Self> {
        let bucket = bucket.into();
        let name = name.into();
        validate_bucket_name(&bucket)?;
        validate_object_name(&name)?;
        Ok(Self { bucket, name })
    }
}

/// Metadata returned for a stored or uploaded object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectMeta {
    /// Key identifying the object.
    pub key: ObjectKey,
    /// Object size in bytes.
    pub size_bytes: u64,
    /// Optional provider object generation token.
    pub generation: Option<String>,
    /// Optional MIME content type.
    pub content_type: Option<String>,
}

/// Single-page prefix byte summary returned by [`ObjectStore::list_prefix_bytes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixSummary {
    /// Bucket queried.
    pub bucket: String,
    /// Prefix filter applied.
    pub prefix: String,
    /// Number of objects returned on this page.
    pub object_count: u64,
    /// Sum of object sizes in bytes on this page.
    pub total_bytes: u64,
    /// Continuation token when additional pages exist.
    pub next_page_token: Option<String>,
}

/// Validates a GCS-compatible bucket name (`3..=63` lowercase ASCII, digits, `-`, `_`, `.`).
///
/// Complexity: $O(\lvert B \rvert)$ time in bucket length $\lvert B \rvert$; $O(1)$ auxiliary space.
pub fn validate_bucket_name(bucket: &str) -> CloudResult<()> {
    if bucket.len() < 3 || bucket.len() > 63 {
        return Err(CloudError::InvalidSpec(format!(
            "invalid bucket name `{bucket}` (length must be 3..=63)"
        )));
    }
    if !bucket
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(CloudError::InvalidSpec(format!(
            "invalid bucket name `{bucket}` (disallowed characters)"
        )));
    }
    if bucket.starts_with('.') || bucket.ends_with('.') || bucket.contains("..") {
        return Err(CloudError::InvalidSpec(format!(
            "invalid bucket name `{bucket}` (dot placement)"
        )));
    }
    Ok(())
}

/// Validates an object name (`1..=1024` bytes, non-empty, no leading `/`, no `..` segments or control chars).
///
/// Complexity: $O(\lvert K \rvert)$ time in object name length $\lvert K \rvert$; $O(1)$ auxiliary space.
pub fn validate_object_name(name: &str) -> CloudResult<()> {
    if name.is_empty() || name.len() > 1024 {
        return Err(CloudError::InvalidSpec(format!(
            "invalid object name `{name}` (length must be 1..=1024)"
        )));
    }
    if name.starts_with('/') || name.contains('\\') {
        return Err(CloudError::InvalidSpec(format!(
            "invalid object name `{name}` (must be relative forward-slash path)"
        )));
    }
    if name.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(CloudError::InvalidSpec(format!(
            "invalid object name `{name}` (control character)"
        )));
    }
    if name.split('/').any(|seg| seg == "..") {
        return Err(CloudError::InvalidSpec(format!(
            "invalid object name `{name}` (parent traversal)"
        )));
    }
    Ok(())
}

/// Driven port for single-RPC object storage operations.
pub trait ObjectStore: Send + Sync {
    /// Uploads `body` to `key` with `content_type` in one RPC.
    ///
    /// **Cost contract:** performs at most one object upload RPC per call.
    /// Time: $O(\lvert D \rvert)$ in payload byte length $\lvert D \rvert$. Auxiliary space: $O(\lvert D \rvert)$.
    fn put_object<'a>(
        &'a self,
        key: &'a ObjectKey,
        body: &'a [u8],
        content_type: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<ObjectMeta>> + Send + 'a>>;

    /// Downloads the full object payload for `key` in one RPC.
    ///
    /// **Cost contract:** performs at most one object download RPC per call.
    /// Time: $O(\lvert D \rvert)$ in object byte length $\lvert D \rvert$. Auxiliary space: $O(\lvert D \rvert)$.
    fn get_object<'a>(
        &'a self,
        key: &'a ObjectKey,
    ) -> Pin<Box<dyn Future<Output = CloudResult<Vec<u8>>> + Send + 'a>>;

    /// Lists at most one page of objects under `bucket`/`prefix` and sums their byte sizes.
    ///
    /// **Cost contract:** performs at most one Class A list RPC per call.
    /// Time: $O(\lvert I \rvert)$ in returned page items $\lvert I \rvert$. Auxiliary space: $O(1)$ beyond the response page.
    fn list_prefix_bytes<'a>(
        &'a self,
        bucket: &'a str,
        prefix: &'a str,
        page_token: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = CloudResult<PrefixSummary>> + Send + 'a>>;

    /// Deletes the object identified by `key` in one RPC.
    ///
    /// **Cost contract:** performs at most one object delete RPC per call.
    /// Time: $O(1)$. Auxiliary space: $O(1)$.
    fn delete_object<'a>(
        &'a self,
        key: &'a ObjectKey,
    ) -> Pin<Box<dyn Future<Output = CloudResult<()>> + Send + 'a>>;
}
