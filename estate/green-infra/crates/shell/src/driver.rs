use crate::crypto::{decrypt_rx_batch, encrypt_tx_batch};
use crate::key_store::KeyStore;
use crate::udp_io::UdpIo;
use boundary::{
    BufHandle, BufPool, CipherTask, CoreOutput, DecryptedRx, EcnCodepoint, KeyTableUpdate,
};
use green_core::CoreEngine;
use green_core::aspects::PollAspect;
use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use tokio::time::{Instant as TokioInstant, sleep_until};
use tokio_util::sync::CancellationToken;

const MAX_IO_BATCH: usize = 64;

/// Single-threaded Tokio driver bridging [`UdpIo`] + [`KeyStore`] + [`CoreEngine`].
pub struct DataplaneDriver<A: PollAspect> {
    pub engine: CoreEngine<A>,
    pub pool: BufPool,
    pub keys: KeyStore,
    pub udp: UdpIo,
    boot_instant: TokioInstant,
    raw_scratch: Vec<(BufHandle, u16, EcnCodepoint)>,
    rx_scratch: Vec<DecryptedRx>,
    tx_scratch: Vec<CipherTask>,
    key_scratch: Vec<KeyTableUpdate>,
}

impl<A: PollAspect> DataplaneDriver<A> {
    pub fn new(engine: CoreEngine<A>, pool: BufPool, keys: KeyStore, udp: UdpIo) -> Self {
        let dummy_addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0);
        Self {
            engine,
            pool,
            keys,
            udp,
            boot_instant: TokioInstant::now(),
            raw_scratch: vec![(BufHandle(0), 0, EcnCodepoint::NotEct); MAX_IO_BATCH],
            rx_scratch: vec![
                DecryptedRx {
                    handle: BufHandle(0),
                    payload_len: 0,
                    peer_id: 0,
                    nonce: 0,
                    ecn: EcnCodepoint::NotEct,
                };
                MAX_IO_BATCH
            ],
            tx_scratch: vec![
                CipherTask {
                    handle: BufHandle(0),
                    total_len: 0,
                    gso_size: 0,
                    key_id: 0,
                    start_nonce: 0,
                    ecn: EcnCodepoint::NotEct,
                    peer_addr: dummy_addr,
                };
                MAX_IO_BATCH
            ],
            key_scratch: vec![KeyTableUpdate::Evict { receiver_index: 0 }; MAX_IO_BATCH],
        }
    }

    pub fn now_ns(&self) -> u64 {
        self.boot_instant
            .elapsed()
            .as_nanos()
            .min(u128::from(u64::MAX)) as u64
    }

    /// Executes one non-blocking dataplane tick; returns next scheduled wakeup in ns.
    pub fn tick_once(&mut self) -> io::Result<Option<u64>> {
        let raw_count = self
            .udp
            .try_recv_batch(&mut self.pool, &mut self.raw_scratch)?;
        let decrypt_stats = decrypt_rx_batch(
            &self.raw_scratch[..raw_count],
            &mut self.pool,
            &self.keys,
            &mut self.rx_scratch,
        );

        let now_ns = self.now_ns();
        let rx_slice = &self.rx_scratch[..decrypt_stats.packets_accepted];
        let mut out = CoreOutput::new(&mut self.tx_scratch, &mut self.key_scratch);
        self.engine.poll(now_ns, rx_slice, &mut self.pool, &mut out);

        for rx in rx_slice {
            self.pool.free(rx.handle);
        }

        self.keys.apply_updates(out.key_updates_slice());
        let tx_count = out.tx_written;
        let next_wakeup_ns = out.next_wakeup_ns;

        encrypt_tx_batch(&self.tx_scratch[..tx_count], &mut self.pool, &self.keys);
        self.udp
            .send_batch(&self.tx_scratch[..tx_count], &mut self.pool)?;

        Ok(next_wakeup_ns)
    }

    pub async fn run_until(mut self, shutdown: CancellationToken) -> io::Result<()> {
        loop {
            let next_wakeup_ns = self.tick_once()?;
            match next_wakeup_ns {
                Some(due_ns) => {
                    let deadline = self.boot_instant + Duration::from_nanos(due_ns);
                    tokio::select! {
                        _ = shutdown.cancelled() => break,
                        _ = self.udp.socket.readable() => {}
                        _ = sleep_until(deadline) => {}
                    }
                }
                None => {
                    tokio::select! {
                        _ = shutdown.cancelled() => break,
                        _ = self.udp.socket.readable() => {}
                    }
                }
            }
        }
        Ok(())
    }
}
