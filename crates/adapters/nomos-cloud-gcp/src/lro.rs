//! GCP Long-Running Operation (LRO) polling with `nomos-core` deterministic `?requestId=`
//! and `RetryPolicy` backoff, plus single-RPC LRO inspection.

use std::time::Duration;

use nomos_cloud::{CloudError, CloudOperation, CloudResult};
use nomos_core::cipher::Secret;
use nomos_core::id::{format_uuid_like, request_id};
use nomos_core::resource::Digest;
use nomos_core::retry::RetryPolicy;
use reqwest::Method;
use serde::Serialize;

use crate::rest::GcpEndpointConfig;
use crate::rest_types::GceOperationResponse;
use crate::url_guard::resolve_lro_poll_url;

const MAX_TRANSIENT_RETRIES: u32 = 5;

/// Derives a deterministic, non-zero RFC-4122-formatted `?requestId=` string
/// from `(namespace, key)` using [`nomos_core::id::request_id`].
///
/// Time: $O(\lvert \text{namespace} \rvert + \lvert \text{key} \rvert)$. Auxiliary space: $O(1)$.
pub fn deterministic_request_id(namespace: &str, key: &str) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"nomos/gcp-request-id/v1");
    h.update(namespace.as_bytes());
    h.update(&[0u8]);
    h.update(key.as_bytes());
    let digest = Digest::from_bytes(*h.finalize().as_bytes());
    format_uuid_like(request_id(digest))
}

/// Validates that a 16-byte request ID is non-zero and formats it as a `?requestId=` string.
///
/// Time: $O(1)$. Auxiliary space: $O(1)$.
pub fn format_non_zero_request_id(id: [u8; 16]) -> CloudResult<String> {
    if id == [0u8; 16] {
        return Err(CloudError::InvalidSpec(
            "request_id must not be all-zeros".into(),
        ));
    }
    Ok(format_uuid_like(id))
}

/// Appends `?requestId=<uuid-v5>` (or `&requestId=`) to a GCE mutation URL.
pub fn with_request_id(url: &str, request_id: &str) -> String {
    if let Ok(mut parsed) = reqwest::Url::parse(url) {
        parsed
            .query_pairs_mut()
            .append_pair("requestId", request_id);
        return parsed.into();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}requestId={request_id}")
}

/// Computes deterministic jittered exponential backoff for `attempt` (`0..`) via [`RetryPolicy`].
///
/// Time: $O(\lvert \text{salt} \rvert)$. Auxiliary space: $O(1)$.
pub fn jittered_backoff(base: Duration, attempt: u32, salt: &str) -> Duration {
    let base_ms = u64::try_from(base.as_millis()).unwrap_or(u64::MAX);
    let max_ms = base_ms.saturating_mul(16).max(50);
    let policy = RetryPolicy::new(base_ms, max_ms, u32::MAX, 24);
    let mut h = blake3::Hasher::new();
    h.update(salt.as_bytes());
    let seed = Digest::from_bytes(*h.finalize().as_bytes());
    Duration::from_millis(policy.delay_ms(attempt, seed).unwrap_or(max_ms))
}

fn is_retryable_status(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 429 | 503)
}

/// Sends a GCE POST mutation with `?requestId=<uuid-v5>` and polls its LRO to `DONE`.
pub async fn post_and_wait_lro<B: Serialize>(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    url: &str,
    request_id: &str,
    body: &B,
) -> CloudResult<()> {
    mutate_and_wait_lro(client, cfg, token, Method::POST, url, request_id, body).await
}

/// Sends a GCE PATCH mutation with `?requestId=<uuid-v5>` and polls its LRO to `DONE`.
pub async fn patch_and_wait_lro<B: Serialize>(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    url: &str,
    request_id: &str,
    body: &B,
) -> CloudResult<()> {
    mutate_and_wait_lro(client, cfg, token, Method::PATCH, url, request_id, body).await
}

async fn mutate_and_wait_lro<B: Serialize>(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    method: Method,
    url: &str,
    request_id: &str,
    body: &B,
) -> CloudResult<()> {
    let full_url = with_request_id(url, request_id);
    let mut attempt = 0u32;
    let resp = loop {
        let r = client
            .request(method.clone(), &full_url)
            .bearer_auth(token.expose())
            .json(body)
            .send()
            .await
            .map_err(|e| CloudError::Http(format!("{method} `{full_url}`: {e}")))?;
        if is_retryable_status(r.status()) && attempt < MAX_TRANSIENT_RETRIES {
            tokio::time::sleep(jittered_backoff(cfg.lro_poll_interval, attempt, &full_url)).await;
            attempt += 1;
            continue;
        }
        break r;
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CloudError::Http(format!(
            "{method} `{full_url}` HTTP {status}: {text}"
        )));
    }
    let op: GceOperationResponse = resp
        .json()
        .await
        .map_err(|e| CloudError::Serialization(format!("decode LRO response: {e}")))?;
    if op.status.as_deref() == Some("DONE") {
        if let Some(err) = op.error {
            return Err(CloudError::OperationFailed(err.to_string()));
        }
        return Ok(());
    }
    let poll_url = resolve_lro_poll_url(
        &cfg.compute_base_url,
        op.self_link.as_deref(),
        op.name.as_deref(),
    )?;
    wait_lro(client, cfg, token, &poll_url).await
}

/// Polls a GCP Compute LRO until `DONE` with jittered exponential backoff and `429`/`503` retries.
pub async fn wait_lro(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    poll_url: &str,
) -> CloudResult<()> {
    let mut transient_retries = 0u32;
    for poll_idx in 0..cfg.lro_max_polls {
        let resp = client
            .get(poll_url)
            .bearer_auth(token.expose())
            .send()
            .await
            .map_err(|e| CloudError::Http(format!("GET LRO `{poll_url}`: {e}")))?;
        if is_retryable_status(resp.status()) {
            if transient_retries >= MAX_TRANSIENT_RETRIES {
                return Err(CloudError::Http(format!(
                    "GET LRO `{poll_url}` exhausted retries on HTTP {}",
                    resp.status()
                )));
            }
            let delay = jittered_backoff(cfg.lro_poll_interval, transient_retries, poll_url);
            transient_retries += 1;
            tokio::time::sleep(delay).await;
            continue;
        }
        if !resp.status().is_success() {
            return Err(CloudError::Http(format!(
                "GET LRO `{poll_url}` HTTP {}",
                resp.status()
            )));
        }
        transient_retries = 0;
        let op: GceOperationResponse = resp
            .json()
            .await
            .map_err(|e| CloudError::Serialization(format!("decode LRO status: {e}")))?;
        if let Some(err) = op.error {
            return Err(CloudError::OperationFailed(err.to_string()));
        }
        if op.status.as_deref() == Some("DONE") {
            return Ok(());
        }
        tokio::time::sleep(jittered_backoff(
            cfg.lro_poll_interval,
            poll_idx as u32,
            poll_url,
        ))
        .await;
    }
    Err(CloudError::Timeout(format!(
        "LRO `{poll_url}` did not complete"
    )))
}

/// Converts a decoded [`GceOperationResponse`] into a [`CloudOperation`], failing closed on operation error.
///
/// Time: $O(1)$. Auxiliary space: $O(1)$.
pub(crate) fn decode_operation_status(
    op: GceOperationResponse,
    fallback_link: &str,
) -> CloudResult<CloudOperation> {
    if let Some(err) = op.error {
        return Err(CloudError::OperationFailed(err.to_string()));
    }
    let status = op.status.unwrap_or_else(|| "UNKNOWN".to_owned());
    let done = status == "DONE";
    Ok(CloudOperation {
        name: op.name.unwrap_or_default(),
        self_link: op.self_link.unwrap_or_else(|| fallback_link.to_owned()),
        status,
        done,
    })
}

/// Issues a single `GET` RPC to inspect a Compute Engine long-running operation without sleeping or looping.
///
/// Time: $O(1)$. Auxiliary space: $O(1)$.
pub async fn poll_operation_once(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    operation_link: &str,
) -> CloudResult<CloudOperation> {
    let poll_url = resolve_lro_poll_url(&cfg.compute_base_url, Some(operation_link), None)?;
    let resp = client
        .get(&poll_url)
        .bearer_auth(token.expose())
        .send()
        .await
        .map_err(|e| CloudError::Http(format!("GET LRO `{poll_url}`: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CloudError::Http(format!(
            "GET LRO `{poll_url}` HTTP {status}: {text}"
        )));
    }
    let op: GceOperationResponse = resp
        .json()
        .await
        .map_err(|e| CloudError::Serialization(format!("decode LRO status: {e}")))?;
    decode_operation_status(op, &poll_url)
}
