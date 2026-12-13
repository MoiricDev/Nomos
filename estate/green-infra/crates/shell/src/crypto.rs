use crate::key_store::{KeyStore, KeyTable};
use boundary::{
    BufHandle, BufPool, CipherTask, DecryptedRx, EcnCodepoint, INNER_IP_UDP_LEN, MAX_BATCH_SPLIT,
    POLY1305_TAG_LEN, SliceWriter, WG_HEADER_LEN,
};
use rayon::prelude::*;
use ring::aead::{Aad, LessSafeKey, Nonce};

/// Adaptive work-item threshold: inline on I/O thread when `< 48`, `rayon` when `>= 48`
/// (and total payload bytes `>= PARALLEL_CRYPTO_MIN_BYTES`).
///
/// Empirically tuned on 6C/12T AVX2 (`ring` ChaCha20-Poly1305 ~1.4 GiB/s single-core):
/// - 8..32 segments (11..43 KiB) regress under Rayon when worker threads wake from idle
///   (0.29x–0.60x bursty; 0.47x–0.82x even hot at 8–12 segs).
/// - Batches with `>= 48` segments and `>= 48 KiB` (e.g. full 48x1360B GSO or 48–64 pkt RX)
///   reach parity on cold wakeup and 1.95x–2.34x speedup on sustained bursts.
pub const PARALLEL_CRYPTO_THRESHOLD: usize = 48;

/// Minimum total batch bytes required before offloading crypto to `rayon`, preventing
/// small-packet batches (e.g. 48–64 tiny control/ACK packets) from paying thread wakeup cost.
pub const PARALLEL_CRYPTO_MIN_BYTES: usize = 48 * 1024;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CryptoDispatchMode {
    Inline,
    Rayon,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CryptoBatchStats {
    pub segments_encrypted: usize,
    pub mode: Option<CryptoDispatchMode>,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DecryptBatchStats {
    pub packets_accepted: usize,
    pub packets_dropped: usize,
    pub mode: Option<CryptoDispatchMode>,
}

#[inline]
pub fn dispatch_mode(work_items: usize) -> CryptoDispatchMode {
    if work_items < PARALLEL_CRYPTO_THRESHOLD {
        CryptoDispatchMode::Inline
    } else {
        CryptoDispatchMode::Rayon
    }
}

#[inline]
pub fn dispatch_mode_for_batch(work_items: usize, total_bytes: usize) -> CryptoDispatchMode {
    if work_items >= PARALLEL_CRYPTO_THRESHOLD && total_bytes >= PARALLEL_CRYPTO_MIN_BYTES {
        CryptoDispatchMode::Rayon
    } else {
        CryptoDispatchMode::Inline
    }
}

#[inline]
fn wg_nonce(nonce: u64) -> Nonce {
    let mut raw = [0u8; 12];
    raw[4..12].copy_from_slice(&nonce.to_le_bytes());
    Nonce::assume_unique_for_key(raw)
}

fn seal_segment_in_place(seg: &mut [u8], key: &LessSafeKey, nonce: u64) -> bool {
    if seg.len() < WG_HEADER_LEN + INNER_IP_UDP_LEN + POLY1305_TAG_LEN {
        return false;
    }
    let (aad, body_and_tag) = seg.split_at_mut(WG_HEADER_LEN);
    let body_len = body_and_tag.len() - POLY1305_TAG_LEN;
    let (plaintext, tag_slot) = body_and_tag.split_at_mut(body_len);
    match key.seal_in_place_separate_tag(wg_nonce(nonce), Aad::from(&*aad), plaintext) {
        Ok(tag) => {
            tag_slot.copy_from_slice(tag.as_ref());
            true
        }
        Err(_) => false,
    }
}

fn open_packet_in_place(
    pkt: &mut [u8],
    len: usize,
    ecn: EcnCodepoint,
    handle: BufHandle,
    table: &KeyTable,
) -> Option<DecryptedRx> {
    if len < WG_HEADER_LEN + INNER_IP_UDP_LEN + POLY1305_TAG_LEN || len > pkt.len() {
        return None;
    }
    let receiver_index = u32::from_le_bytes([pkt[0], pkt[1], pkt[2], pkt[3]]);
    let nonce = u64::from_le_bytes(pkt[8..16].try_into().ok()?);
    let entry = table.get(&receiver_index)?;

    let (aad, ciphertext_and_tag) = pkt[..len].split_at_mut(WG_HEADER_LEN);
    entry
        .key
        .open_in_place(wg_nonce(nonce), Aad::from(&*aad), ciphertext_and_tag)
        .ok()?;

    Some(DecryptedRx {
        handle,
        payload_len: (len - WG_HEADER_LEN - POLY1305_TAG_LEN) as u16,
        peer_id: entry.peer_id,
        nonce,
        ecn,
    })
}

/// Encrypts outbound GSO super-buffers and single-packet batches in-place, switching
/// adaptively between cache-hot inline and `rayon` (`>= 48` items and `>= 48 KiB`).
pub fn encrypt_tx_batch(
    tasks: &[CipherTask],
    pool: &mut BufPool,
    keys: &KeyStore,
) -> CryptoBatchStats {
    let table = keys.load();
    let mut stats = CryptoBatchStats::default();
    let mut single_tasks = [usize::MAX; MAX_BATCH_SPLIT];
    let mut single_len = 0usize;

    for (task_idx, task) in tasks.iter().enumerate() {
        if task.gso_size > 0 {
            let Some(entry) = table.get(&task.key_id) else {
                continue;
            };
            let stride = task.gso_size as usize;
            let total = task.total_len as usize;
            let segs = total / stride;
            let mode = dispatch_mode_for_batch(segs, total);
            stats.mode = Some(mode);
            let buf = &mut pool.slice_mut(task.handle)[..total];

            match mode {
                CryptoDispatchMode::Inline => {
                    for (i, seg) in buf.chunks_mut(stride).enumerate() {
                        if seal_segment_in_place(seg, &entry.key, task.start_nonce + i as u64) {
                            stats.segments_encrypted += 1;
                        }
                    }
                }
                CryptoDispatchMode::Rayon => {
                    let ok = buf
                        .par_chunks_mut(stride)
                        .enumerate()
                        .map(|(i, seg)| {
                            usize::from(seal_segment_in_place(
                                seg,
                                &entry.key,
                                task.start_nonce + i as u64,
                            ))
                        })
                        .sum::<usize>();
                    stats.segments_encrypted += ok;
                }
            }
        } else {
            single_tasks[single_len] = task_idx;
            single_len += 1;
            if single_len == MAX_BATCH_SPLIT {
                flush_single_encrypt_chunk(
                    tasks,
                    &single_tasks[..single_len],
                    pool,
                    &table,
                    &mut stats,
                );
                single_len = 0;
            }
        }
    }

    if single_len > 0 {
        flush_single_encrypt_chunk(tasks, &single_tasks[..single_len], pool, &table, &mut stats);
    }
    stats
}

fn flush_single_encrypt_chunk(
    tasks: &[CipherTask],
    indices: &[usize],
    pool: &mut BufPool,
    table: &KeyTable,
    stats: &mut CryptoBatchStats,
) {
    let mut handles = [BufHandle(0); MAX_BATCH_SPLIT];
    let mut total_bytes = 0usize;
    for (i, &task_idx) in indices.iter().enumerate() {
        handles[i] = tasks[task_idx].handle;
        total_bytes = total_bytes.saturating_add(tasks[task_idx].total_len as usize);
    }
    let mut slices: [Option<&mut [u8]>; MAX_BATCH_SPLIT] = [const { None }; MAX_BATCH_SPLIT];
    if pool
        .split_single_batch_mut(&handles[..indices.len()], &mut slices)
        .is_err()
    {
        return;
    }

    let mode = dispatch_mode_for_batch(indices.len(), total_bytes);
    stats.mode = Some(mode);

    match mode {
        CryptoDispatchMode::Inline => {
            for (i, &task_idx) in indices.iter().enumerate() {
                let task = &tasks[task_idx];
                if let (Some(slice), Some(entry)) =
                    (slices[i].as_deref_mut(), table.get(&task.key_id))
                    && seal_segment_in_place(
                        &mut slice[..task.total_len as usize],
                        &entry.key,
                        task.start_nonce,
                    )
                {
                    stats.segments_encrypted += 1;
                }
            }
        }
        CryptoDispatchMode::Rayon => {
            let ok: usize = slices[..indices.len()]
                .par_iter_mut()
                .enumerate()
                .map(|(i, slot)| {
                    let task = &tasks[indices[i]];
                    match (slot.as_deref_mut(), table.get(&task.key_id)) {
                        (Some(slice), Some(entry)) => usize::from(seal_segment_in_place(
                            &mut slice[..task.total_len as usize],
                            &entry.key,
                            task.start_nonce,
                        )),
                        _ => 0,
                    }
                })
                .sum();
            stats.segments_encrypted += ok;
        }
    }
}

/// Edge-decrypts and Poly1305-verifies inbound packets BEFORE `CoreEngine::poll`.
/// Tampered or unknown-key packets are dropped and their `BufHandle`s recycled immediately.
pub fn decrypt_rx_batch(
    raw_packets: &[(BufHandle, u16, EcnCodepoint)],
    pool: &mut BufPool,
    keys: &KeyStore,
    out: &mut [DecryptedRx],
) -> DecryptBatchStats {
    let table = keys.load();
    let mut stats = DecryptBatchStats::default();
    let mut written = 0usize;

    for chunk in raw_packets.chunks(MAX_BATCH_SPLIT) {
        let mut handles = [BufHandle(0); MAX_BATCH_SPLIT];
        let mut total_bytes = 0usize;
        for (i, &(h, len, _)) in chunk.iter().enumerate() {
            handles[i] = h;
            total_bytes = total_bytes.saturating_add(len as usize);
        }
        let mut slices: [Option<&mut [u8]>; MAX_BATCH_SPLIT] = [const { None }; MAX_BATCH_SPLIT];
        if pool
            .split_single_batch_mut(&handles[..chunk.len()], &mut slices)
            .is_err()
        {
            for &(h, _, _) in chunk {
                pool.free(h);
                stats.packets_dropped += 1;
            }
            continue;
        }

        let mode = dispatch_mode_for_batch(chunk.len(), total_bytes);
        stats.mode = Some(mode);
        let mut results: [Option<DecryptedRx>; MAX_BATCH_SPLIT] = [None; MAX_BATCH_SPLIT];

        match mode {
            CryptoDispatchMode::Inline => {
                for (i, &(handle, len, ecn)) in chunk.iter().enumerate() {
                    if let Some(pkt) = slices[i].as_deref_mut() {
                        results[i] = open_packet_in_place(pkt, len as usize, ecn, handle, &table);
                    }
                }
            }
            CryptoDispatchMode::Rayon => {
                slices[..chunk.len()]
                    .par_iter_mut()
                    .zip(results[..chunk.len()].par_iter_mut())
                    .enumerate()
                    .for_each(|(i, (slot, res))| {
                        let (handle, len, ecn) = chunk[i];
                        if let Some(pkt) = slot.as_deref_mut() {
                            *res = open_packet_in_place(pkt, len as usize, ecn, handle, &table);
                        }
                    });
            }
        }

        let mut writer = SliceWriter::new(out, &mut written);
        for (i, &(handle, _, _)) in chunk.iter().enumerate() {
            match results[i] {
                Some(rx) if writer.push(rx) => stats.packets_accepted += 1,
                _ => {
                    pool.free(handle);
                    stats.packets_dropped += 1;
                }
            }
        }
    }

    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_gating_keeps_small_and_medium_batches_inline() {
        assert_eq!(dispatch_mode(8), CryptoDispatchMode::Inline);
        assert_eq!(dispatch_mode(32), CryptoDispatchMode::Inline);
        assert_eq!(
            dispatch_mode(PARALLEL_CRYPTO_THRESHOLD - 1),
            CryptoDispatchMode::Inline
        );
        assert_eq!(
            dispatch_mode(PARALLEL_CRYPTO_THRESHOLD),
            CryptoDispatchMode::Rayon
        );

        // 48 small packets (< 48 KiB total) stay inline; >= 48 packets & >= 48 KiB use Rayon.
        assert_eq!(
            dispatch_mode_for_batch(PARALLEL_CRYPTO_THRESHOLD, 48 * 256),
            CryptoDispatchMode::Inline
        );
        assert_eq!(
            dispatch_mode_for_batch(32, 32 * 1360),
            CryptoDispatchMode::Inline
        );
        assert_eq!(
            dispatch_mode_for_batch(PARALLEL_CRYPTO_THRESHOLD, 48 * 1360),
            CryptoDispatchMode::Rayon
        );
        assert_eq!(
            dispatch_mode_for_batch(64, 64 * 1024),
            CryptoDispatchMode::Rayon
        );
    }
}
