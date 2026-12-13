//! Single-RPC Compute Engine REST v1 IPv4 access-config attach/detach for leased IPv4 bridge.
//!
//! Uses `networkTier = "STANDARD"`, non-zero RFC-4122 `?requestId=`, and
//! `reqwest::redirect::Policy::none()` (enforced on the shared `GcpCloudAdapter` client).

use nomos_cloud::{
    CloudError, CloudOperation, CloudResult, validate_gcp_project_id, validate_gcp_resource_name,
};
use nomos_core::cipher::Secret;
use serde::Serialize;

use crate::lro::{decode_operation_status, format_non_zero_request_id};
use crate::rest::GcpEndpointConfig;
use crate::rest_types::GceOperationResponse;
use crate::url_guard::build_gcp_url;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AddAccessConfigBody<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    name: &'a str,
    network_tier: &'a str,
}

fn validate_access_config_name(name: &str) -> CloudResult<()> {
    if name.trim().is_empty()
        || name.len() > 63
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '?' | '#' | '&' | '=' | '\\'))
    {
        return Err(CloudError::InvalidSpec(format!(
            "invalid GCP access_config_name `{name}`"
        )));
    }
    Ok(())
}

/// Target instance interface and access-config name for Compute Engine access-config RPCs.
#[derive(Debug, Clone, Copy)]
pub struct AccessConfigTarget<'a> {
    /// GCP project ID.
    pub project_id: &'a str,
    /// GCP zone.
    pub zone: &'a str,
    /// Instance name.
    pub instance_name: &'a str,
    /// Network interface name (e.g. `nic0`).
    pub network_interface: &'a str,
    /// Access config resource name (e.g. `nomos-ipv4-bridge`).
    pub access_config_name: &'a str,
}

/// Issues a single `POST` RPC (`addAccessConfig`) to attach an ephemeral `STANDARD`-tier
/// IPv4 access config on `target.network_interface` with a non-zero `?requestId=`.
///
/// Time: $O(1)$. Auxiliary space: $O(1)$.
pub async fn add_ipv4_access_config(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    target: AccessConfigTarget<'_>,
    request_id: [u8; 16],
) -> CloudResult<CloudOperation> {
    validate_gcp_project_id(target.project_id)?;
    validate_gcp_resource_name("zone", target.zone)?;
    validate_gcp_resource_name("instance_name", target.instance_name)?;
    validate_gcp_resource_name("network_interface", target.network_interface)?;
    validate_access_config_name(target.access_config_name)?;
    let req_id = format_non_zero_request_id(request_id)?;

    let url = build_gcp_url(
        &cfg.compute_base_url,
        "compute_base_url",
        &[
            "projects",
            target.project_id,
            "zones",
            target.zone,
            "instances",
            target.instance_name,
            "addAccessConfig",
        ],
        &[
            ("networkInterface", target.network_interface),
            ("requestId", &req_id),
        ],
    )?;

    let body = AddAccessConfigBody {
        kind: "ONE_TO_ONE_NAT",
        name: target.access_config_name,
        network_tier: "STANDARD",
    };

    let resp = client
        .post(&url)
        .bearer_auth(token.expose())
        .json(&body)
        .send()
        .await
        .map_err(|e| CloudError::Http(format!("POST `{url}`: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CloudError::Http(format!(
            "POST `{url}` HTTP {status}: {text}"
        )));
    }
    let op: GceOperationResponse = resp
        .json()
        .await
        .map_err(|e| CloudError::Serialization(format!("decode addAccessConfig LRO: {e}")))?;
    decode_operation_status(op, &url)
}

/// Issues a single `POST` RPC (`deleteAccessConfig`) to detach an IPv4 access config
/// from `target.network_interface` with a non-zero `?requestId=`.
///
/// Time: $O(1)$. Auxiliary space: $O(1)$.
pub async fn delete_ipv4_access_config(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    target: AccessConfigTarget<'_>,
    request_id: [u8; 16],
) -> CloudResult<CloudOperation> {
    validate_gcp_project_id(target.project_id)?;
    validate_gcp_resource_name("zone", target.zone)?;
    validate_gcp_resource_name("instance_name", target.instance_name)?;
    validate_gcp_resource_name("network_interface", target.network_interface)?;
    validate_access_config_name(target.access_config_name)?;
    let req_id = format_non_zero_request_id(request_id)?;

    let url = build_gcp_url(
        &cfg.compute_base_url,
        "compute_base_url",
        &[
            "projects",
            target.project_id,
            "zones",
            target.zone,
            "instances",
            target.instance_name,
            "deleteAccessConfig",
        ],
        &[
            ("accessConfig", target.access_config_name),
            ("networkInterface", target.network_interface),
            ("requestId", &req_id),
        ],
    )?;

    let resp = client
        .post(&url)
        .bearer_auth(token.expose())
        .send()
        .await
        .map_err(|e| CloudError::Http(format!("POST `{url}`: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CloudError::Http(format!(
            "POST `{url}` HTTP {status}: {text}"
        )));
    }
    let op: GceOperationResponse = resp
        .json()
        .await
        .map_err(|e| CloudError::Serialization(format!("decode deleteAccessConfig LRO: {e}")))?;
    decode_operation_status(op, &url)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use axum::extract::{Query, State};
    use axum::routing::post;
    use axum::{Json, Router};
    use nomos_core::id::request_id as derive_request_id;
    use nomos_core::resource::Digest;
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    use super::*;

    type RecordedCall = (String, BTreeMap<String, String>, Value);

    #[derive(Clone, Default)]
    struct MockState {
        calls: Arc<Mutex<Vec<RecordedCall>>>,
    }

    async fn handle_add(
        State(state): State<MockState>,
        Query(query): Query<BTreeMap<String, String>>,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        state
            .calls
            .lock()
            .expect("lock")
            .push(("addAccessConfig".to_owned(), query, body));
        Json(json!({
            "name": "op-add-1",
            "status": "DONE",
            "selfLink": "https://compute.googleapis.com/compute/v1/projects/nomos-dev/zones/us-central1-a/operations/op-add-1"
        }))
    }

    async fn handle_delete(
        State(state): State<MockState>,
        Query(query): Query<BTreeMap<String, String>>,
    ) -> Json<Value> {
        state.calls.lock().expect("lock").push((
            "deleteAccessConfig".to_owned(),
            query,
            Value::Null,
        ));
        Json(json!({
            "name": "op-del-1",
            "status": "DONE",
            "selfLink": "https://compute.googleapis.com/compute/v1/projects/nomos-dev/zones/us-central1-a/operations/op-del-1"
        }))
    }

    #[tokio::test]
    async fn add_and_delete_ipv4_access_config_send_standard_tier_and_nonzero_request_id() {
        let state = MockState::default();
        let app = Router::new()
            .route(
                "/compute/v1/projects/{project}/zones/{zone}/instances/{instance}/addAccessConfig",
                post(handle_add),
            )
            .route(
                "/compute/v1/projects/{project}/zones/{zone}/instances/{instance}/deleteAccessConfig",
                post(handle_delete),
            )
            .with_state(state.clone());

        let listener = TcpListener::bind("[::1]:0").await.expect("bind ipv6");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("client");
        let cfg = GcpEndpointConfig {
            compute_base_url: format!("http://{addr}/compute/v1"),
            ..GcpEndpointConfig::default()
        };
        let token = Secret::new("test-token".to_owned());
        let req_id = derive_request_id(Digest::from_bytes(*blake3::hash(b"s17-test").as_bytes()));

        let target = AccessConfigTarget {
            project_id: "nomos-dev",
            zone: "us-central1-a",
            instance_name: "hub-gcp",
            network_interface: "nic0",
            access_config_name: "nomos-ipv4-bridge",
        };

        let zero_err = add_ipv4_access_config(&client, &cfg, &token, target, [0u8; 16])
            .await
            .unwrap_err();
        assert!(matches!(zero_err, CloudError::InvalidSpec(_)));

        let op_add = add_ipv4_access_config(&client, &cfg, &token, target, req_id)
            .await
            .expect("add");
        assert_eq!(op_add.name, "op-add-1");
        assert!(op_add.done);

        let op_del = delete_ipv4_access_config(&client, &cfg, &token, target, req_id)
            .await
            .expect("delete");
        assert_eq!(op_del.name, "op-del-1");
        assert!(op_del.done);

        let calls = state.calls.lock().expect("lock");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "addAccessConfig");
        assert_eq!(
            calls[0].1.get("networkInterface").map(String::as_str),
            Some("nic0")
        );
        assert!(calls[0].1.contains_key("requestId"));
        assert_eq!(calls[0].2["networkTier"], "STANDARD");
        assert_eq!(calls[0].2["type"], "ONE_TO_ONE_NAT");
        assert_eq!(calls[0].2["name"], "nomos-ipv4-bridge");

        assert_eq!(calls[1].0, "deleteAccessConfig");
        assert_eq!(
            calls[1].1.get("accessConfig").map(String::as_str),
            Some("nomos-ipv4-bridge")
        );
        assert_eq!(
            calls[1].1.get("networkInterface").map(String::as_str),
            Some("nic0")
        );
        assert!(calls[1].1.contains_key("requestId"));
    }
}
