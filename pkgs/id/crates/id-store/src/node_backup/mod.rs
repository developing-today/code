//! Whole-node streaming `IDBUNDLE/2` online backup, atomic verified restore,
//! and real `redb::Database::compact()` compaction (`#22035`, `IDEA-0647`,
//! `IDEA-0185`, `IDEA-0628`).
//!
//! ## Guarantees
//!
//! - **Online Consistent Snapshots:** Every `.redb` store packed into an
//!   `IDBUNDLE/2` archive is staged and verified openable via `redb::Database::open`
//!   before streaming in 64 KiB chunks into a temp file + `fsync` + atomic rename.
//! - **Fail-Closed Atomic Restore:** [`restore_node_backup`] streams and
//!   re-hashes every entry into a sibling `.restore-staging-*` directory,
//!   rejects path traversal / symlinks / duplicates / truncation / tamper,
//!   opens and verifies every restored `.redb` store and world journal BEFORE
//!   swapping into `target_root`. On ANY failure, `target_root` remains 100%
//!   untouched.
//! - **Receiving Host Sovereignty:** Restoring with `no_auto_pin: true`
//!   converts imported `PinnedPermanent` instances to `AutoSaved` with an
//!   audited `PolicyTransitionRecord`.
//! - **Real `redb` Compaction:** [`compact_redb_file`] and
//!   [`compact_node_redb_stores`] invoke `redb::Database::compact()` directly
//!   and report exact before/after bytes and reclaimed space.

pub mod archive;
pub mod compact;

pub use archive::{
    NodeBackupError, NodeBackupOptions, NodeBackupSummary, NodeBackupVerification,
    NodeRestoreOptions, NodeRestoreSummary, create_node_backup, restore_node_backup,
    verify_node_backup, verify_node_backup_with_bagit,
};
pub use compact::{
    NodeCompactionReport, RedbCompactionReport, compact_node_redb_stores, compact_redb_file,
};

#[cfg(test)]
mod tests;
