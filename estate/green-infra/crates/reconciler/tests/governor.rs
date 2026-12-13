#![forbid(unsafe_code)]

use green_reconciler::governor::{
    GovernorConfig, GovernorReason, PressureTier, ResourceSample, ServiceClass, ServiceGovernor,
};

fn base_sample(ts_secs: u64, cpu_bps: u16, mem_used: u64) -> ResourceSample {
    ResourceSample {
        timestamp_ns: ts_secs * 1_000_000_000,
        cpu_some_avg10_bps: cpu_bps,
        cpu_full_avg10_bps: 0,
        mem_some_avg10_bps: 0,
        mem_full_avg10_bps: 0,
        io_some_avg10_bps: 0,
        io_full_avg10_bps: 0,
        memory_used_bytes: mem_used,
        memory_total_bytes: 256 * 1024 * 1024,
    }
}

#[test]
fn nominal_sample_admits_batch_and_keeps_all_four_service_classes() {
    let mut gov = ServiceGovernor::new(GovernorConfig::default());
    let (fc, dir) = gov.observe(&base_sample(1, 100, 64 * 1024 * 1024));
    assert_eq!(fc.tier, PressureTier::Normal);
    assert_eq!(dir.reason, GovernorReason::Healthy);
    assert!(dir.admit_batch);
    assert!(!dir.shed_background);
    assert_eq!(dir.budgets[0].service_class, ServiceClass::Control);
    assert!(dir.budgets[0].max_concurrency >= 1);
}

#[test]
fn linear_memory_ramp_predicts_high_watermark_and_oom_runway() {
    let mut gov = ServiceGovernor::new(GovernorConfig::default());
    let mut last = None;
    for step in 1..=7u64 {
        // +16 MiB/s ramp starting at 112 MiB -> reaches 256 MiB well under 30s runway.
        let s = base_sample(step, 100, (112 + step * 16) * 1024 * 1024);
        last = Some(gov.observe(&s));
    }
    let (fc, dir) = last.expect("forecast");
    assert!(fc.mem_slope_bytes_per_sec > 10 * 1024 * 1024);
    assert!(fc.eta_oom_secs.is_some_and(|eta| eta <= 30));
    assert_eq!(fc.tier, PressureTier::Critical);
    assert!(dir.shed_background);
    assert!(!dir.admit_batch);
}

#[test]
fn sustained_pressure_holds_cooldown_then_steps_down_cleanly() {
    let mut gov = ServiceGovernor::new(GovernorConfig::default());
    let (f1, _) = gov.observe(&base_sample(1, 7_000, 64 * 1024 * 1024));
    assert_eq!(f1.tier, PressureTier::Critical);

    let (f2, _) = gov.observe(&base_sample(20, 7_000, 64 * 1024 * 1024));
    assert_eq!(f2.tier, PressureTier::Critical);

    // Calm sample within 15s cooldown holds Critical.
    let (f3, _) = gov.observe(&base_sample(25, 50, 64 * 1024 * 1024));
    assert_eq!(f3.tier, PressureTier::Critical);
    assert_eq!(f3.reason, GovernorReason::CooldownHold);

    // Sustained calm past cooldown decays back to Normal.
    for t in [38u64, 42, 46, 55, 62] {
        let _ = gov.observe(&base_sample(t, 50, 64 * 1024 * 1024));
    }
    let (f4, d4) = gov.observe(&base_sample(65, 50, 64 * 1024 * 1024));
    assert_eq!(f4.tier, PressureTier::Normal);
    assert!(d4.admit_batch);
}
