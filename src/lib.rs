//! EmberKV is a compact, crash-safe embedded key-value store.
//!
//! Values are persisted in an append-only log. On startup, EmberKV replays the
//! log to rebuild an in-memory index; incomplete trailing writes are discarded,
//! while checksum failures are reported as corruption.

mod record;
mod store;

pub use store::{Stats, Store, StoreError};
