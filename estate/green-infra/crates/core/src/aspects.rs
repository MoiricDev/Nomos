use boundary::CipherTask;

/// Reason an inbound decrypted packet was rejected inside `CoreEngine::poll`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DropReason {
    ReplayRejected,
    InvalidInnerHeader,
    QuicRejected,
}

/// Timer category handled by the 3-level wheel.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TimerTag {
    Rekey { peer_id: u32 },
    Keepalive { peer_id: u32 },
    QuicIdle { conn_slot: u16 },
}

/// Shared zero-cost AOP hook trait for cross-cutting metrics, tracing, and verification.
pub trait PollAspect {
    fn on_poll_start(&mut self, _now_ns: u64, _rx_count: usize) {}
    fn on_rx_accepted(&mut self, _peer_id: u32, _nonce: u64, _payload_len: u16) {}
    fn on_rx_dropped(&mut self, _peer_id: u32, _reason: DropReason) {}
    fn on_tx_emitted(&mut self, _task: &CipherTask) {}
    fn on_timer_fired(&mut self, _tag: TimerTag, _now_ns: u64) {}
    fn on_rekey(&mut self, _peer_id: u32, _receiver_index: u32) {}
}

/// Zero-sized no-op aspect for minimal production overhead.
#[derive(Copy, Clone, Debug, Default)]
pub struct NoopAspect;

impl PollAspect for NoopAspect {}

/// Allocation-free inline counter aspect for telemetry and testing.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MetricsAspect {
    pub polls: u64,
    pub rx_accepted: u64,
    pub rx_dropped: u64,
    pub tx_emitted: u64,
    pub tx_gso_batches: u64,
    pub timers_fired: u64,
    pub rekeys: u64,
}

impl PollAspect for MetricsAspect {
    fn on_poll_start(&mut self, _now_ns: u64, _rx_count: usize) {
        self.polls += 1;
    }

    fn on_rx_accepted(&mut self, _peer_id: u32, _nonce: u64, _payload_len: u16) {
        self.rx_accepted += 1;
    }

    fn on_rx_dropped(&mut self, _peer_id: u32, _reason: DropReason) {
        self.rx_dropped += 1;
    }

    fn on_tx_emitted(&mut self, task: &CipherTask) {
        self.tx_emitted += 1;
        if task.gso_size > 0 {
            self.tx_gso_batches += 1;
        }
    }

    fn on_timer_fired(&mut self, _tag: TimerTag, _now_ns: u64) {
        self.timers_fired += 1;
    }

    fn on_rekey(&mut self, _peer_id: u32, _receiver_index: u32) {
        self.rekeys += 1;
    }
}

/// Static AOP composition combinator chaining two aspects with zero allocation.
#[derive(Copy, Clone, Debug, Default)]
pub struct ChainAspect<A, B> {
    pub first: A,
    pub second: B,
}

impl<A: PollAspect, B: PollAspect> PollAspect for ChainAspect<A, B> {
    fn on_poll_start(&mut self, now_ns: u64, rx_count: usize) {
        self.first.on_poll_start(now_ns, rx_count);
        self.second.on_poll_start(now_ns, rx_count);
    }

    fn on_rx_accepted(&mut self, peer_id: u32, nonce: u64, payload_len: u16) {
        self.first.on_rx_accepted(peer_id, nonce, payload_len);
        self.second.on_rx_accepted(peer_id, nonce, payload_len);
    }

    fn on_rx_dropped(&mut self, peer_id: u32, reason: DropReason) {
        self.first.on_rx_dropped(peer_id, reason);
        self.second.on_rx_dropped(peer_id, reason);
    }

    fn on_tx_emitted(&mut self, task: &CipherTask) {
        self.first.on_tx_emitted(task);
        self.second.on_tx_emitted(task);
    }

    fn on_timer_fired(&mut self, tag: TimerTag, now_ns: u64) {
        self.first.on_timer_fired(tag, now_ns);
        self.second.on_timer_fired(tag, now_ns);
    }

    fn on_rekey(&mut self, peer_id: u32, receiver_index: u32) {
        self.first.on_rekey(peer_id, receiver_index);
        self.second.on_rekey(peer_id, receiver_index);
    }
}
