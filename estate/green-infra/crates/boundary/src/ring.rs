/// Fixed-capacity bounded ring buffer with zero heap allocation.
#[derive(Clone, Debug)]
pub struct RingBuf<T: Copy, const N: usize> {
    slots: [Option<T>; N],
    head: usize,
    len: usize,
}

impl<T: Copy, const N: usize> Default for RingBuf<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy, const N: usize> RingBuf<T, N> {
    pub const fn new() -> Self {
        Self {
            slots: [None; N],
            head: 0,
            len: 0,
        }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub const fn is_full(&self) -> bool {
        self.len == N
    }

    pub fn push(&mut self, value: T) -> bool {
        if self.len >= N || N == 0 {
            return false;
        }
        let tail = (self.head + self.len) % N;
        self.slots[tail] = Some(value);
        self.len += 1;
        true
    }

    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let val = self.slots[self.head].take();
        self.head = (self.head + 1) % N;
        self.len -= 1;
        val
    }

    pub fn peek(&self) -> Option<&T> {
        self.peek_at(0)
    }

    pub fn peek_at(&self, offset: usize) -> Option<&T> {
        if offset >= self.len {
            None
        } else {
            self.slots[(self.head + offset) % N].as_ref()
        }
    }

    pub fn clear(&mut self) {
        while self.pop().is_some() {}
    }
}

/// Bounded zero-allocation slice-writer abstraction shared across `boundary` and `core`.
pub struct SliceWriter<'a, T> {
    buf: &'a mut [T],
    written: &'a mut usize,
}

impl<'a, T> SliceWriter<'a, T> {
    pub fn new(buf: &'a mut [T], written: &'a mut usize) -> Self {
        Self { buf, written }
    }

    pub fn push(&mut self, item: T) -> bool {
        if *self.written >= self.buf.len() {
            return false;
        }
        self.buf[*self.written] = item;
        *self.written += 1;
        true
    }

    #[inline]
    pub fn written(&self) -> usize {
        *self.written
    }

    #[inline]
    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(*self.written)
    }

    #[inline]
    pub fn is_full(&self) -> bool {
        *self.written >= self.buf.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_and_slice_writer_enforce_bounds() {
        let mut ring: RingBuf<u32, 3> = RingBuf::new();
        assert!(ring.push(1));
        assert!(ring.push(2));
        assert!(ring.push(3));
        assert!(!ring.push(4));
        assert_eq!(ring.pop(), Some(1));
        assert!(ring.push(4));
        assert_eq!(ring.pop(), Some(2));
        assert_eq!(ring.pop(), Some(3));
        assert_eq!(ring.pop(), Some(4));
        assert!(ring.is_empty());

        let mut buf = [0u16; 2];
        let mut written = 0usize;
        let mut w = SliceWriter::new(&mut buf, &mut written);
        assert!(w.push(7));
        assert!(w.push(8));
        assert!(!w.push(9));
        assert_eq!(w.written(), 2);
        assert_eq!(w.remaining(), 0);
    }
}
