//! Events layer of the `id` crate.
//!
//! Step 2b of the pkgs/id crate split (#3447 umbrella, #4405): the
//! event-store family lives here, together with the vocabulary the
//! design ruling on #4405 assigns to the events layer:
//!
//! - [`groups`]: the group model and [`groups::fold`] — a deterministic
//!   projection over the event log. Resolution/roster inside the event
//!   store consumes the fold, so the model and fold sit below the
//!   policy/enforcement remainder of the group layer, which lives in
//!   `id-groups` (step 4) and depends on this crate.
//! - [`idset`]: the writer-set surface. Its only group references were
//!   [`groups::Role`] and [`groups::fold`], both here now, so its deps
//!   resolve downward.
//! - [`pull_policy`], [`world_access`], [`local_claims`]: the
//!   sync-gating value types — small leaf-like policy vocabulary the
//!   event sync paths name. Blob-gate enforcement and provider wiring
//!   now live in `id-groups` (`id_groups::blob_gate`, with
//!   `FoldedWorlds` in `id-worlds`), and the facade re-exports them
//!   alongside [`world_access::WorldAccess`].
//! - [`event_store`], [`event_sync`], [`local_events`]: the verified
//!   redb event store, `/id-range-sync/1` session handler, and
//!   single-node signed local-event ingestion.
//! - [`admission`], [`graph_admission`], [`entity_creation`],
//!   [`link_creation`]: retained-event ingress, append-list
//!   admission, and capability-scoped typed entity/link creation.
//! - [`residency_sync`], [`residency_routes`]: residency policy
//!   gates for native sync, federation, relays, and metadata egress.
//! - [`attestation`]: proof-of-concept mutual-concession match
//!   attestation.
//!
//! The facade re-exports each module at its historical `id::` path,
//! so no call site outside the moved modules changed.

/// The port contract (`event-log` port kind) this crate's adapters
/// advertise against, owned by `id-core` (slice 9110-02, #10160).
pub use id_core::port;

pub mod admission;
pub mod attestation;
pub mod entity_creation;
pub mod event_store;
pub mod event_sync;
pub mod graph_admission;
pub mod groups;
pub mod idset;
pub mod link_creation;
pub mod local_claims;
pub mod local_events;
pub mod pull_policy;
pub mod residency_routes;
pub mod residency_sync;
pub mod world_access;
