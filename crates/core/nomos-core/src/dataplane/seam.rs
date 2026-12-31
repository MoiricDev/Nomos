//! Pure `#![no_std]` Sovereign Service & Observability Seam assessment and wiring planner.

use core::fmt;

/// Maximum number of endpoint observations accepted in a single seam assessment.
pub const MAX_SEAM_ENDPOINTS: usize = 8;

/// Role of a Sovereign Service endpoint in the local observability and inference seam.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SovereignServiceRole {
    /// Telemetry and observability spindle daemon (`nomos-spindle`).
    Spindle = 0,
    /// Local inference runtime (`nomos-acumen`).
    Acumen = 1,
    /// Hexagonal core control-plane client (`nomos-hexcore`).
    HexCore = 2,
    /// Stateless loopback operator gateway (`nomos-milieu-gateway`).
    Milieu = 3,
}

impl SovereignServiceRole {
    const fn index(self) -> usize {
        self as usize
    }
}

/// Probe outcome for a Sovereign Service Unix domain socket endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketProbeStatus {
    /// Socket exists and accepts connections.
    Reachable,
    /// Socket is absent and requires provisioning or wiring.
    Absent,
    /// Probe itself failed (permission error, timeout, or I/O failure).
    ProbeFailed,
}

/// Observed state of a single Sovereign Service endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeamEndpointObservation<'a> {
    /// Service role for this endpoint.
    pub role: SovereignServiceRole,
    /// Configured Unix domain socket path.
    pub socket_path: &'a str,
    /// Optional development HTTP/TCP ingress address.
    pub dev_ingress_addr: Option<&'a str>,
    /// Observed socket probe status.
    pub probe: SocketProbeStatus,
}

/// Reason a Sovereign Service seam observation violates its boundary contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamVarianceReason {
    /// More than `MAX_SEAM_ENDPOINTS` observations were supplied.
    InvalidEndpointCount,
    /// Two observations reported the same `SovereignServiceRole`.
    DuplicateRole(SovereignServiceRole),
    /// Socket path is non-absolute, too short, or under `/tmp` or `/dev/shm`.
    EphemeralOrInvalidSocketPath(SovereignServiceRole),
    /// Development ingress address is not loopback (`127.0.0.1` or `::1`).
    NonLoopbackDevIngress(SovereignServiceRole),
    /// Endpoint socket is absent and requires provisioning or wiring.
    EndpointAbsent(SovereignServiceRole),
}

/// Reason a Sovereign Service seam assessment is Indeterminate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamIndeterminateReason {
    /// A required service role (`Spindle` or `Acumen`) was not observed.
    MissingRequiredObservation(SovereignServiceRole),
    /// Probing an endpoint failed; unknown evidence never implies Variance.
    ProbeFailed(SovereignServiceRole),
}

/// Pure Assessment of the Sovereign Service & Observability Seam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SovereignSeamAssessment {
    /// All observed endpoints satisfy the boundary contract and are reachable.
    Satisfied,
    /// At least one endpoint violates the boundary contract or is absent.
    Variance(SeamVarianceReason),
    /// Evidence is missing or a probe failed; never implies Variance.
    Indeterminate(SeamIndeterminateReason),
}

/// Deterministic Action kinds for converging an absent Sovereign Service seam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamActionKind {
    /// Provision `nomos-spindle` unit and runtime socket.
    ProvisionSpindle,
    /// Provision `nomos-acumen` unit and runtime socket.
    ProvisionAcumen,
    /// Wire `nomos-hexcore` to Spindle and Acumen sockets.
    WireHexCore,
    /// Wire `nomos-milieu-gateway` downstream of Spindle and HexCore sockets.
    WireMilieu,
}

/// Error returned when a seam wiring plan cannot be produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamPlanError {
    /// Assessment is Indeterminate; planning is refused without guessing.
    Indeterminate(SeamIndeterminateReason),
    /// Assessment found a static boundary violation that wiring cannot fix.
    BoundaryViolation(SeamVarianceReason),
}

impl fmt::Display for SeamPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Indeterminate(_) => f.write_str("seam assessment indeterminate"),
            Self::BoundaryViolation(_) => f.write_str("seam boundary violation"),
        }
    }
}

/// Fixed-capacity deterministic wiring plan for absent Sovereign Service endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeamWiringPlan {
    actions: [SeamActionKind; 4],
    len: usize,
}

impl SeamWiringPlan {
    /// Returns an empty `SeamWiringPlan` with deterministic unused slots.
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            actions: [SeamActionKind::ProvisionSpindle; 4],
            len: 0,
        }
    }

    /// Returns the planned actions in deterministic execution order.
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn as_slice(&self) -> &[SeamActionKind] {
        &self.actions[..self.len]
    }

    /// Returns the number of planned actions.
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` when no actions are planned.
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn push(&mut self, action: SeamActionKind) {
        if let Some(slot) = self.actions.get_mut(self.len) {
            *slot = action;
            self.len += 1;
        }
    }
}

fn is_valid_runtime_socket_path(path: &str) -> bool {
    path.starts_with('/')
        && path.len() >= 2
        && path != "/tmp"
        && !path.starts_with("/tmp/")
        && path != "/dev/shm"
        && !path.starts_with("/dev/shm/")
}

fn is_loopback_dev_ingress(addr: &str) -> bool {
    if addr == "127.0.0.1" || addr == "::1" || addr == "[::1]" {
        return true;
    }
    if let Some(port) = addr
        .strip_prefix("127.0.0.1:")
        .or_else(|| addr.strip_prefix("[::1]:"))
    {
        return !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

/// Assesses Sovereign Service & Observability Seam endpoint observations.
/// Complexity: $O(E)$ time over $E \le 8$ endpoints, $O(1)$ auxiliary space.
#[must_use]
pub fn assess_sovereign_service_seam(
    endpoints: &[SeamEndpointObservation<'_>],
) -> SovereignSeamAssessment {
    if endpoints.len() > MAX_SEAM_ENDPOINTS {
        return SovereignSeamAssessment::Variance(SeamVarianceReason::InvalidEndpointCount);
    }
    let mut seen = [false; 4];
    let mut first_indeterminate: Option<SeamIndeterminateReason> = None;
    let mut first_static_variance: Option<SeamVarianceReason> = None;
    let mut first_absent: Option<SovereignServiceRole> = None;

    for ep in endpoints {
        let idx = ep.role.index();
        if seen[idx] {
            return SovereignSeamAssessment::Variance(SeamVarianceReason::DuplicateRole(ep.role));
        }
        seen[idx] = true;
        if ep.probe == SocketProbeStatus::ProbeFailed && first_indeterminate.is_none() {
            first_indeterminate = Some(SeamIndeterminateReason::ProbeFailed(ep.role));
        }
        if !is_valid_runtime_socket_path(ep.socket_path) && first_static_variance.is_none() {
            first_static_variance = Some(SeamVarianceReason::EphemeralOrInvalidSocketPath(ep.role));
        }
        if let Some(addr) = ep.dev_ingress_addr
            && !is_loopback_dev_ingress(addr)
            && first_static_variance.is_none()
        {
            first_static_variance = Some(SeamVarianceReason::NonLoopbackDevIngress(ep.role));
        }
        if ep.probe == SocketProbeStatus::Absent && first_absent.is_none() {
            first_absent = Some(ep.role);
        }
    }

    if let Some(reason) = first_indeterminate {
        return SovereignSeamAssessment::Indeterminate(reason);
    }
    if !seen[SovereignServiceRole::Spindle.index()] {
        return SovereignSeamAssessment::Indeterminate(
            SeamIndeterminateReason::MissingRequiredObservation(SovereignServiceRole::Spindle),
        );
    }
    if !seen[SovereignServiceRole::Acumen.index()] {
        return SovereignSeamAssessment::Indeterminate(
            SeamIndeterminateReason::MissingRequiredObservation(SovereignServiceRole::Acumen),
        );
    }
    if let Some(reason) = first_static_variance {
        return SovereignSeamAssessment::Variance(reason);
    }
    if let Some(role) = first_absent {
        return SovereignSeamAssessment::Variance(SeamVarianceReason::EndpointAbsent(role));
    }
    SovereignSeamAssessment::Satisfied
}

/// Plans deterministic Sovereign Service wiring actions from endpoint observations.
/// Complexity: $O(E)$ time over $E \le 8$ endpoints, $O(1)$ auxiliary space.
pub fn plan_sovereign_seam_wiring(
    endpoints: &[SeamEndpointObservation<'_>],
) -> Result<SeamWiringPlan, SeamPlanError> {
    match assess_sovereign_service_seam(endpoints) {
        SovereignSeamAssessment::Satisfied => Ok(SeamWiringPlan::empty()),
        SovereignSeamAssessment::Indeterminate(reason) => Err(SeamPlanError::Indeterminate(reason)),
        SovereignSeamAssessment::Variance(SeamVarianceReason::EndpointAbsent(_)) => {
            let mut absent = [false; 4];
            for ep in endpoints {
                if ep.probe == SocketProbeStatus::Absent {
                    absent[ep.role.index()] = true;
                }
            }
            let mut plan = SeamWiringPlan::empty();
            if absent[SovereignServiceRole::Spindle.index()] {
                plan.push(SeamActionKind::ProvisionSpindle);
            }
            if absent[SovereignServiceRole::Acumen.index()] {
                plan.push(SeamActionKind::ProvisionAcumen);
            }
            if absent[SovereignServiceRole::HexCore.index()] {
                plan.push(SeamActionKind::WireHexCore);
            }
            if absent[SovereignServiceRole::Milieu.index()] {
                plan.push(SeamActionKind::WireMilieu);
            }
            Ok(plan)
        }
        SovereignSeamAssessment::Variance(other) => Err(SeamPlanError::BoundaryViolation(other)),
    }
}
