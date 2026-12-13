# Slice 03: ClockStamp and CLOCK_BOOTTIME Monotonicity

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/03-clock-stamp-boottime`
- **Issue.** none

## Goal

Introduce `nomos-core::time::ClockStamp` to bind `boot_id_hash`, `CLOCK_BOOTTIME` nanoseconds, and `wall_epoch_secs` across suspend/resume and reboot transitions, and switch `nomos-substrate-linux` from `CLOCK_MONOTONIC` to `CLOCK_BOOTTIME` so workstation suspend advances cooldowns and deadlines.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/time.rs`, `crates/core/nomos-core/src/lib.rs` | Add `ClockStamp` (`boot_id_hash`, `boottime_ns`, `wall_epoch_secs`) and pure comparison methods `is_rebooted_since`, `elapsed_boottime_ns`, and `is_expired_at` |
| Port | `crates/ports/nomos-substrate/src/lib.rs` | Add provided method `Mutate::clock_stamp` defaulting from `current_instant()` |
| App | `crates/app/nomos-app/src/driver.rs` | Pass sampled `live_now` into `effect_deadline_reached` instead of calling `substrate.current_instant()` inside the predicate |
| Adapter | `crates/adapters/nomos-substrate-linux/src/lib.rs`, `crates/adapters/nomos-substrate-linux/src/boot_clock.rs`, `crates/adapters/nomos-substrate-mock/src/lib.rs` | Switch Linux `now()` to `ClockId::Boottime`, implement `Mutate::clock_stamp` on `LinuxHost` and `MockHost`, and add `CLOCK_BOOTTIME` unit test |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Content digest type | `crates/core/nomos-core/src/resource.rs` | `Digest` for `ClockStamp::boot_id_hash` |
| SHA-256 hashing | `crates/core/nomos-canon/src/sha256.rs` | Hash `/proc/sys/kernel/random/boot_id` in `nomos-substrate-linux` |
| Boot epoch persistence | `crates/adapters/nomos-substrate-linux/src/boot_clock.rs` | `current_boot_id`, `current_wall_ns`, and `crate::now()` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Pure suspend- and reboot-aware clock stamps | `crates/core/nomos-core/src/time.rs` | Duplicate `ClockStamp` or boot-id comparison structs in `ports/`, `app/`, or `adapters/` |

## Oracle

- `crates/core/nomos-core/src/time.rs` inline unit tests (regression tests for normal progression, lid-closed suspend advancing `boottime_ns`, and `boot_id_hash` reboot detection).
- `crates/adapters/nomos-substrate-linux/src/boot_clock.rs` inline unit test (regression test for `CLOCK_BOOTTIME` semantics and suspend-elapsed `boottime_ns`).
- `crates/app/nomos-app/tests/deadline_driver.rs` (verifier integration test for `effect_deadline_reached`).
- `cargo xtask check-layers`, `cargo xtask check-core-purity`, and `cargo xtask mutants semantic`.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `ClockStamp::is_rebooted_since` | $O(1)$ | $O(1)$ | No | Proof (fixed 32-byte comparison) |
| `ClockStamp::elapsed_boottime_ns` | $O(1)$ | $O(1)$ | No | Proof (fixed comparison and `checked_sub`) |
| `ClockStamp::is_expired_at` | $O(1)$ | $O(1)$ | No | Proof (three scalar/fixed-array comparisons) |
| `Mutate::clock_stamp` | $O(1)$ | $O(1)$ | No | Proof (bounded read of `/proc/sys/kernel/random/boot_id` and two `clock_gettime` calls) |
| `effect_deadline_reached` | $O(1)$ | $O(1)$ | No | Proof (two `Instant` comparisons) |

## ADRs and Trust-Boundary Commits

- None required unless `tests/semantic-mutants/patches/` line offsets shift, in which case those patch updates land in a separate `Trust-Boundary: verifier` commit.

## Deletes

- Removes the hidden `substrate.current_instant()` call inside `effect_deadline_reached` in `crates/app/nomos-app/src/driver.rs`.

## Depends On

- Slice 00 (`stack/v0.3.0-alpha.1/00-governance-and-toolchain`).

## Unchecked

- Live kernel suspend/resume wall-time drift across real ACPI S3 sleep is not exercised in unit tests and requires hardware soak verification.
