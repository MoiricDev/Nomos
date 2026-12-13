use green_reconciler::engine::MonoTime;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LeaseError {
    #[error("invalid or unknown lease token")]
    InvalidToken,

    #[error("lease {0} has expired")]
    Expired(String),

    #[error("lease {0} has been revoked")]
    Revoked(String),

    #[error("lease {lease_id} token budget exceeded ({used}/{limit})")]
    BudgetExceeded {
        lease_id: String,
        used: u64,
        limit: u64,
    },

    #[error("lease storage error: {0}")]
    Storage(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintedLease {
    pub lease_id: String,
    pub task_id: String,
    /// Returned once to the authorized caller; only its BLAKE3 hash is persisted.
    pub bearer_token: String,
    pub max_tokens: u64,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseRecord {
    pub lease_id: String,
    pub task_id: String,
    pub max_tokens: u64,
    pub used_tokens: u64,
    pub expires_at_ms: u64,
    pub revoked: bool,
}

/// Pure lease validation logic (Sans-I/O) shared by tests and SQLite store.
pub fn validate_lease_usage(
    rec: &LeaseRecord,
    requested_tokens: u64,
    now: MonoTime,
) -> Result<u64, LeaseError> {
    if rec.revoked {
        return Err(LeaseError::Revoked(rec.lease_id.clone()));
    }
    if now.0 >= rec.expires_at_ms {
        return Err(LeaseError::Expired(rec.lease_id.clone()));
    }
    let next_used = rec.used_tokens.saturating_add(requested_tokens);
    if next_used > rec.max_tokens {
        return Err(LeaseError::BudgetExceeded {
            lease_id: rec.lease_id.clone(),
            used: next_used,
            limit: rec.max_tokens,
        });
    }
    Ok(next_used)
}

struct LeaseInner {
    conn: Connection,
    next_seq: u64,
}

/// Persistent SQLite WAL Task Lease database storing only BLAKE3 hashes of bearer tokens.
/// All synchronous `rusqlite` calls run on `tokio::task::spawn_blocking`.
#[derive(Clone)]
pub struct LeaseStore {
    inner: Arc<Mutex<LeaseInner>>,
}

impl LeaseStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, LeaseError> {
        if let Some(parent) = path.as_ref().parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| LeaseError::Storage(e.to_string()))?;
        }
        let conn = Connection::open(path).map_err(|e| LeaseError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, LeaseError> {
        let conn = Connection::open_in_memory().map_err(|e| LeaseError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, LeaseError> {
        conn.execute_batch(
            "PRAGMA page_size = 16384;
             PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS task_leases (
                 lease_id TEXT PRIMARY KEY,
                 task_id TEXT NOT NULL,
                 token_hash BLOB UNIQUE NOT NULL,
                 max_tokens INTEGER NOT NULL,
                 used_tokens INTEGER NOT NULL,
                 expires_at_ms INTEGER NOT NULL,
                 revoked INTEGER NOT NULL DEFAULT 0
             );",
        )
        .map_err(|e| LeaseError::Storage(e.to_string()))?;
        Ok(Self {
            inner: Arc::new(Mutex::new(LeaseInner { conn, next_seq: 1 })),
        })
    }

    async fn run_blocking<T, F>(&self, op: F) -> Result<T, LeaseError>
    where
        T: Send + 'static,
        F: FnOnce(&mut LeaseInner) -> Result<T, LeaseError> + Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let mut guard = inner
                .lock()
                .map_err(|_| LeaseError::Storage("lease sqlite mutex poisoned".into()))?;
            op(&mut guard)
        })
        .await
        .map_err(|e| LeaseError::Storage(format!("lease blocking task join: {e}")))?
    }

    pub async fn mint(
        &self,
        task_id: &str,
        max_tokens: u64,
        ttl_ms: u64,
        now: MonoTime,
        entropy: [u8; 16],
    ) -> Result<MintedLease, LeaseError> {
        let task_id = task_id.to_owned();
        self.run_blocking(move |st| {
            let seq = st.next_seq;
            st.next_seq = st.next_seq.saturating_add(1);
            let lease_id = format!("lease-{seq:06}");

            let mut token_hasher = blake3::Hasher::new();
            token_hasher.update(b"green-infra.lease.v1");
            token_hasher.update(lease_id.as_bytes());
            token_hasher.update(task_id.as_bytes());
            token_hasher.update(&entropy);
            let bearer_token = format!("gi_{}", token_hasher.finalize().to_hex());
            let stored_hash = *blake3::hash(bearer_token.as_bytes()).as_bytes();
            let expires_at_ms = now.add_ms(ttl_ms).0;

            st.conn
                .execute(
                    "INSERT INTO task_leases
                     (lease_id, task_id, token_hash, max_tokens, used_tokens, expires_at_ms, revoked)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5, 0)",
                    params![
                        lease_id,
                        task_id,
                        stored_hash.as_slice(),
                        max_tokens as i64,
                        expires_at_ms as i64
                    ],
                )
                .map_err(|e| LeaseError::Storage(e.to_string()))?;

            Ok(MintedLease {
                lease_id,
                task_id,
                bearer_token,
                max_tokens,
                expires_at_ms,
            })
        })
        .await
    }

    pub async fn authorize_and_debit(
        &self,
        bearer_token: &str,
        requested_tokens: u64,
        now: MonoTime,
    ) -> Result<LeaseRecord, LeaseError> {
        let hash = *blake3::hash(bearer_token.as_bytes()).as_bytes();
        self.run_blocking(move |st| {
            let row: Option<LeaseRecord> = st
                .conn
                .query_row(
                    "SELECT lease_id, task_id, max_tokens, used_tokens, expires_at_ms, revoked
                     FROM task_leases WHERE token_hash = ?1",
                    params![hash.as_slice()],
                    |r| {
                        Ok(LeaseRecord {
                            lease_id: r.get(0)?,
                            task_id: r.get(1)?,
                            max_tokens: r.get::<_, i64>(2)? as u64,
                            used_tokens: r.get::<_, i64>(3)? as u64,
                            expires_at_ms: r.get::<_, i64>(4)? as u64,
                            revoked: r.get::<_, i64>(5)? != 0,
                        })
                    },
                )
                .optional()
                .map_err(|e| LeaseError::Storage(e.to_string()))?;

            let mut rec = row.ok_or(LeaseError::InvalidToken)?;
            let next_used = validate_lease_usage(&rec, requested_tokens, now)?;
            st.conn
                .execute(
                    "UPDATE task_leases SET used_tokens = ?1 WHERE lease_id = ?2",
                    params![next_used as i64, rec.lease_id],
                )
                .map_err(|e| LeaseError::Storage(e.to_string()))?;
            rec.used_tokens = next_used;
            Ok(rec)
        })
        .await
    }

    pub async fn revoke(&self, lease_id: &str) -> Result<bool, LeaseError> {
        let lease_id = lease_id.to_owned();
        self.run_blocking(move |st| {
            let updated = st
                .conn
                .execute(
                    "UPDATE task_leases SET revoked = 1 WHERE lease_id = ?1",
                    params![lease_id],
                )
                .map_err(|e| LeaseError::Storage(e.to_string()))?;
            Ok(updated > 0)
        })
        .await
    }
}
