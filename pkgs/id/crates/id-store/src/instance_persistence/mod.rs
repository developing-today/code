//! Persistent ACID `redb` storage and Pass 4 GC/lease lifecycle coordination
//! for game and utility instances (`#22304`, `#18437`, `IDEA-0242`, `IDEA-0519`,
//! `IDEA-0542`).
//!
//! ## Architecture
//!
//! - [`GamePersistenceStore`] (`store.rs`): ACID `redb` store
//!   (`.game-persistence.redb`) with 8 versioned tables (`gp_meta_v1`,
//!   `gp_instances_v1`, `gp_policy_history_v1`, `gp_autosaves_v1`,
//!   `gp_replay_headers_v1`, `gp_replay_frames_v1`, `gp_replay_segments_v1`,
//!   `gp_blobs_v1`), BLAKE3 integrity verification on every payload read,
//!   atomic epoch/sequence fencing on auto-save writes, deterministic replay
//!   storage/verification/seeking, and export of
//!   [`crate::session_replay::CheckpointEvent`] chains verifiable by
//!   [`crate::session_replay::replay_session`].
//! - [`InstanceLifecycleCoordinator`] (`lifecycle_gc.rs`): Pass 4 bridge
//!   connecting [`GamePersistenceStore`], [`crate::blob_object_store::BlobObjectStore`],
//!   [`crate::graph_gc::PartitionGcBarrier`], and `id_core::jini_lease`
//!   (`LeaseDomain::WorldSession`, `LeaseDomain::WriteEpoch`, `LeaseFence`,
//!   `LocalLeaseWindow`). Enforces strict separation between liveness and
//!   durability, guarantees `PinnedPermanent` GC immunity, resurrects
//!   tombstoned blobs on promotion, and requires audited demotion before
//!   unpinning.
//!
//! ## Zero Ambient Clocks
//!
//! Every operation in this module consumes caller-supplied monotonic
//! milliseconds (`now_mono_ms: u64`).

pub mod lifecycle_gc;
pub mod store;

pub use lifecycle_gc::{
    CoordinatorError, InstanceLifecycleCoordinator, TrackedBlobKind, TrackedInstanceBlob,
};
pub use store::{
    AutoSaveWriteOutcome, DEFAULT_GAME_PERSISTENCE_FILE_NAME, GAME_PERSISTENCE_SCHEMA_VERSION,
    GamePersistenceSnapshot, GamePersistenceStore, GamePersistenceStoreError, InstanceRecord,
};

#[cfg(test)]
mod tests;
