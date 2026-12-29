//! Store layer of the `id` crate.
//!
//! Step 2a of the pkgs/id crate split (#3447 umbrella, #4405): the store
//! family lives here — the store traits and blob store, the event header
//! chain, documents, the tag model (claims, index, tags) and search —
//! together with two kinds of vocabulary the family owns:
//!
//! - the event store's own types ([`event_types`], [`range`]): the traits
//!   in [`store_traits`] name [`event_types::StoreError`], [`event_types::Ingest`]
//!   and the range-sync `(Key, Id)` pairs, so the types sit below the
//!   event-store implementation (step 2b, `id-events`), never above it;
//! - the op vocabularies the signed header embeds ([`chat`], [`notes`],
//!   [`note_links`], [`session_checkpoint`], [`issuer_rotation`]) and the
//!   group policy record ([`policy`]): [`chain::ChainExt`] carries these
//!   types as fields, so their definitions live with the chain, and the
//!   facade modules that fold them re-export them from here.
//!
//! Among workspace crates, this crate depends on `id-core` and `id-grants`
//! only. The facade re-exports each module at its historical `id::` path,
//! so no call site outside the moved modules changed.
//!
//! ## Modules
//!
//! - **Core storage, event chain & lifecycle:** [`store`], [`store_traits`],
//!   [`event_types`], [`event_rows`], [`range`], [`chain`], [`admission`],
//!   [`content_store`], [`blob_object_store`], [`blob_migration`],
//!   [`dedup_scope`], [`gc`], [`cold_compactor`], [`node_backup`],
//!   [`turso`], [`port_adapter`], [`default_home_store`],
//!   [`instance_persistence`], [`migration_record`], [`removal_visibility`],
//!   [`use_count_bounds`].
//! - **Graph indexes, journals & live queries:** [`graph_index`],
//!   [`graph_gc`], [`graph_journal_store`], [`graph_journal_maintenance`],
//!   [`graph_query_ir`], [`graph_live_feed`], [`graph_live_sub`],
//!   [`app_graph_sync`], [`array_query`], [`replay_graph`],
//!   [`reference_generation`], [`stream_subscribe`].
//! - **Documents, notes, chat, tags, search & recommendations:**
//!   [`documents`], [`media`], [`notes`], [`note_blocks`],
//!   [`note_checkpoints`], [`note_links`], [`note_navigation`],
//!   [`note_projections`], [`chat`], [`chat_anchor`], [`talk_page`],
//!   [`thread_resolution`], [`thread_text`], [`tags`], [`tag_claims`],
//!   [`tag_index`], [`search`], [`recommendation_object`],
//!   [`recommendation_store`], [`recommendation_turso_store`],
//!   [`license_evidence`].
//! - **Identity, grants, custody, login & OIDC:** [`identity`], [`policy`],
//!   [`issuer_rotation`], [`device_delegations`], [`fork_recovery`],
//!   [`grant_authority`], [`grant_store`], [`read_authority`],
//!   [`session_checkpoint`], [`session_replay`], [`setup_custody`],
//!   [`setup_journal`], [`login_authorizer`], [`login_binding`],
//!   [`login_wire`], [`opaque_accounts`], [`oidc_http`],
//!   [`oidc_relying_party`].
//! - **Namespaces, sidecars, shared buckets, VFS & vectorization:**
//!   [`name_candidates`], [`name_lens`], [`resolution_chain`],
//!   [`namespace_registry`], [`namespace_binding_resolution`],
//!   [`namespace_stack`], [`numeric_registry`], [`bucket_broker`],
//!   [`bucket_locator`], [`location_index`], [`location_policy`],
//!   [`related_links`], [`sidecar_snapshot`], [`sidecar_migration`],
//!   [`vfs_manifest`], [`vfs_projector`], [`vfs_rebuild`],
//!   [`vfs_reconciler`], [`vfs_rows`], [`vfs_snapshot`],
//!   [`vfs_turso_store`], [`vector_envelope`], [`vector_job`].

/// The port contract (`record-store` port kind) this crate's adapters
/// advertise against, owned by `id-core` (slice 9110-02, #10160).
pub use id_core::port;

/// Content-ID helpers, owned by `id-core`. [`content_store`] names them
/// as a sibling module, so the module is re-exported at this root.
pub use id_core::content_id;

/// Stream and codec vocabulary, owned by `id-core`. [`stream_subscribe`]
/// names them as sibling modules, so they are re-exported at this root
/// (crate-wiring slice, #17999).
pub use id_core::canonical_cbor;
pub use id_core::id_shape;
pub use id_core::signed_envelope;
pub use id_core::stream_record;

pub mod admission;
pub mod app_graph_sync;
pub mod array_query;
pub mod blob_migration;
pub mod blob_object_store;
pub mod bucket_broker;
pub mod bucket_locator;
pub mod chain;
pub mod chat;
pub mod chat_anchor;
pub mod cold_compactor;
pub mod collab_graph;
pub mod content_store;
pub mod dedup_scope;
pub mod default_home_store;
pub mod device_delegations;
pub mod documents;
pub mod event_rows;
pub mod event_types;
pub mod fork_recovery;
pub mod gc;
pub mod grant_authority;
pub mod grant_store;
pub mod graph_gc;
pub mod graph_index;
pub mod graph_journal_maintenance;
pub mod graph_journal_store;
pub mod graph_live_feed;
pub mod graph_query_ir;
pub mod identity;
pub mod instance_persistence;
pub mod issuer_rotation;
pub mod lens_catalog;
pub mod license_evidence;
pub mod location_index;
pub mod location_policy;
pub mod login_authorizer;
pub mod login_binding;
mod login_client;
pub use login_client::LoginHttpClient;
pub mod graph_live_sub;
pub mod login_wire;
pub mod media;
pub mod migration_record;
pub mod name_candidates;
pub mod name_lens;
pub mod namespace_binding_resolution;
pub mod namespace_registry;
pub mod namespace_snapshot;
pub mod namespace_stack;
pub mod node_backup;
pub mod note_blocks;
pub mod note_checkpoints;
pub mod note_links;
pub mod note_navigation;
pub mod note_projections;
pub mod notes;
pub mod numeric_registry;
pub mod oidc_http;
pub mod oidc_relying_party;
pub mod opaque_accounts;
pub mod ordered_cache;
pub mod policy;
pub mod port_adapter;
pub mod range;
pub mod read_authority;
pub mod recommendation_object;
pub mod recommendation_store;
pub mod recommendation_turso_store;
pub mod reference_generation;
pub mod related_links;
pub mod removal_visibility;
pub mod replay_graph;
pub mod resolution_chain;
pub mod search;
pub mod session_checkpoint;
pub mod session_replay;
pub mod setup_custody;
pub mod setup_journal;
pub mod shared_blob_reachability;
pub mod sidecar_migration;
pub mod sidecar_snapshot;
pub mod store;
pub mod store_traits;
pub mod stream_subscribe;
pub mod tag_claims;
pub mod tag_index;
pub mod tags;
pub mod talk_page;
pub mod thread_resolution;
pub mod thread_text;
pub mod tiered_blobs;
pub mod turso;
pub mod use_count_bounds;
pub mod vector_envelope;
pub mod vector_job;
pub mod vfs_manifest;
pub mod vfs_projector;
pub mod vfs_rebuild;
pub mod vfs_reconciler;
pub mod vfs_rows;
pub mod vfs_snapshot;
pub mod vfs_turso_store;

pub use store::STORE_PATH;
