//! Pure-Rust Sans-I/O tasks chunk C.
#![forbid(unsafe_code)]

use super::sansio_swe::{SansIoSplit, SansIoTask};

pub const TRAIN_SANSIO_C: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-tr-08",
        split: SansIoSplit::Train,
        mechanism: "flow_control_credit_window",
        struct_name: "CreditWindow",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (flow-control credit window):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CreditEvt { SendData(u32), GrantCredits(u32) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CreditRes { Sent(u32), BlockedNoCredit, CreditsNow(u32), Overflow }
pub struct CreditWindow { pub peer_credits: u32, pub max_credits: u32, pub total_sent: u64 }
```
Implement `pub fn step(&mut self, ev: CreditEvt) -> CreditRes`:
- `SendData(n)`: if `n > peer_credits`, return `BlockedNoCredit`; else `peer_credits -= n`, `total_sent += u64::from(n)`, return `Sent(n)`.
- `GrantCredits(c)`: if `peer_credits.saturating_add(c) > max_credits`, return `Overflow`; else `peer_credits += c`, return `CreditsNow(peer_credits)`.
Output ONLY `pub fn step(&mut self, ev: CreditEvt) -> CreditRes { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CreditEvt { SendData(u32), GrantCredits(u32) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CreditRes { Sent(u32), BlockedNoCredit, CreditsNow(u32), Overflow }
#[allow(dead_code)] pub struct CreditWindow { pub peer_credits: u32, pub max_credits: u32, pub total_sent: u64 }",
        gold_fn: "pub fn step(&mut self, ev: CreditEvt) -> CreditRes {
    match ev {
        CreditEvt::SendData(n) => {
            if n > self.peer_credits {
                CreditRes::BlockedNoCredit
            } else {
                self.peer_credits -= n;
                self.total_sent += u64::from(n);
                CreditRes::Sent(n)
            }
        }
        CreditEvt::GrantCredits(c) => {
            if self.peer_credits.saturating_add(c) > self.max_credits {
                CreditRes::Overflow
            } else {
                self.peer_credits += c;
                CreditRes::CreditsNow(self.peer_credits)
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_credit_window() {
    let mut w = CreditWindow { peer_credits: 100, max_credits: 120, total_sent: 0 };
    assert_eq!(w.step(CreditEvt::SendData(40)), CreditRes::Sent(40));
    assert_eq!(w.step(CreditEvt::SendData(61)), CreditRes::BlockedNoCredit);
    assert_eq!(w.step(CreditEvt::GrantCredits(61)), CreditRes::Overflow);
    assert_eq!(w.step(CreditEvt::GrantCredits(50)), CreditRes::CreditsNow(110));
    assert_eq!(w.step(CreditEvt::SendData(110)), CreditRes::Sent(110));
    assert_eq!(w.total_sent, 150);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-09",
        split: SansIoSplit::Train,
        mechanism: "idempotent_ack_dedup",
        struct_name: "AckDedup",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (idempotent ack dedup):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AckStatus { Fresh, Duplicate, TooOld, AheadOfWindow }
pub struct AckDedup { pub seen_bitmap: u64, pub base_id: u64 }
```
Implement `pub fn step(&mut self, msg_id: u64) -> AckStatus`:
- If `msg_id < base_id`, return `TooOld`. Let `off = msg_id - base_id`; if `off >= 64`, return `AheadOfWindow`.
- Let `bit = 1u64 << off`; if `(seen_bitmap & bit) != 0`, return `Duplicate`.
- Set `seen_bitmap |= bit`; while `(seen_bitmap & 1) == 1 { seen_bitmap >>= 1; base_id += 1; }`; return `Fresh`.
Output ONLY `pub fn step(&mut self, msg_id: u64) -> AckStatus { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum AckStatus { Fresh, Duplicate, TooOld, AheadOfWindow }
#[allow(dead_code)] pub struct AckDedup { pub seen_bitmap: u64, pub base_id: u64 }",
        gold_fn: "pub fn step(&mut self, msg_id: u64) -> AckStatus {
    if msg_id < self.base_id {
        return AckStatus::TooOld;
    }
    let off = msg_id - self.base_id;
    if off >= 64 {
        return AckStatus::AheadOfWindow;
    }
    let bit = 1u64 << off;
    if (self.seen_bitmap & bit) != 0 {
        return AckStatus::Duplicate;
    }
    self.seen_bitmap |= bit;
    while (self.seen_bitmap & 1) == 1 {
        self.seen_bitmap >>= 1;
        self.base_id += 1;
    }
    AckStatus::Fresh
}",
        held_out_tests: "#[test] fn test_ack_dedup() {
    let mut a = AckDedup { seen_bitmap: 0, base_id: 1 };
    assert_eq!(a.step(0), AckStatus::TooOld);
    assert_eq!(a.step(2), AckStatus::Fresh);
    assert_eq!(a.step(2), AckStatus::Duplicate);
    assert_eq!(a.step(65), AckStatus::AheadOfWindow);
    assert_eq!(a.step(1), AckStatus::Fresh);
    assert_eq!(a.base_id, 3);
    assert_eq!(a.step(2), AckStatus::TooOld);
    assert_eq!(a.step(65), AckStatus::Fresh);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-10",
        split: SansIoSplit::Train,
        mechanism: "keepalive_idle_timeout",
        struct_name: "KeepaliveState",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (keepalive idle timeout):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeepaliveIn { Tick(u64), RecvData(u64), RecvPong(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeepaliveOut { Ok, SendPing, TimedOut }
pub struct KeepaliveState { pub last_rx_ms: u64, pub ping_sent_at_ms: Option<u64>, pub idle_ms: u64, pub pong_wait_ms: u64 }
```
Implement `pub fn step(&mut self, ev: KeepaliveIn) -> KeepaliveOut`:
- `RecvData(now)` | `RecvPong(now)`: `last_rx_ms = last_rx_ms.max(now); ping_sent_at_ms = None; Ok`.
- `Tick(now)`: if `let Some(p) = ping_sent_at_ms`, return `TimedOut` if `now.saturating_sub(p) >= pong_wait_ms` else `Ok`. Otherwise if `now.saturating_sub(last_rx_ms) >= idle_ms`, set `ping_sent_at_ms = Some(now)` and return `SendPing`; else `Ok`.
Output ONLY `pub fn step(&mut self, ev: KeepaliveIn) -> KeepaliveOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum KeepaliveIn { Tick(u64), RecvData(u64), RecvPong(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum KeepaliveOut { Ok, SendPing, TimedOut }
#[allow(dead_code)] pub struct KeepaliveState { pub last_rx_ms: u64, pub ping_sent_at_ms: Option<u64>, pub idle_ms: u64, pub pong_wait_ms: u64 }",
        gold_fn: "pub fn step(&mut self, ev: KeepaliveIn) -> KeepaliveOut {
    match ev {
        KeepaliveIn::RecvData(now) | KeepaliveIn::RecvPong(now) => {
            self.last_rx_ms = self.last_rx_ms.max(now);
            self.ping_sent_at_ms = None;
            KeepaliveOut::Ok
        }
        KeepaliveIn::Tick(now) => {
            if let Some(sent) = self.ping_sent_at_ms {
                if now.saturating_sub(sent) >= self.pong_wait_ms {
                    KeepaliveOut::TimedOut
                } else {
                    KeepaliveOut::Ok
                }
            } else if now.saturating_sub(self.last_rx_ms) >= self.idle_ms {
                self.ping_sent_at_ms = Some(now);
                KeepaliveOut::SendPing
            } else {
                KeepaliveOut::Ok
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_keepalive() {
    let mut k = KeepaliveState { last_rx_ms: 100, ping_sent_at_ms: None, idle_ms: 500, pong_wait_ms: 200 };
    assert_eq!(k.step(KeepaliveIn::Tick(599)), KeepaliveOut::Ok);
    assert_eq!(k.step(KeepaliveIn::Tick(600)), KeepaliveOut::SendPing);
    assert_eq!(k.step(KeepaliveIn::Tick(799)), KeepaliveOut::Ok);
    assert_eq!(k.step(KeepaliveIn::RecvPong(799)), KeepaliveOut::Ok);
    assert_eq!(k.step(KeepaliveIn::Tick(1299)), KeepaliveOut::SendPing);
    assert_eq!(k.step(KeepaliveIn::Tick(1500)), KeepaliveOut::TimedOut);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-11",
        split: SansIoSplit::Train,
        mechanism: "graceful_half_close_drain",
        struct_name: "HalfCloseMux",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (graceful half-close drain):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseEvt { QueueOut(usize), FlushOut(usize), LocalClose, PeerFin }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseState { Open, HalfClosedLocal, HalfClosedRemote, FullyClosed }
pub struct HalfCloseMux { pub local_fin: bool, pub peer_fin: bool, pub out_pending: usize }
```
Implement `pub fn step(&mut self, ev: CloseEvt) -> CloseState`:
- `QueueOut(n)`: if `!local_fin` { `out_pending = out_pending.saturating_add(n)` }.
- `FlushOut(n)`: `out_pending = out_pending.saturating_sub(n)`.
- `LocalClose`: `local_fin = true`. `PeerFin`: `peer_fin = true`.
- Return `FullyClosed` iff `local_fin && peer_fin && out_pending == 0`; else if `local_fin` -> `HalfClosedLocal`; else if `peer_fin` -> `HalfClosedRemote`; else `Open`.
Output ONLY `pub fn step(&mut self, ev: CloseEvt) -> CloseState { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CloseEvt { QueueOut(usize), FlushOut(usize), LocalClose, PeerFin }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CloseState { Open, HalfClosedLocal, HalfClosedRemote, FullyClosed }
#[allow(dead_code)] pub struct HalfCloseMux { pub local_fin: bool, pub peer_fin: bool, pub out_pending: usize }",
        gold_fn: "pub fn step(&mut self, ev: CloseEvt) -> CloseState {
    match ev {
        CloseEvt::QueueOut(n) => {
            if !self.local_fin {
                self.out_pending = self.out_pending.saturating_add(n);
            }
        }
        CloseEvt::FlushOut(n) => self.out_pending = self.out_pending.saturating_sub(n),
        CloseEvt::LocalClose => self.local_fin = true,
        CloseEvt::PeerFin => self.peer_fin = true,
    }
    if self.local_fin && self.peer_fin && self.out_pending == 0 {
        CloseState::FullyClosed
    } else if self.local_fin {
        CloseState::HalfClosedLocal
    } else if self.peer_fin {
        CloseState::HalfClosedRemote
    } else {
        CloseState::Open
    }
}",
        held_out_tests: "#[test] fn test_half_close() {
    let mut m = HalfCloseMux { local_fin: false, peer_fin: false, out_pending: 0 };
    assert_eq!(m.step(CloseEvt::QueueOut(12)), CloseState::Open);
    assert_eq!(m.step(CloseEvt::PeerFin), CloseState::HalfClosedRemote);
    assert_eq!(m.step(CloseEvt::LocalClose), CloseState::HalfClosedLocal);
    assert_eq!(m.step(CloseEvt::QueueOut(5)), CloseState::HalfClosedLocal);
    assert_eq!(m.out_pending, 12);
    assert_eq!(m.step(CloseEvt::FlushOut(12)), CloseState::FullyClosed);
}",
    },
];

pub fn build_parameterized_train_examples(count: usize) -> Vec<(String, String, String, String)> {
    const PREFIXES: [&str; 4] = ["", "Mux", "Rpc", "Wire"];
    const TASK_TYPES: [&[&str]; 12] = [
        &["FrameQueue", "QueueEvent", "QueueAction"],
        &["DecoderDrain", "DecodeCmd", "DecodeStep"],
        &["EpochFence", "FenceMsg", "FenceVerdict"],
        &["RetryBackoff", "RetryOut"],
        &["TlsGate", "TlsPhase", "TlsInput", "TlsOutput"],
        &["TokenBucket"],
        &["CircuitBreaker", "BreakerState", "BreakerEvt"],
        &["ReorderWindow", "SeqResult"],
        &["CreditWindow", "CreditEvt", "CreditRes"],
        &["AckDedup", "AckStatus"],
        &["KeepaliveState", "KeepaliveIn", "KeepaliveOut"],
        &["HalfCloseMux", "CloseEvt", "CloseState"],
    ];
    let tasks = super::sansio_swe::train_sansio_tasks();
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let tidx = idx % tasks.len();
        let rep = idx / tasks.len();
        let task = tasks[tidx];
        let pfx = PREFIXES[rep % PREFIXES.len()];
        let (mut prompt, mut gold) = (task.user_prompt.to_string(), task.gold_fn.to_string());
        if !pfx.is_empty() {
            for &ty in TASK_TYPES[tidx] {
                let rep_ty = format!("{pfx}{ty}");
                prompt = prompt.replace(ty, &rep_ty);
                gold = gold.replace(ty, &rep_ty);
            }
        }
        let header = format!(
            "// Variant X45-SIO-{idx:03} (mechanism: {}, cap_hint: {}, type: {pfx}{})",
            task.mechanism, 16 + rep * 7 + tidx * 3, task.struct_name,
        );
        out.push((format!("x45-sio-tr-{idx:03}"), format!("sansio_{}", task.mechanism), format!("{header}\n{prompt}"), gold));
    }
    out
}

