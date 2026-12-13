//! `SurfaceIR` AST, independent reference interpreter, bounded `BoolCircuit` compiler,
//! and deterministic pure-Rust `SurfaceIR -> CoreCIR` lowerer.
#![forbid(unsafe_code)]

pub mod ast;
pub mod circuit;
pub mod compact_wire;
pub mod h46a_regex;
pub mod h46a_types;
pub mod h46a_wire;
pub mod interp;
pub mod lower;
mod nnf;
pub mod proposal;
pub mod wire;

pub use ast::{AstStats, Operand, SurfaceAtom, SurfaceExpr, SurfaceLimits, flip_cmp_op};
pub use circuit::{
    SurfaceBoolProjection, SurfaceDiffCircuits, compile_surface_bool_projection,
    compile_surface_diff_circuits,
};
pub use compact_wire::{
    CompactAtom, CompactBranch, CompactJoin, CompactOp, CompactSirProposal, CompactStatus,
    compact_sir_json_schema_for_descriptor, parse_compact_sir_proposal,
};
pub use h46a_wire::{
    H46aBranch, H46aBranchJoin, H46aProposal, H46aSchemaLimits, H46aStatus, exact_int_range_regex,
    format_canonical_atom, h46a_json_schema_for_descriptor,
    h46a_json_schema_for_descriptor_with_limits, parse_h46a_atom, parse_h46a_proposal,
    parse_h46a_proposal_with_limits,
};
pub use interp::{
    eval_surface_atom, eval_surface_expr, eval_surface_ir, eval_surface_ir_parts,
    surface_expr_to_smt2, surface_proposal_to_smt2,
};
pub use lower::{LowerOutcome, LoweredCoreCir, lower_to_core_cir, lower_to_core_cir_with_limits};
pub use proposal::SurfaceIrProposal;
pub use wire::{
    SurfaceWireAtom, SurfaceWireBranch, SurfaceWireOp, SurfaceWireProposal, WireJoin,
    parse_surface_wire_proposal, surface_ir_json_schema_for_descriptor,
};
