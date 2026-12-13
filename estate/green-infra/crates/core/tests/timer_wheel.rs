use boundary::SliceWriter;
use green_core::aspects::TimerTag;
use green_core::timer_wheel::TimerWheel;

#[test]
fn three_level_wheel_fires_1ms_64ms_and_4s_timers_with_cancel() {
    let mut wheel = TimerWheel::new(0);
    let _h_1ms = wheel
        .schedule(1_000_000, TimerTag::Keepalive { peer_id: 1 })
        .unwrap();
    let h_cancel = wheel
        .schedule(20_000_000, TimerTag::Keepalive { peer_id: 2 })
        .unwrap();
    let _h_64ms = wheel
        .schedule(70_000_000, TimerTag::Keepalive { peer_id: 3 })
        .unwrap();
    let _h_4s = wheel
        .schedule(4_200_000_000, TimerTag::Rekey { peer_id: 4 })
        .unwrap();

    assert!(wheel.cancel(h_cancel));
    assert!(!wheel.cancel(h_cancel));
    assert_eq!(wheel.next_wakeup_ns(), Some(1_000_000));

    let mut fired = [TimerTag::QuicIdle { conn_slot: 0 }; 8];
    let mut written = 0usize;

    {
        let mut w = SliceWriter::new(&mut fired, &mut written);
        wheel.advance(1_000_000, &mut w);
    }
    assert_eq!(written, 1);
    assert_eq!(fired[0], TimerTag::Keepalive { peer_id: 1 });
    assert_eq!(wheel.next_wakeup_ns(), Some(70_000_000));

    {
        let mut w = SliceWriter::new(&mut fired, &mut written);
        wheel.advance(75_000_000, &mut w);
    }
    assert_eq!(written, 2);
    assert_eq!(fired[1], TimerTag::Keepalive { peer_id: 3 });
    assert_eq!(wheel.next_wakeup_ns(), Some(4_200_000_000));

    {
        let mut w = SliceWriter::new(&mut fired, &mut written);
        wheel.advance(4_200_000_000, &mut w);
    }
    assert_eq!(written, 3);
    assert_eq!(fired[2], TimerTag::Rekey { peer_id: 4 });
    assert_eq!(wheel.next_wakeup_ns(), None);
}

#[test]
fn overflow_drain_preserves_remaining_expired_timers_and_bitmask_wakeup() {
    let mut wheel = TimerWheel::new(0);
    for peer_id in 1..=6u32 {
        let tag = if peer_id % 2 == 0 {
            TimerTag::Rekey { peer_id }
        } else {
            TimerTag::Keepalive { peer_id }
        };
        wheel.schedule(2_000_000, tag).unwrap();
    }
    let h_early = wheel
        .schedule(1_000_000, TimerTag::Keepalive { peer_id: 99 })
        .unwrap();
    assert_eq!(wheel.next_wakeup_ns(), Some(1_000_000));
    assert!(wheel.cancel(h_early));
    assert_eq!(wheel.next_wakeup_ns(), Some(2_000_000));

    let mut collected = Vec::new();
    for _ in 0..3 {
        let mut small = [TimerTag::QuicIdle { conn_slot: 0 }; 2];
        let mut count = 0usize;
        {
            let mut w = SliceWriter::new(&mut small, &mut count);
            wheel.advance(2_000_000, &mut w);
        }
        assert_eq!(
            count, 2,
            "each pass must drain exactly 2 without losing overflow"
        );
        collected.extend_from_slice(&small[..count]);
    }

    assert_eq!(
        collected.len(),
        6,
        "all 6 expired timers must fire across overflow passes"
    );
    assert_eq!(wheel.next_wakeup_ns(), None);
    for peer_id in 1..=6u32 {
        let expected = if peer_id % 2 == 0 {
            TimerTag::Rekey { peer_id }
        } else {
            TimerTag::Keepalive { peer_id }
        };
        assert!(collected.contains(&expected), "missing timer {expected:?}");
    }
}
