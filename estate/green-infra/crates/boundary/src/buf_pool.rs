use alloc::vec;
use alloc::vec::Vec;

/// Byte capacity of a single-packet slot in [`BufPool`].
pub const SINGLE_SLOT_SIZE: usize = 2048;
/// Byte capacity of a contiguous GSO super-buffer slot in [`BufPool`].
pub const GSO_SUPER_SIZE: usize = 65_536;
/// Maximum single-packet handles split simultaneously without heap allocation.
pub const MAX_BATCH_SPLIT: usize = 64;

const GSO_BIT: u32 = 0x8000_0000;

/// 64-byte cache-line aligned single-packet backing slot (`#![forbid(unsafe_code)]`).
#[repr(align(64))]
#[derive(Clone)]
struct AlignedSingleSlot([u8; SINGLE_SLOT_SIZE]);

/// 64-byte cache-line aligned GSO super-buffer backing slot (`#![forbid(unsafe_code)]`).
#[repr(align(64))]
#[derive(Clone)]
struct AlignedGsoSlot([u8; GSO_SUPER_SIZE]);

/// Opaque handle referencing a pre-allocated buffer slot inside [`BufPool`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct BufHandle(pub u32);

impl BufHandle {
    #[inline]
    pub const fn is_gso(self) -> bool {
        (self.0 & GSO_BIT) != 0
    }

    #[inline]
    const fn slot_index(self) -> usize {
        (self.0 & !GSO_BIT) as usize
    }
}

/// Pre-allocated 64B cache-line aligned buffer slab providing zero-allocation packet and GSO super-buffers.
pub struct BufPool {
    single_slab: Vec<AlignedSingleSlot>,
    single_free: Vec<u32>,
    single_in_use: Vec<bool>,
    gso_slab: Vec<AlignedGsoSlot>,
    gso_free: Vec<u32>,
    gso_in_use: Vec<bool>,
    in_use_count: usize,
}

impl BufPool {
    /// Allocates all packet and GSO super-buffers upfront; never grows on the hot path.
    pub fn new(single_count: usize, gso_count: usize) -> Self {
        let single_free = (0..single_count).rev().map(|i| i as u32).collect();
        let gso_free = (0..gso_count).rev().map(|i| (i as u32) | GSO_BIT).collect();
        Self {
            single_slab: vec![AlignedSingleSlot([0u8; SINGLE_SLOT_SIZE]); single_count],
            single_free,
            single_in_use: vec![false; single_count],
            gso_slab: vec![AlignedGsoSlot([0u8; GSO_SUPER_SIZE]); gso_count],
            gso_free,
            gso_in_use: vec![false; gso_count],
            in_use_count: 0,
        }
    }

    pub fn alloc_single(&mut self) -> Option<BufHandle> {
        let raw = self.single_free.pop()?;
        let idx = raw as usize;
        self.single_in_use[idx] = true;
        self.in_use_count += 1;
        Some(BufHandle(raw))
    }

    pub fn alloc_gso(&mut self) -> Option<BufHandle> {
        let raw = self.gso_free.pop()?;
        let handle = BufHandle(raw);
        let idx = handle.slot_index();
        self.gso_in_use[idx] = true;
        self.in_use_count += 1;
        Some(handle)
    }

    pub fn free(&mut self, handle: BufHandle) -> bool {
        let idx = handle.slot_index();
        if handle.is_gso() {
            if self.gso_in_use.get(idx).copied() != Some(true) {
                return false;
            }
            self.gso_in_use[idx] = false;
            self.gso_free.push(handle.0);
        } else {
            if self.single_in_use.get(idx).copied() != Some(true) {
                return false;
            }
            self.single_in_use[idx] = false;
            self.single_free.push(handle.0);
        }
        self.in_use_count = self.in_use_count.saturating_sub(1);
        true
    }

    #[inline]
    pub fn in_use_count(&self) -> usize {
        self.in_use_count
    }

    #[inline]
    pub fn capacity(&self, handle: BufHandle) -> usize {
        if handle.is_gso() {
            GSO_SUPER_SIZE
        } else {
            SINGLE_SLOT_SIZE
        }
    }

    pub fn slice(&self, handle: BufHandle) -> &[u8] {
        let idx = handle.slot_index();
        if handle.is_gso() {
            assert!(self.gso_in_use.get(idx).copied() == Some(true));
            &self.gso_slab[idx].0
        } else {
            assert!(self.single_in_use.get(idx).copied() == Some(true));
            &self.single_slab[idx].0
        }
    }

    pub fn slice_mut(&mut self, handle: BufHandle) -> &mut [u8] {
        let idx = handle.slot_index();
        if handle.is_gso() {
            assert!(self.gso_in_use.get(idx).copied() == Some(true));
            &mut self.gso_slab[idx].0
        } else {
            assert!(self.single_in_use.get(idx).copied() == Some(true));
            &mut self.single_slab[idx].0
        }
    }

    /// Yields disjoint mutable slices for up to [`MAX_BATCH_SPLIT`] distinct
    /// active single-packet handles with zero heap allocations and zero `unsafe`.
    pub fn split_single_batch_mut<'a>(
        &'a mut self,
        handles: &[BufHandle],
        out: &mut [Option<&'a mut [u8]>],
    ) -> Result<usize, SplitBatchError> {
        if handles.len() > MAX_BATCH_SPLIT || handles.len() > out.len() {
            return Err(SplitBatchError::BatchTooLarge);
        }
        for slot in out.iter_mut().take(handles.len()) {
            *slot = None;
        }
        if handles.is_empty() {
            return Ok(0);
        }

        let mut pairs = [(0usize, 0usize); MAX_BATCH_SPLIT];
        for (pos, &handle) in handles.iter().enumerate() {
            if handle.is_gso() {
                return Err(SplitBatchError::ExpectedSingleHandle(handle));
            }
            let slot_idx = handle.slot_index();
            if self.single_in_use.get(slot_idx).copied() != Some(true) {
                return Err(SplitBatchError::InactiveHandle(handle));
            }
            pairs[pos] = (slot_idx, pos);
        }

        let active = &mut pairs[..handles.len()];
        active.sort_unstable_by_key(|&(slot_idx, _)| slot_idx);
        for w in active.windows(2) {
            if w[0].0 == w[1].0 {
                return Err(SplitBatchError::DuplicateHandle(handles[w[0].1]));
            }
        }

        let mut rest = self.single_slab.as_mut_slice();
        let mut cursor = 0usize;
        for &(slot_idx, orig_pos) in active.iter() {
            let skip = slot_idx - cursor;
            let (_, after_skip) = rest.split_at_mut(skip);
            let (slot_slice, tail) = after_skip.split_at_mut(1);
            rest = tail;
            cursor = slot_idx + 1;
            out[orig_pos] = Some(&mut slot_slice[0].0);
        }

        Ok(handles.len())
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SplitBatchError {
    BatchTooLarge,
    ExpectedSingleHandle(BufHandle),
    InactiveHandle(BufHandle),
    DuplicateHandle(BufHandle),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_free_cache_line_alignment_and_disjoint_split_round_trip() {
        let mut pool = BufPool::new(8, 2);
        let h0 = pool.alloc_single().unwrap();
        let h1 = pool.alloc_single().unwrap();
        let h2 = pool.alloc_single().unwrap();
        let g0 = pool.alloc_gso().unwrap();
        assert_eq!(pool.in_use_count(), 4);
        assert!(g0.is_gso());
        assert_eq!(pool.capacity(g0), GSO_SUPER_SIZE);
        assert_eq!((pool.slice(h0).as_ptr() as usize) % 64, 0);
        assert_eq!((pool.slice(h1).as_ptr() as usize) % 64, 0);
        assert_eq!((pool.slice(g0).as_ptr() as usize) % 64, 0);

        let handles = [h2, h0, h1];
        let mut slices: [Option<&mut [u8]>; 4] = [None, None, None, None];
        let count = pool.split_single_batch_mut(&handles, &mut slices).unwrap();
        assert_eq!(count, 3);
        slices[0].as_mut().unwrap()[0] = 22;
        slices[1].as_mut().unwrap()[0] = 10;
        slices[2].as_mut().unwrap()[0] = 11;

        assert_eq!(pool.slice(h2)[0], 22);
        assert_eq!(pool.slice(h0)[0], 10);
        assert_eq!(pool.slice(h1)[0], 11);

        assert!(pool.free(h0));
        assert!(!pool.free(h0));
        assert!(pool.free(h1));
        assert!(pool.free(h2));
        assert!(pool.free(g0));
        assert_eq!(pool.in_use_count(), 0);
    }
}
