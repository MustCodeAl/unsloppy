//! Embedded Turso SQL store for verification runs, indexed findings, and concurrent companion caches.
//!
//! Each repository maps deterministically to a database file outside the repository working tree
//! (`<cache_dir>/unsloppy/store/<fnv1a_64_hex(canonical_root)>.db`) so git working trees stay clean
//! while multiple agents read and write concurrently without clobbering companion cache entries.

#![forbid(unsafe_code)]

mod cache_ops;
mod error;
mod pool;
mod schema;
mod store;
mod sync;

pub use error::StoreError;
pub use schema::{MAX_RETAINED_RUNS, SCHEMA_KIND, SCHEMA_VERSION, repo_db_path};
pub use store::{StoredRun, UnsloppyStore};
pub use sync::SyncStore;
