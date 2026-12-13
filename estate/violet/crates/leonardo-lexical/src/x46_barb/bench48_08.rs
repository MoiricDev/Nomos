//! Fresh Sans-I/O Bench-48 chunk 08 (Protocol Negotiation & Security: tasks 28..31).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_08: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-28",
        split: SansIoSplit::Holdout,
        mechanism: "bitmask_version_negotiator",
        struct_name: "VersionNegotiator",
        fn_name: "negotiate",
        user_prompt: "Pure-Rust Sans-I/O task (protocol version bitmask negotiator):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NegOutcome { Selected(u8), NoCommonVersion, DowngradeBlocked }
pub struct VersionNegotiator { pub local_mask: u32, pub min_version: u8 }
```
Implement `pub fn negotiate(&self, peer_mask: u32) -> NegOutcome`:
- Version `v` (`0..32`) corresponds to bit `1u32 << v`.
- Let `common = self.local_mask & peer_mask`.
- If `common == 0`, return `NoCommonVersion`.
- Highest common version is `best = (31 - common.leading_zeros()) as u8`.
- If `best < self.min_version`, return `DowngradeBlocked`; else return `Selected(best)`.
Output ONLY `pub fn negotiate(&self, peer_mask: u32) -> NegOutcome { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum NegOutcome { Selected(u8), NoCommonVersion, DowngradeBlocked }
#[allow(dead_code)] pub struct VersionNegotiator { pub local_mask: u32, pub min_version: u8 }",
        gold_fn: "pub fn negotiate(&self, peer_mask: u32) -> NegOutcome {
    let common = self.local_mask & peer_mask;
    if common == 0 {
        return NegOutcome::NoCommonVersion;
    }
    let best = (31 - common.leading_zeros()) as u8;
    if best < self.min_version {
        NegOutcome::DowngradeBlocked
    } else {
        NegOutcome::Selected(best)
    }
}",
        held_out_tests: "#[test] fn test_version_negotiator() {
    let n = VersionNegotiator { local_mask: 0b1110, min_version: 2 };
    assert_eq!(n.negotiate(0b0001), NegOutcome::NoCommonVersion);
    assert_eq!(n.negotiate(0b0010), NegOutcome::DowngradeBlocked);
    assert_eq!(n.negotiate(0b1100), NegOutcome::Selected(3));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-29",
        split: SansIoSplit::Holdout,
        mechanism: "anti_replay_nonce_window",
        struct_name: "NonceReplayWindow",
        fn_name: "check_and_accept",
        user_prompt: "Pure-Rust Sans-I/O task (IPsec/WG 64-bit sliding anti-replay nonce window):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplayVerdict { Accept, RejectTooOld, RejectDuplicate }
pub struct NonceReplayWindow { pub last_seq: u64, pub bitmap: u64, pub initialized: bool }
```
Implement `pub fn check_and_accept(&mut self, seq: u64) -> ReplayVerdict`:
- Note: `bitmap` bit `0` tracks `last_seq`, bit `k` tracks `last_seq - k` for `0 <= k < 64`.
- If `!initialized`: `initialized = true; last_seq = seq; bitmap = 1; return Accept;`.
- If `seq > last_seq`: let `shift = seq - last_seq`; `bitmap = if shift >= 64 { 1 } else { (bitmap << shift) | 1 }`; `last_seq = seq; return Accept;`.
- Let `diff = last_seq - seq`; if `diff >= 64`, return `RejectTooOld`.
- Let `bit = 1u64 << diff`; if `(bitmap & bit) != 0`, return `RejectDuplicate`.
- Set `bitmap |= bit` and return `Accept`.
Output ONLY `pub fn check_and_accept(&mut self, seq: u64) -> ReplayVerdict { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ReplayVerdict { Accept, RejectTooOld, RejectDuplicate }
#[allow(dead_code)] pub struct NonceReplayWindow { pub last_seq: u64, pub bitmap: u64, pub initialized: bool }",
        gold_fn: "pub fn check_and_accept(&mut self, seq: u64) -> ReplayVerdict {
    if !self.initialized {
        self.initialized = true;
        self.last_seq = seq;
        self.bitmap = 1;
        return ReplayVerdict::Accept;
    }
    if seq > self.last_seq {
        let shift = seq - self.last_seq;
        self.bitmap = if shift >= 64 { 1 } else { (self.bitmap << shift) | 1 };
        self.last_seq = seq;
        return ReplayVerdict::Accept;
    }
    let diff = self.last_seq - seq;
    if diff >= 64 {
        return ReplayVerdict::RejectTooOld;
    }
    let bit = 1u64 << diff;
    if (self.bitmap & bit) != 0 {
        ReplayVerdict::RejectDuplicate
    } else {
        self.bitmap |= bit;
        ReplayVerdict::Accept
    }
}",
        held_out_tests: "#[test] fn test_nonce_replay() {
    let mut w = NonceReplayWindow { last_seq: 0, bitmap: 0, initialized: false };
    assert_eq!(w.check_and_accept(10), ReplayVerdict::Accept);
    assert_eq!(w.check_and_accept(10), ReplayVerdict::RejectDuplicate);
    assert_eq!(w.check_and_accept(75), ReplayVerdict::Accept);
    assert_eq!(w.check_and_accept(10), ReplayVerdict::RejectTooOld);
    assert_eq!(w.check_and_accept(70), ReplayVerdict::Accept);
    assert_eq!(w.check_and_accept(70), ReplayVerdict::RejectDuplicate);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-30",
        split: SansIoSplit::Holdout,
        mechanism: "key_rotation_grace_lifecycle",
        struct_name: "KeyRotationSchedule",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (epoch key rotation with verify-grace window):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyOp { Rotate { new_key_id: u32, now_s: u64 }, VerifyKey(u32, u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyCheck { ActiveKey(u32), GraceValid, Rejected }
pub struct KeyRotationSchedule { pub active_id: u32, pub prev_id: Option<u32>, pub grace_until_s: u64, pub grace_len_s: u64 }
```
Implement `pub fn step(&mut self, op: KeyOp) -> KeyCheck`:
- `Rotate { new_key_id, now_s }`: if `new_key_id == active_id`, return `ActiveKey(active_id)`; else `prev_id = Some(active_id); active_id = new_key_id; grace_until_s = now_s.saturating_add(grace_len_s); ActiveKey(active_id)`.
- `VerifyKey(kid, now_s)`: if `kid == active_id`, return `ActiveKey(kid)`. If `prev_id == Some(kid)` && `now_s <= grace_until_s`, return `GraceValid`. Else `Rejected`.
Output ONLY `pub fn step(&mut self, op: KeyOp) -> KeyCheck { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum KeyOp { Rotate { new_key_id: u32, now_s: u64 }, VerifyKey(u32, u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum KeyCheck { ActiveKey(u32), GraceValid, Rejected }
#[allow(dead_code)] pub struct KeyRotationSchedule { pub active_id: u32, pub prev_id: Option<u32>, pub grace_until_s: u64, pub grace_len_s: u64 }",
        gold_fn: "pub fn step(&mut self, op: KeyOp) -> KeyCheck {
    match op {
        KeyOp::Rotate { new_key_id, now_s } => {
            if new_key_id != self.active_id {
                self.prev_id = Some(self.active_id);
                self.active_id = new_key_id;
                self.grace_until_s = now_s.saturating_add(self.grace_len_s);
            }
            KeyCheck::ActiveKey(self.active_id)
        }
        KeyOp::VerifyKey(kid, now_s) => {
            if kid == self.active_id {
                KeyCheck::ActiveKey(kid)
            } else if self.prev_id == Some(kid) && now_s <= self.grace_until_s {
                KeyCheck::GraceValid
            } else {
                KeyCheck::Rejected
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_key_rotation() {
    let mut k = KeyRotationSchedule { active_id: 1, prev_id: None, grace_until_s: 0, grace_len_s: 30 };
    assert_eq!(k.step(KeyOp::Rotate { new_key_id: 2, now_s: 100 }), KeyCheck::ActiveKey(2));
    assert_eq!(k.step(KeyOp::VerifyKey(1, 130)), KeyCheck::GraceValid);
    assert_eq!(k.step(KeyOp::VerifyKey(1, 131)), KeyCheck::Rejected);
    assert_eq!(k.step(KeyOp::VerifyKey(2, 200)), KeyCheck::ActiveKey(2));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-31",
        split: SansIoSplit::Holdout,
        mechanism: "capability_attenuation_guard",
        struct_name: "CapabilityMaskCheck",
        fn_name: "delegate_and_check",
        user_prompt: "Pure-Rust Sans-I/O task (monotonic capability attenuation & privilege check):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapOp { Attenuate(u64), Invoke(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapRes { Permitted(u64), DeniedEscalation, DeniedMissing }
pub struct CapabilityMaskCheck { pub held_mask: u64 }
```
Implement `pub fn delegate_and_check(&mut self, op: CapOp) -> CapRes`:
- `Attenuate(req_mask)`: if `(req_mask & !self.held_mask) != 0`, return `DeniedEscalation` (do NOT modify `held_mask`); else `self.held_mask = req_mask; Permitted(self.held_mask)`.
- `Invoke(need_mask)`: if `(need_mask & self.held_mask) == need_mask`, return `Permitted(self.held_mask)`; else `DeniedMissing`.
Output ONLY `pub fn delegate_and_check(&mut self, op: CapOp) -> CapRes { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CapOp { Attenuate(u64), Invoke(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CapRes { Permitted(u64), DeniedEscalation, DeniedMissing }
#[allow(dead_code)] pub struct CapabilityMaskCheck { pub held_mask: u64 }",
        gold_fn: "pub fn delegate_and_check(&mut self, op: CapOp) -> CapRes {
    match op {
        CapOp::Attenuate(req) => {
            if (req & !self.held_mask) != 0 {
                CapRes::DeniedEscalation
            } else {
                self.held_mask = req;
                CapRes::Permitted(self.held_mask)
            }
        }
        CapOp::Invoke(need) => {
            if (need & self.held_mask) == need {
                CapRes::Permitted(self.held_mask)
            } else {
                CapRes::DeniedMissing
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_capability_mask() {
    let mut c = CapabilityMaskCheck { held_mask: 0b1011 };
    assert_eq!(c.delegate_and_check(CapOp::Attenuate(0b1111)), CapRes::DeniedEscalation);
    assert_eq!(c.delegate_and_check(CapOp::Attenuate(0b1001)), CapRes::Permitted(0b1001));
    assert_eq!(c.delegate_and_check(CapOp::Invoke(0b0010)), CapRes::DeniedMissing);
    assert_eq!(c.delegate_and_check(CapOp::Invoke(0b1000)), CapRes::Permitted(0b1001));
}",
    },
];
