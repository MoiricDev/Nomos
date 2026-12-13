use boundary::{BufHandle, BufPool, CipherTask, EcnCodepoint, SINGLE_SLOT_SIZE, SliceWriter};
use quinn_udp::{BATCH_SIZE, RecvMeta, Transmit, UdpSockRef, UdpSocketState};
use std::io::{self, IoSliceMut};
use std::net::SocketAddr;
use tokio::net::UdpSocket;

#[inline]
pub fn to_udp_ecn(ecn: EcnCodepoint) -> Option<quinn_udp::EcnCodepoint> {
    match ecn {
        EcnCodepoint::NotEct => None,
        EcnCodepoint::Ect0 => Some(quinn_udp::EcnCodepoint::Ect0),
        EcnCodepoint::Ect1 => Some(quinn_udp::EcnCodepoint::Ect1),
        EcnCodepoint::Ce => Some(quinn_udp::EcnCodepoint::Ce),
    }
}

#[inline]
pub fn from_udp_ecn(ecn: Option<quinn_udp::EcnCodepoint>) -> EcnCodepoint {
    match ecn {
        None => EcnCodepoint::NotEct,
        Some(quinn_udp::EcnCodepoint::Ect0) => EcnCodepoint::Ect0,
        Some(quinn_udp::EcnCodepoint::Ect1) => EcnCodepoint::Ect1,
        Some(quinn_udp::EcnCodepoint::Ce) => EcnCodepoint::Ce,
    }
}

/// Async UDP socket wrapper leveraging `quinn-udp` GRO/GSO, ECN, and `BufPool` recycling.
pub struct UdpIo {
    pub socket: UdpSocket,
    state: UdpSocketState,
    rx_staging: Vec<[u8; SINGLE_SLOT_SIZE * 4]>,
}

impl UdpIo {
    pub async fn bind(addr: SocketAddr) -> io::Result<Self> {
        let socket = UdpSocket::bind(addr).await?;
        let state = UdpSocketState::new(UdpSockRef::from(&socket))?;
        Ok(Self {
            socket,
            state,
            rx_staging: vec![[0u8; SINGLE_SLOT_SIZE * 4]; BATCH_SIZE],
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    pub fn max_gso_segments(&self) -> usize {
        self.state.max_gso_segments()
    }

    /// Receives GRO UDP datagrams and copies each segment into a single `BufPool` handle.
    pub fn try_recv_batch(
        &mut self,
        pool: &mut BufPool,
        out_raw: &mut [(BufHandle, u16, EcnCodepoint)],
    ) -> io::Result<usize> {
        let mut metas = [RecvMeta::default(); BATCH_SIZE];
        let mut iovs: Vec<IoSliceMut<'_>> = self
            .rx_staging
            .iter_mut()
            .map(|buf| IoSliceMut::new(buf))
            .collect();

        let count = match self.socket.try_io(tokio::io::Interest::READABLE, || {
            self.state
                .recv(UdpSockRef::from(&self.socket), &mut iovs, &mut metas)
        }) {
            Ok(n) => n,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Ok(0),
            Err(err) => return Err(err),
        };

        let mut written = 0usize;
        let mut writer = SliceWriter::new(out_raw, &mut written);
        for (i, meta) in metas[..count].iter().enumerate() {
            let ecn = from_udp_ecn(meta.ecn);
            let stride = if meta.stride == 0 {
                meta.len
            } else {
                meta.stride
            };
            let mut offset = 0usize;
            while offset < meta.len {
                let seg_len = (meta.len - offset).min(stride);
                if seg_len > SINGLE_SLOT_SIZE {
                    offset += seg_len;
                    continue;
                }
                let Some(handle) = pool.alloc_single() else {
                    break;
                };
                pool.slice_mut(handle)[..seg_len]
                    .copy_from_slice(&self.rx_staging[i][offset..offset + seg_len]);
                if !writer.push((handle, seg_len as u16, ecn)) {
                    pool.free(handle);
                    break;
                }
                offset += seg_len;
            }
        }
        Ok(written)
    }

    /// Transmits encrypted GSO/single packets with ECN bits and recycles `BufHandle`s.
    pub fn send_batch(&self, tasks: &[CipherTask], pool: &mut BufPool) -> io::Result<usize> {
        let mut sent = 0usize;
        for task in tasks {
            let total = task.total_len as usize;
            let transmit = Transmit {
                destination: task.peer_addr,
                ecn: to_udp_ecn(task.ecn),
                contents: &pool.slice(task.handle)[..total],
                segment_size: (task.gso_size > 0).then_some(task.gso_size as usize),
                src_ip: None,
            };
            let res = self.socket.try_io(tokio::io::Interest::WRITABLE, || {
                self.state
                    .try_send(UdpSockRef::from(&self.socket), &transmit)
            });
            pool.free(task.handle);
            match res {
                Ok(()) => sent += 1,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => continue,
                Err(err) => return Err(err),
            }
        }
        Ok(sent)
    }
}
