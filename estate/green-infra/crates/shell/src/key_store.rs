use arc_swap::{ArcSwap, Guard};
use boundary::KeyTableUpdate;
use ring::aead::{CHACHA20_POLY1305, LessSafeKey, UnboundKey};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct KeyEntry {
    pub peer_id: u32,
    pub key: Arc<LessSafeKey>,
}

pub type KeyTable = HashMap<u32, KeyEntry>;

/// Lock-free key table backed by `ArcSwap` for concurrent reader lookups and atomic rekeys.
#[derive(Default)]
pub struct KeyStore {
    inner: ArcSwap<KeyTable>,
}

impl KeyStore {
    pub fn new() -> Self {
        Self {
            inner: ArcSwap::from_pointee(HashMap::new()),
        }
    }

    pub fn load(&self) -> Guard<Arc<KeyTable>> {
        self.inner.load()
    }

    pub fn apply_updates(&self, updates: &[KeyTableUpdate]) {
        if updates.is_empty() {
            return;
        }
        let current = self.inner.load();
        let mut next: KeyTable = (**current).clone();
        for upd in updates {
            match *upd {
                KeyTableUpdate::Insert {
                    receiver_index,
                    peer_id,
                    key,
                } => {
                    if let Ok(unbound) = UnboundKey::new(&CHACHA20_POLY1305, &key) {
                        next.insert(
                            receiver_index,
                            KeyEntry {
                                peer_id,
                                key: Arc::new(LessSafeKey::new(unbound)),
                            },
                        );
                    }
                }
                KeyTableUpdate::Evict { receiver_index } => {
                    next.remove(&receiver_index);
                }
            }
        }
        self.inner.store(Arc::new(next));
    }
}
