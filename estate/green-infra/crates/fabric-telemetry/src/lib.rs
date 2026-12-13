#![forbid(unsafe_code)]
//! Thin telemetry adapter & 2.5D topology bridge composing upstream `fabric-client` (`FabricO11y`)
//! with `iso-diagram` (`Jacquard`).

pub mod mock;
pub mod topology;

#[cfg(feature = "cli")]
pub use fabric_client::client;
#[cfg(feature = "cli")]
pub use fabric_client::query_client;
pub use fabric_client::schema;
pub use fabric_client::schema_ext;

pub use fabric_client::{
    EXPECTED_SCHEMA_VERSION, FabricBlame, FabricBundle, FabricCustody, FabricDoctor, FabricDrift,
    FabricEnvelope, FabricGpu, FabricLineage, FabricLineageEdge, FabricLineageNode, FabricSnapshot,
    custody_lag, format_bytes_iec, mem_used_pct, parse_envelope,
};
#[cfg(feature = "cli")]
pub use fabric_client::{FabricClient, FabricQueryClient};
pub use mock::mock_fabric_bundle;
pub use topology::{fabric_to_diagram, fabric_to_diagram_themed};
