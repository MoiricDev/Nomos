//! Verifier oracle tests for `nomos_core::nix` (Nixbase32, NarInfoFingerprint, GenerationMachine).

use nomos_core::machine::Machine;
use nomos_core::nix::generation::{
    GenerationEffect, GenerationInput, GenerationMachine, GenerationObservation, GenerationSpec,
    GenerationState, RollbackReason, SwitchAction,
};
use nomos_core::nix::narinfo::{NarInfoError, NarInfoFingerprint};
use nomos_core::nix::store_path::{
    NIXBASE32_ALPHABET, StorePathBasename, StorePathError, parse_store_path,
};
use nomos_core::resource::Digest;
use nomos_core::time::ClockStamp;

const VALID_HASH_A: &str = "0123456789abcdfghijklmnpqrsvwxyz";
const VALID_HASH_B: &str = "zyxwvsrqpnmlkjihgfdcba9876543210";

fn stamp(boot: u8, boottime_ns: u64, wall_epoch_secs: u64) -> ClockStamp {
    ClockStamp {
        boot_id_hash: Digest::from_bytes([boot; 32]),
        boottime_ns,
        wall_epoch_secs,
    }
}

#[test]
fn nixbase32_alphabet_and_store_path_validation() {
    assert_eq!(NIXBASE32_ALPHABET.len(), 32);
    for forbidden in *b"eotu" {
        assert!(!NIXBASE32_ALPHABET.contains(&forbidden));
    }

    let basename = format!("{VALID_HASH_A}-nixos-system-node-26.11");
    let parsed = StorePathBasename::new(&basename).expect("valid nixbase32 basename");
    assert_eq!(parsed.hash(), VALID_HASH_A);
    assert_eq!(parsed.name(), "nixos-system-node-26.11");
    assert_eq!(parsed.canonical_path(), format!("/nix/store/{basename}"));
    assert_eq!(
        parse_store_path(&format!("/nix/store/{basename}")),
        Ok(parsed)
    );

    // Reject e, o, t, u in the 32-char hash.
    for bad_char in ['e', 'o', 't', 'u', 'A'] {
        let mut bad_hash = String::from(&VALID_HASH_A[..31]);
        bad_hash.push(bad_char);
        let bad = format!("{bad_hash}-pkg");
        assert_eq!(
            StorePathBasename::new(&bad),
            Err(StorePathError::InvalidNixbase32Char(bad_char))
        );
    }

    assert_eq!(
        StorePathBasename::new("01234-short"),
        Err(StorePathError::InvalidHashLength)
    );
    assert_eq!(
        StorePathBasename::new(&format!("{VALID_HASH_A}-")),
        Err(StorePathError::EmptyName)
    );
    assert_eq!(
        StorePathBasename::new(&format!("{VALID_HASH_A}-..")),
        Err(StorePathError::DotName)
    );
    assert_eq!(
        parse_store_path(&format!("/var/nix/{basename}")),
        Err(StorePathError::MissingStorePrefix)
    );
}

#[test]
fn narinfo_fingerprint_is_deterministic_and_roundtrips() {
    let target = StorePathBasename::new(&format!("{VALID_HASH_A}-app-1.0")).unwrap();
    let ref_a = StorePathBasename::new(&format!("{VALID_HASH_A}-glibc-2.40")).unwrap();
    let ref_b = StorePathBasename::new(&format!("{VALID_HASH_B}-openssl-3.0")).unwrap();

    // Provide references out of order and with duplicates.
    let fp1 = NarInfoFingerprint::new(
        target.clone(),
        "sha256:0000000000000000000000000000000000000000000000000000".into(),
        4096,
        vec![ref_b.clone(), ref_a.clone(), ref_b.clone()],
    )
    .unwrap();
    let fp2 = NarInfoFingerprint::new(
        target,
        "sha256:0000000000000000000000000000000000000000000000000000".into(),
        4096,
        vec![ref_a.clone(), ref_b.clone()],
    )
    .unwrap();

    assert_eq!(fp1, fp2);
    assert_eq!(fp1.references(), &[ref_a, ref_b]);
    let encoded = fp1.to_fingerprint_string();
    assert_eq!(NarInfoFingerprint::parse(&encoded), Ok(fp1));

    assert_eq!(
        NarInfoFingerprint::parse("2;/nix/store/x;sha256:abc;10;"),
        Err(NarInfoError::UnsupportedVersion)
    );
}

#[test]
fn generation_machine_commit_before_switch_and_confirm() {
    let prev = StorePathBasename::new(&format!("{VALID_HASH_A}-nixos-system-prev")).unwrap();
    let next = StorePathBasename::new(&format!("{VALID_HASH_B}-nixos-system-next")).unwrap();
    let t0 = stamp(1, 10_000_000_000, 1_700_000_010);

    let initial = GenerationState::Idle {
        active: Some(prev.clone()),
        active_generation: Some(41),
    };
    let spec = GenerationSpec {
        generation: 42,
        toplevel: next.clone(),
        profile_name: "system".into(),
        specialisation: None,
        action: SwitchAction::Switch,
        confirm_window_ns: 30_000_000_000,
    };
    let observed = GenerationObservation {
        booted_system: Some(prev.clone()),
        current_system: Some(prev),
        active_generation: Some(41),
        active_toplevel: None,
        bootspec: None,
        now: t0,
    };

    let d1 = GenerationMachine::step(
        &initial,
        GenerationInput::BeginConverge {
            spec: Box::new(spec),
            observed: Box::new(observed),
        },
    );
    assert_eq!(d1.effects.len(), 2);
    assert!(matches!(
        d1.effects[0],
        GenerationEffect::SwapProfileLink { generation: 42, .. }
    ));
    assert!(matches!(
        d1.effects[1],
        GenerationEffect::ExecSwitchToConfiguration {
            action: SwitchAction::Switch,
            ..
        }
    ));

    let t1 = stamp(1, 20_000_000_000, 1_700_000_020);
    let d2 = GenerationMachine::step(
        &d1.state,
        GenerationInput::ConfirmHealth {
            healthy: true,
            now: t1,
        },
    );
    assert!(d2.effects.is_empty());
    assert_eq!(
        d2.state,
        GenerationState::Confirmed {
            active: next,
            active_generation: 42,
        }
    );
}

#[test]
fn generation_machine_deadman_rolls_back_on_suspend_and_reboot() {
    let prev = StorePathBasename::new(&format!("{VALID_HASH_A}-nixos-system-prev")).unwrap();
    let next = StorePathBasename::new(&format!("{VALID_HASH_B}-nixos-system-next")).unwrap();
    let t0 = stamp(5, 100_000_000_000, 1_700_000_100);

    let awaiting = GenerationMachine::step(
        &GenerationState::Idle {
            active: Some(prev.clone()),
            active_generation: Some(10),
        },
        GenerationInput::BeginConverge {
            spec: Box::new(GenerationSpec {
                generation: 11,
                toplevel: next.clone(),
                profile_name: "system".into(),
                specialisation: None,
                action: SwitchAction::Switch,
                confirm_window_ns: 30_000_000_000,
            }),
            observed: Box::new(GenerationObservation {
                booted_system: Some(prev.clone()),
                current_system: Some(prev.clone()),
                active_generation: Some(10),
                active_toplevel: Some(prev.clone()),
                bootspec: None,
                now: t0,
            }),
        },
    )
    .state;

    // 1. Lid-closed suspend advances CLOCK_BOOTTIME past 30s deadline on same boot_id_hash.
    let after_suspend = stamp(5, 145_000_000_000, 1_700_000_145);
    let suspend_decision =
        GenerationMachine::step(&awaiting, GenerationInput::Tick { now: after_suspend });
    assert_eq!(
        suspend_decision.state,
        GenerationState::RolledBack {
            active: prev.clone(),
            active_generation: Some(10),
            failed_target: next.clone(),
            reason: RollbackReason::DeadlineExpired,
        }
    );
    assert_eq!(suspend_decision.effects.len(), 3);
    assert!(matches!(
        suspend_decision.effects[2],
        GenerationEffect::RecordRollback {
            reason: RollbackReason::DeadlineExpired,
            ..
        }
    ));

    // 2. Host reboot changes boot_id_hash even if boottime_ns is small.
    let after_reboot = stamp(6, 5_000_000_000, 1_700_000_105);
    let reboot_decision = GenerationMachine::step(
        &awaiting,
        GenerationInput::ConfirmHealth {
            healthy: true,
            now: after_reboot,
        },
    );
    assert_eq!(
        reboot_decision.state,
        GenerationState::RolledBack {
            active: prev,
            active_generation: Some(10),
            failed_target: next,
            reason: RollbackReason::RebootBeforeConfirmation,
        }
    );
}
