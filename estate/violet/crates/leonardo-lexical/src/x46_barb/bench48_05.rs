//! Fresh Sans-I/O Bench-48 chunk 05 (Consensus, Leases & Fencing: tasks 16..19).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_05: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-16",
        split: SansIoSplit::Holdout,
        mechanism: "ttl_lease_renewal_fsm",
        struct_name: "LeaseRenewalFsm",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (TTL lease grant/renew/expire/revoke):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaseCmd { Grant(u64, u64), Renew(u64, u64), Revoke, Tick(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaseStatus { Held { generation: u64, expires_at: u64 }, Expired, Revoked }
pub struct LeaseRenewalFsm { pub generation: u64, pub expires_at: u64, pub active: bool, pub revoked: bool }
```
Implement `pub fn step(&mut self, cmd: LeaseCmd) -> LeaseStatus`:
- `Revoke`: `active = false; revoked = true; Revoked`.
- If `revoked` (and not `Grant`): return `Revoked`.
- `Grant(now, ttl)`: `generation += 1; expires_at = now.saturating_add(ttl); active = true; revoked = false; Held { generation, expires_at }`.
- `Renew(now, ttl)`: if `active && now < expires_at` { `expires_at = expires_at.max(now.saturating_add(ttl)); Held { generation, expires_at } ` } else { `active = false; Expired` }.
- `Tick(now)`: if `active && now < expires_at` `Held { generation, expires_at }` else { `active = false; Expired` }.
Output ONLY `pub fn step(&mut self, cmd: LeaseCmd) -> LeaseStatus { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum LeaseCmd { Grant(u64, u64), Renew(u64, u64), Revoke, Tick(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum LeaseStatus { Held { generation: u64, expires_at: u64 }, Expired, Revoked }
#[allow(dead_code)] pub struct LeaseRenewalFsm { pub generation: u64, pub expires_at: u64, pub active: bool, pub revoked: bool }",
        gold_fn: "pub fn step(&mut self, cmd: LeaseCmd) -> LeaseStatus {
    match cmd {
        LeaseCmd::Revoke => {
            self.active = false;
            self.revoked = true;
            LeaseStatus::Revoked
        }
        LeaseCmd::Grant(now, ttl) => {
            self.generation += 1;
            self.expires_at = now.saturating_add(ttl);
            self.active = true;
            self.revoked = false;
            LeaseStatus::Held { generation: self.generation, expires_at: self.expires_at }
        }
        LeaseCmd::Renew(now, ttl) => {
            if self.revoked {
                return LeaseStatus::Revoked;
            }
            if self.active && now < self.expires_at {
                self.expires_at = self.expires_at.max(now.saturating_add(ttl));
                LeaseStatus::Held { generation: self.generation, expires_at: self.expires_at }
            } else {
                self.active = false;
                LeaseStatus::Expired
            }
        }
        LeaseCmd::Tick(now) => {
            if self.revoked {
                return LeaseStatus::Revoked;
            }
            if self.active && now < self.expires_at {
                LeaseStatus::Held { generation: self.generation, expires_at: self.expires_at }
            } else {
                self.active = false;
                LeaseStatus::Expired
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_lease_renewal() {
    let mut l = LeaseRenewalFsm { generation: 0, expires_at: 0, active: false, revoked: false };
    assert_eq!(l.step(LeaseCmd::Grant(10, 50)), LeaseStatus::Held { generation: 1, expires_at: 60 });
    assert_eq!(l.step(LeaseCmd::Renew(40, 50)), LeaseStatus::Held { generation: 1, expires_at: 90 });
    assert_eq!(l.step(LeaseCmd::Tick(90)), LeaseStatus::Expired);
    assert_eq!(l.step(LeaseCmd::Renew(91, 50)), LeaseStatus::Expired);
    assert_eq!(l.step(LeaseCmd::Revoke), LeaseStatus::Revoked);
    assert_eq!(l.step(LeaseCmd::Grant(100, 20)), LeaseStatus::Held { generation: 2, expires_at: 120 });
}",
    },
    SansIoTask {
        task_id: "sansio-b48-17",
        split: SansIoSplit::Holdout,
        mechanism: "bitmask_quorum_tally",
        struct_name: "QuorumVoteTally",
        fn_name: "cast",
        user_prompt: "Pure-Rust Sans-I/O task (bitmask majority quorum tally):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoteChoice { Yes, No }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuorumOutcome { Pending, Committed, Aborted, InvalidVoter }
pub struct QuorumVoteTally { pub cluster_size: u32, pub yes_mask: u64, pub no_mask: u64 }
```
Implement `pub fn cast(&mut self, node_id: u32, choice: VoteChoice) -> QuorumOutcome`:
- If `node_id >= cluster_size || cluster_size > 64 || cluster_size == 0`, return `InvalidVoter`.
- Let `bit = 1u64 << node_id`. Ignore if `(yes_mask | no_mask) & bit != 0` (no double-voting/flipping); else set bit in `yes_mask` or `no_mask`.
- Let `need = cluster_size / 2 + 1`.
- If `yes_mask.count_ones() >= need`, return `Committed`.
- Let `max_possible_yes = cluster_size - no_mask.count_ones()`; if `max_possible_yes < need`, return `Aborted`; else `Pending`.
Output ONLY `pub fn cast(&mut self, node_id: u32, choice: VoteChoice) -> QuorumOutcome { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum VoteChoice { Yes, No }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum QuorumOutcome { Pending, Committed, Aborted, InvalidVoter }
#[allow(dead_code)] pub struct QuorumVoteTally { pub cluster_size: u32, pub yes_mask: u64, pub no_mask: u64 }",
        gold_fn: "pub fn cast(&mut self, node_id: u32, choice: VoteChoice) -> QuorumOutcome {
    if self.cluster_size == 0 || self.cluster_size > 64 || node_id >= self.cluster_size {
        return QuorumOutcome::InvalidVoter;
    }
    let bit = 1u64 << node_id;
    if ((self.yes_mask | self.no_mask) & bit) == 0 {
        match choice {
            VoteChoice::Yes => self.yes_mask |= bit,
            VoteChoice::No => self.no_mask |= bit,
        }
    }
    let need = self.cluster_size / 2 + 1;
    if self.yes_mask.count_ones() >= need {
        QuorumOutcome::Committed
    } else if self.cluster_size - self.no_mask.count_ones() < need {
        QuorumOutcome::Aborted
    } else {
        QuorumOutcome::Pending
    }
}",
        held_out_tests: "#[test] fn test_quorum_tally() {
    let mut q = QuorumVoteTally { cluster_size: 5, yes_mask: 0, no_mask: 0 };
    assert_eq!(q.cast(5, VoteChoice::Yes), QuorumOutcome::InvalidVoter);
    assert_eq!(q.cast(0, VoteChoice::Yes), QuorumOutcome::Pending);
    assert_eq!(q.cast(0, VoteChoice::No), QuorumOutcome::Pending);
    assert_eq!(q.cast(1, VoteChoice::Yes), QuorumOutcome::Pending);
    assert_eq!(q.cast(2, VoteChoice::Yes), QuorumOutcome::Committed);
    let mut q2 = QuorumVoteTally { cluster_size: 4, yes_mask: 0, no_mask: 0 };
    assert_eq!(q2.cast(0, VoteChoice::No), QuorumOutcome::Pending);
    assert_eq!(q2.cast(1, VoteChoice::No), QuorumOutcome::Aborted);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-18",
        split: SansIoSplit::Holdout,
        mechanism: "raft_term_vote_guard",
        struct_name: "RaftTermGuard",
        fn_name: "request_vote",
        user_prompt: "Pure-Rust Sans-I/O task (Raft persistent term + log-freshness vote rule):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoteReply { Granted { term: u64 }, DeniedStaleTerm { current_term: u64 }, DeniedAlreadyVoted, DeniedStaleLog }
pub struct RaftTermGuard { pub current_term: u64, pub voted_for: Option<u32>, pub my_last_term: u64, pub my_last_idx: u64 }
```
Implement `pub fn request_vote(&mut self, cand_id: u32, cand_term: u64, last_log_term: u64, last_log_idx: u64) -> VoteReply`:
- If `cand_term < self.current_term`, return `DeniedStaleTerm { current_term: self.current_term }`.
- If `cand_term > self.current_term`: `self.current_term = cand_term; self.voted_for = None;`.
- If `let Some(v) = self.voted_for` && `v != cand_id`, return `DeniedAlreadyVoted`.
- Log is at least as up-to-date iff `(last_log_term > self.my_last_term) || (last_log_term == self.my_last_term && last_log_idx >= self.my_last_idx)`. If false, return `DeniedStaleLog`.
- Set `self.voted_for = Some(cand_id)` and return `Granted { term: self.current_term }`.
Output ONLY `pub fn request_vote(&mut self, cand_id: u32, cand_term: u64, last_log_term: u64, last_log_idx: u64) -> VoteReply { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum VoteReply { Granted { term: u64 }, DeniedStaleTerm { current_term: u64 }, DeniedAlreadyVoted, DeniedStaleLog }
#[allow(dead_code)] pub struct RaftTermGuard { pub current_term: u64, pub voted_for: Option<u32>, pub my_last_term: u64, pub my_last_idx: u64 }",
        gold_fn: "pub fn request_vote(&mut self, cand_id: u32, cand_term: u64, last_log_term: u64, last_log_idx: u64) -> VoteReply {
    if cand_term < self.current_term {
        return VoteReply::DeniedStaleTerm { current_term: self.current_term };
    }
    if cand_term > self.current_term {
        self.current_term = cand_term;
        self.voted_for = None;
    }
    if let Some(v) = self.voted_for && v != cand_id {
        return VoteReply::DeniedAlreadyVoted;
    }
    let up_to_date = last_log_term > self.my_last_term
        || (last_log_term == self.my_last_term && last_log_idx >= self.my_last_idx);
    if !up_to_date {
        return VoteReply::DeniedStaleLog;
    }
    self.voted_for = Some(cand_id);
    VoteReply::Granted { term: self.current_term }
}",
        held_out_tests: "#[test] fn test_raft_term_guard() {
    let mut r = RaftTermGuard { current_term: 3, voted_for: None, my_last_term: 2, my_last_idx: 10 };
    assert_eq!(r.request_vote(1, 2, 3, 1), VoteReply::DeniedStaleTerm { current_term: 3 });
    assert_eq!(r.request_vote(1, 3, 2, 9), VoteReply::DeniedStaleLog);
    assert_eq!(r.request_vote(1, 3, 2, 10), VoteReply::Granted { term: 3 });
    assert_eq!(r.request_vote(2, 3, 3, 1), VoteReply::DeniedAlreadyVoted);
    assert_eq!(r.request_vote(2, 4, 2, 11), VoteReply::Granted { term: 4 });
}",
    },
    SansIoTask {
        task_id: "sansio-b48-19",
        split: SansIoSplit::Holdout,
        mechanism: "split_brain_heartbeat_watchdog",
        struct_name: "SplitBrainWatchdog",
        fn_name: "tick_or_beat",
        user_prompt: "Pure-Rust Sans-I/O task (leader heartbeat miss / split-brain fence):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WatchdogEvt { Heartbeat(u64), Tick(u64), RejoinEpoch(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WatchdogState { Healthy, Suspect(u32), PartitionFenced }
pub struct SplitBrainWatchdog { pub epoch: u64, pub last_beat_ms: u64, pub beat_period_ms: u64, pub max_misses: u32, pub fenced: bool }
```
Implement `pub fn tick_or_beat(&mut self, ev: WatchdogEvt) -> WatchdogState`:
- `RejoinEpoch(e)`: if `e > self.epoch`, `self.epoch = e; self.fenced = false; self.last_beat_ms = 0; Healthy` else if `self.fenced` `PartitionFenced` else `Healthy`.
- If `self.fenced`: return `PartitionFenced`.
- `Heartbeat(now)`: `self.last_beat_ms = self.last_beat_ms.max(now); Healthy`.
- `Tick(now)`: let `misses = (now.saturating_sub(self.last_beat_ms) / self.beat_period_ms.max(1)) as u32`; if `misses >= self.max_misses` { `self.fenced = true; PartitionFenced` } else if `misses > 0` { `Suspect(misses)` } else `Healthy`.
Output ONLY `pub fn tick_or_beat(&mut self, ev: WatchdogEvt) -> WatchdogState { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum WatchdogEvt { Heartbeat(u64), Tick(u64), RejoinEpoch(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum WatchdogState { Healthy, Suspect(u32), PartitionFenced }
#[allow(dead_code)] pub struct SplitBrainWatchdog { pub epoch: u64, pub last_beat_ms: u64, pub beat_period_ms: u64, pub max_misses: u32, pub fenced: bool }",
        gold_fn: "pub fn tick_or_beat(&mut self, ev: WatchdogEvt) -> WatchdogState {
    match ev {
        WatchdogEvt::RejoinEpoch(e) => {
            if e > self.epoch {
                self.epoch = e;
                self.fenced = false;
                self.last_beat_ms = 0;
                WatchdogState::Healthy
            } else if self.fenced {
                WatchdogState::PartitionFenced
            } else {
                WatchdogState::Healthy
            }
        }
        _ if self.fenced => WatchdogState::PartitionFenced,
        WatchdogEvt::Heartbeat(now) => {
            self.last_beat_ms = self.last_beat_ms.max(now);
            WatchdogState::Healthy
        }
        WatchdogEvt::Tick(now) => {
            let misses = (now.saturating_sub(self.last_beat_ms) / self.beat_period_ms.max(1)) as u32;
            if misses >= self.max_misses {
                self.fenced = true;
                WatchdogState::PartitionFenced
            } else if misses > 0 {
                WatchdogState::Suspect(misses)
            } else {
                WatchdogState::Healthy
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_split_brain_watchdog() {
    let mut w = SplitBrainWatchdog { epoch: 1, last_beat_ms: 100, beat_period_ms: 50, max_misses: 3, fenced: false };
    assert_eq!(w.tick_or_beat(WatchdogEvt::Tick(140)), WatchdogState::Healthy);
    assert_eq!(w.tick_or_beat(WatchdogEvt::Tick(200)), WatchdogState::Suspect(2));
    assert_eq!(w.tick_or_beat(WatchdogEvt::Tick(250)), WatchdogState::PartitionFenced);
    assert_eq!(w.tick_or_beat(WatchdogEvt::Heartbeat(260)), WatchdogState::PartitionFenced);
    assert_eq!(w.tick_or_beat(WatchdogEvt::RejoinEpoch(2)), WatchdogState::Healthy);
}",
    },
];
