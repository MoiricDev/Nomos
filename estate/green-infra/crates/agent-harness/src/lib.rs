#![forbid(unsafe_code)]
//! Thin green-infra agent harness composing a Sans-I/O FSM with upstream `metron-sandbox`
//! (Lane B Landlock/seccomp/memfd jail + Lane A Wasmtime 51 AOT).

pub mod fsm;
pub mod runner;
pub mod sandbox;

pub use metron_sandbox::{
    CgroupLimits, ExecSource, LaneALimits, LaneARequest, NativeJailConfig, PINNED_WASMTIME_VERSION,
    run_lane_a_jail,
};
