use sha2::{Digest, Sha256};

const DOMAIN: &[u8] = b"violet/X-16/v1.1/random\0";

/// Each purpose has its own stream. Draw n hashes DOMAIN, the public seed, a
/// NUL, the UTF-8 purpose, a NUL, and n as a little-endian u64, starting at zero.
pub struct Stream {
    prefix: Sha256,
    counter: u64,
}

impl Stream {
    pub fn for_purpose(key: &[u8], purpose: &str) -> Self {
        let mut prefix = Sha256::new();
        prefix.update(DOMAIN);
        prefix.update(key);
        prefix.update([0]);
        prefix.update(purpose.as_bytes());
        prefix.update([0]);
        Self { prefix, counter: 0 }
    }

    fn draw(&mut self) -> [u8; 32] {
        let mut hash = self.prefix.clone();
        hash.update(self.counter.to_le_bytes());
        self.counter = self
            .counter
            .checked_add(1)
            .expect("random stream exhausted");
        hash.finalize().into()
    }

    /// Use the first eight bytes as a little-endian integer. Reject the
    /// incomplete residue block so every index has exactly equal probability.
    pub fn index(&mut self, length: usize) -> usize {
        let length = u64::try_from(length).unwrap();
        assert!(length > 0);
        let threshold = length.wrapping_neg() % length;
        loop {
            let draw = u64::from_le_bytes(self.draw()[..8].try_into().unwrap());
            if draw >= threshold {
                return (draw % length) as usize;
            }
        }
    }

    pub fn identifier_bytes(&mut self) -> [u8; 16] {
        self.draw()[..16].try_into().unwrap()
    }

    pub fn shuffle<T>(&mut self, values: &mut [T]) {
        for end in (1..values.len()).rev() {
            values.swap(end, self.index(end + 1));
        }
    }

    pub fn sample(&mut self, length: usize, count: usize) -> Vec<usize> {
        assert!(count <= length);
        let mut pool: Vec<_> = (0..length).collect();
        (0..count)
            .map(|_| {
                let index = self.index(pool.len());
                pool.swap_remove(index)
            })
            .collect()
    }
}
