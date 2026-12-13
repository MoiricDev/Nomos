//! Pure offload domain semantics: micro-USD budget admission, 9-state
//! lifecycle FSM, resource scope guard, and hardware-to-disk matrix.

pub mod budget;
pub mod fsm;
pub mod nar;
pub mod profiles;
pub mod scope;
pub mod staging;
