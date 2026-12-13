//! Native IPv6 Google Cloud Storage JSON API v1 adapter implementing [`nomos_cloud::ObjectStore`].
//!
//! Uses [`GcpTokenProvider`] (`google-cloud-auth`) and `reqwest 0.13` with
//! `redirect::Policy::none()`. List queries request
//! `maxResults=1000&fields=nextPageToken,items(size)` for Class A cost hygiene.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use nomos_cloud::{
    CloudError, CloudResult, ObjectKey, ObjectMeta, ObjectStore, PrefixSummary,
    validate_bucket_name, validate_object_name,
};
use reqwest::Url;
use serde::Deserialize;

use crate::auth::GcpTokenProvider;
use crate::url_guard::parse_api_base;

/// Configurable GCS JSON API v1 base URLs (defaults to live Google Cloud Storage).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GcsEndpointConfig {
    /// Metadata and media-download base URL (no trailing slash).
    pub api_base_url: String,
    /// Media-upload base URL (no trailing slash).
    pub upload_base_url: String,
}

impl Default for GcsEndpointConfig {
    fn default() -> Self {
        Self {
            api_base_url: "https://storage.googleapis.com/storage/v1".to_owned(),
            upload_base_url: "https://storage.googleapis.com/upload/storage/v1".to_owned(),
        }
    }
}

/// Google Cloud Storage JSON API v1 adapter implementing [`ObjectStore`].
#[derive(Clone, Debug)]
pub struct GcsObjectStore {
    auth: GcpTokenProvider,
    client: reqwest::Client,
    endpoints: GcsEndpointConfig,
}

impl GcsObjectStore {
    /// Creates a GCS adapter targeting standard `storage.googleapis.com` endpoints.
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    pub fn new(auth: GcpTokenProvider) -> CloudResult<Self> {
        Self::with_endpoints(auth, GcsEndpointConfig::default())
    }

    /// Creates a GCS adapter targeting explicit base URLs (for example a mock `[::1]` server).
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    pub fn with_endpoints(
        auth: GcpTokenProvider,
        endpoints: GcsEndpointConfig,
    ) -> CloudResult<Self> {
        parse_api_base(&endpoints.api_base_url, "gcs_api_base_url")?;
        parse_api_base(&endpoints.upload_base_url, "gcs_upload_base_url")?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| CloudError::Http(format!("build GCS HTTP client: {e}")))?;
        Ok(Self {
            auth,
            client,
            endpoints,
        })
    }
}

#[derive(Debug, Deserialize)]
struct GcsObjectResource {
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    generation: Option<String>,
    #[serde(default, rename = "contentType")]
    content_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GcsListObjectsResponse {
    #[serde(default, rename = "nextPageToken")]
    next_page_token: Option<String>,
    #[serde(default)]
    items: Vec<GcsListItem>,
}

#[derive(Debug, Deserialize)]
struct GcsListItem {
    #[serde(default)]
    size: Option<String>,
}

fn build_gcs_url(
    base_url: &str,
    label: &str,
    segments: &[&str],
    query: &[(&str, &str)],
) -> CloudResult<String> {
    let base = parse_api_base(base_url, label)?;
    let mut url = base.clone();
    {
        let mut path_mut = url.path_segments_mut().map_err(|()| {
            CloudError::InvalidSpec(format!("{label} base URL `{base_url}` cannot be a base"))
        })?;
        path_mut.pop_if_empty();
        for seg in segments {
            path_mut.push(seg);
        }
    }
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in query {
            pairs.append_pair(k, v);
        }
    }
    verify_same_origin(&base, &url, label)?;
    Ok(url.into())
}

fn verify_same_origin(base: &Url, candidate: &Url, label: &str) -> CloudResult<()> {
    let same_origin = candidate.scheme() == base.scheme()
        && candidate.host_str() == base.host_str()
        && candidate.port_or_known_default() == base.port_or_known_default();
    if !same_origin {
        return Err(CloudError::InvalidSpec(format!(
            "{label} URL `{candidate}` escapes configured origin `{base}`"
        )));
    }
    Ok(())
}

impl ObjectStore for GcsObjectStore {
    fn put_object<'a>(
        &'a self,
        key: &'a ObjectKey,
        body: &'a [u8],
        content_type: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<ObjectMeta>> + Send + 'a>> {
        Box::pin(async move {
            validate_bucket_name(&key.bucket)?;
            validate_object_name(&key.name)?;
            let url = build_gcs_url(
                &self.endpoints.upload_base_url,
                "gcs_upload_base_url",
                &["b", &key.bucket, "o"],
                &[("uploadType", "media"), ("name", &key.name)],
            )?;
            let token = self.auth.bearer_token(&self.client).await?;
            let resp = self
                .client
                .post(&url)
                .bearer_auth(token.expose())
                .header(reqwest::header::CONTENT_TYPE, content_type)
                .body(body.to_vec())
                .send()
                .await
                .map_err(|e| CloudError::Http(format!("GCS put_object failed: {e}")))?;

            let status = resp.status();
            let text = resp
                .text()
                .await
                .map_err(|e| CloudError::Http(format!("read GCS put_object response: {e}")))?;
            if !status.is_success() {
                return Err(CloudError::Http(format!(
                    "GCS put_object HTTP {status}: {text}"
                )));
            }

            let parsed: GcsObjectResource = serde_json::from_str(&text)
                .map_err(|e| CloudError::Serialization(format!("decode GCS put_object: {e}")))?;
            let size_bytes = parsed
                .size
                .as_deref()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(body.len() as u64);

            Ok(ObjectMeta {
                key: key.clone(),
                size_bytes,
                generation: parsed.generation,
                content_type: parsed
                    .content_type
                    .or_else(|| Some(content_type.to_owned())),
            })
        })
    }

    fn get_object<'a>(
        &'a self,
        key: &'a ObjectKey,
    ) -> Pin<Box<dyn Future<Output = CloudResult<Vec<u8>>> + Send + 'a>> {
        Box::pin(async move {
            validate_bucket_name(&key.bucket)?;
            validate_object_name(&key.name)?;
            let url = build_gcs_url(
                &self.endpoints.api_base_url,
                "gcs_api_base_url",
                &["b", &key.bucket, "o", &key.name],
                &[("alt", "media")],
            )?;
            let token = self.auth.bearer_token(&self.client).await?;
            let resp = self
                .client
                .get(&url)
                .bearer_auth(token.expose())
                .send()
                .await
                .map_err(|e| CloudError::Http(format!("GCS get_object failed: {e}")))?;

            let status = resp.status();
            if !status.is_success() {
                let text = resp.text().await.unwrap_or_default();
                return Err(CloudError::Http(format!(
                    "GCS get_object HTTP {status}: {text}"
                )));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| CloudError::Http(format!("read GCS get_object body: {e}")))?;
            Ok(bytes.to_vec())
        })
    }

    fn list_prefix_bytes<'a>(
        &'a self,
        bucket: &'a str,
        prefix: &'a str,
        page_token: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = CloudResult<PrefixSummary>> + Send + 'a>> {
        Box::pin(async move {
            validate_bucket_name(bucket)?;
            let mut query = vec![
                ("prefix", prefix),
                ("maxResults", "1000"),
                ("fields", "nextPageToken,items(size)"),
            ];
            if let Some(tok) = page_token {
                query.push(("pageToken", tok));
            }
            let url = build_gcs_url(
                &self.endpoints.api_base_url,
                "gcs_api_base_url",
                &["b", bucket, "o"],
                &query,
            )?;
            let token = self.auth.bearer_token(&self.client).await?;
            let resp = self
                .client
                .get(&url)
                .bearer_auth(token.expose())
                .send()
                .await
                .map_err(|e| CloudError::Http(format!("GCS list_prefix_bytes failed: {e}")))?;

            let status = resp.status();
            let text = resp
                .text()
                .await
                .map_err(|e| CloudError::Http(format!("read GCS list response: {e}")))?;
            if !status.is_success() {
                return Err(CloudError::Http(format!(
                    "GCS list_prefix_bytes HTTP {status}: {text}"
                )));
            }

            let parsed: GcsListObjectsResponse = serde_json::from_str(&text)
                .map_err(|e| CloudError::Serialization(format!("decode GCS list: {e}")))?;
            let mut total_bytes = 0u64;
            for item in &parsed.items {
                if let Some(sz) = item.size.as_deref().and_then(|s| s.parse::<u64>().ok()) {
                    total_bytes = total_bytes.saturating_add(sz);
                }
            }
            Ok(PrefixSummary {
                bucket: bucket.to_owned(),
                prefix: prefix.to_owned(),
                object_count: parsed.items.len() as u64,
                total_bytes,
                next_page_token: parsed.next_page_token,
            })
        })
    }

    fn delete_object<'a>(
        &'a self,
        key: &'a ObjectKey,
    ) -> Pin<Box<dyn Future<Output = CloudResult<()>> + Send + 'a>> {
        Box::pin(async move {
            validate_bucket_name(&key.bucket)?;
            validate_object_name(&key.name)?;
            let url = build_gcs_url(
                &self.endpoints.api_base_url,
                "gcs_api_base_url",
                &["b", &key.bucket, "o", &key.name],
                &[],
            )?;
            let token = self.auth.bearer_token(&self.client).await?;
            let resp = self
                .client
                .delete(&url)
                .bearer_auth(token.expose())
                .send()
                .await
                .map_err(|e| CloudError::Http(format!("GCS delete_object failed: {e}")))?;

            let status = resp.status();
            if !status.is_success() {
                let text = resp.text().await.unwrap_or_default();
                return Err(CloudError::Http(format!(
                    "GCS delete_object HTTP {status}: {text}"
                )));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::{Path, Query, State};
    use axum::http::StatusCode;
    use axum::routing::{get, post};
    use nomos_core::cipher::Secret;
    use tokio::net::TcpListener;
    use tokio::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct MockGcsState {
        objects: HashMap<String, Vec<u8>>,
        last_list_query: Option<HashMap<String, String>>,
    }

    async fn handle_upload(
        State(state): State<Arc<Mutex<MockGcsState>>>,
        Path(_bucket): Path<String>,
        Query(q): Query<HashMap<String, String>>,
        body: Bytes,
    ) -> (StatusCode, String) {
        let name = q.get("name").cloned().unwrap_or_default();
        let len = body.len();
        state.lock().await.objects.insert(name, body.to_vec());
        (
            StatusCode::OK,
            format!(r#"{{"size":"{len}","generation":"1","contentType":"application/zstd"}}"#),
        )
    }

    async fn handle_get(
        State(state): State<Arc<Mutex<MockGcsState>>>,
        Path((_bucket, object)): Path<(String, String)>,
        Query(q): Query<HashMap<String, String>>,
    ) -> Result<Vec<u8>, StatusCode> {
        if q.get("alt").map(String::as_str) != Some("media") {
            return Err(StatusCode::BAD_REQUEST);
        }
        state
            .lock()
            .await
            .objects
            .get(&object)
            .cloned()
            .ok_or(StatusCode::NOT_FOUND)
    }

    async fn handle_list(
        State(state): State<Arc<Mutex<MockGcsState>>>,
        Path(_bucket): Path<String>,
        Query(q): Query<HashMap<String, String>>,
    ) -> String {
        let mut guard = state.lock().await;
        guard.last_list_query = Some(q.clone());
        let prefix = q.get("prefix").cloned().unwrap_or_default();
        let items: Vec<String> = guard
            .objects
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(_, v)| format!(r#"{{"size":"{}"}}"#, v.len()))
            .collect();
        format!(r#"{{"items":[{}]}}"#, items.join(","))
    }

    async fn handle_delete(
        State(state): State<Arc<Mutex<MockGcsState>>>,
        Path((_bucket, object)): Path<(String, String)>,
    ) -> StatusCode {
        if state.lock().await.objects.remove(&object).is_some() {
            StatusCode::NO_CONTENT
        } else {
            StatusCode::NOT_FOUND
        }
    }

    #[tokio::test]
    async fn gcs_ipv6_roundtrip_and_class_a_list_fields() {
        let state = Arc::new(Mutex::new(MockGcsState::default()));
        let app = Router::new()
            .route("/upload/storage/v1/b/{bucket}/o", post(handle_upload))
            .route("/storage/v1/b/{bucket}/o", get(handle_list))
            .route(
                "/storage/v1/b/{bucket}/o/{object}",
                get(handle_get).delete(handle_delete),
            )
            .with_state(state.clone());

        let listener = TcpListener::bind("[::1]:0").await.expect("bind ipv6");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let base = format!("http://[::1]:{}", addr.port());
        let auth = GcpTokenProvider::from_secret_bearer(
            Secret::new("test-token".to_owned()),
            Some("test@example.iam".to_owned()),
        );
        let store = GcsObjectStore::with_endpoints(
            auth,
            GcsEndpointConfig {
                api_base_url: format!("{base}/storage/v1"),
                upload_base_url: format!("{base}/upload/storage/v1"),
            },
        )
        .expect("store");

        let key = ObjectKey::new("sample-offload-cache", "nar/abc.nar.zst").expect("key");
        let meta = store
            .put_object(&key, b"compressed-nar-bytes", "application/zstd")
            .await
            .expect("put");
        assert_eq!(meta.size_bytes, 20);

        let got = store.get_object(&key).await.expect("get");
        assert_eq!(got, b"compressed-nar-bytes");

        let summary = store
            .list_prefix_bytes("sample-offload-cache", "nar/", None)
            .await
            .expect("list");
        assert_eq!(summary.object_count, 1);
        assert_eq!(summary.total_bytes, 20);

        let last_q = state
            .lock()
            .await
            .last_list_query
            .clone()
            .expect("list query recorded");
        assert_eq!(last_q.get("maxResults").map(String::as_str), Some("1000"));
        assert_eq!(
            last_q.get("fields").map(String::as_str),
            Some("nextPageToken,items(size)")
        );

        store.delete_object(&key).await.expect("delete");
        assert!(store.get_object(&key).await.is_err());
    }
}
