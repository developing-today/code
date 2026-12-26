//! Graph module root (slice 9110-02, #10160; wired for #12232).
//!
//! The child modules below are the graph workstreams of program #9106
//! part A that have landed. A slice that adds a module file under this
//! root declares it here in the same change, in name order:
//! `.github/scripts/check-rust-module-reach.sh` fails when a source file
//! is not reachable from its crate root. A module that does not exist
//! yet is never declared.
//!
//! Module inventory:
//!
//! - **Core model, writes, and schema lineage**: [`term`], [`record`],
//!   [`version`], [`attribute`], [`append_list`], [`external_write`],
//!   [`app_kinds`], [`schema_lineage`], and [`schema_migration`].
//! - **Queries, cursors, views, and navigation**: [`query`], [`cursor`],
//!   [`view`], [`query_budget`], [`accelerator`], [`datalog`], [`reach`],
//!   [`graphql_guard`], [`navigation`], [`navigation_wire`], and
//!   [`link_display`].
//! - **Live subscriptions**: [`subscription`], [`live_query`],
//!   [`live_sub`], and [`live_sub_wire`].
//! - **Journals and blob graph objects**: [`journal`], [`journal_batch`],
//!   [`journal_handover`], [`journal_reconcile`],
//!   [`checkpoint_split_view`], [`blob_object`], and [`blob_migration`].
//! - **Identity, namespaces, delegation, and moderation**:
//!   [`cross_signing`], [`delegation`], [`space_binding`],
//!   [`namespace_binding`], [`namespace_delegation`], [`deletion`],
//!   [`delete_policy`], [`federated_delete`], [`moderation_label`], and
//!   [`moderation_mute_list`].
//! - **Social and board projections**: [`social`], [`social_envelope`],
//!   [`social_paging`], [`feed_cursor`], [`comment_projection`],
//!   [`board_intake`], and [`board_view`].

pub mod accelerator;
pub mod app_kinds;
pub mod append_list;
pub mod attribute;
pub mod blob_migration;
pub mod blob_object;
pub mod board_intake;
pub mod board_view;
pub mod checkpoint_split_view;
pub mod comment_projection;
pub mod cross_signing;
pub mod cursor;
pub mod datalog;
pub mod delegation;
pub mod delete_policy;
pub mod deletion;
pub mod exposure_terms;
pub mod external_write;
pub mod federated_delete;
pub mod feed_cursor;
pub mod graphql_guard;
pub mod journal;
pub mod journal_batch;
pub mod journal_archive;
pub mod journal_gossip;
pub mod journal_gossip_verify;
pub mod journal_handover;
pub mod journal_reconcile;
pub mod lens_migration;
pub mod link_display;
pub mod live_query;
pub mod live_query_quota;
pub mod live_sub;
pub mod live_sub_wire;
pub mod moderation_label;
pub mod moderation_mute_list;
pub mod namespace_binding;
pub mod namespace_delegation;
pub mod navigation;
pub mod navigation_wire;
pub mod path_scope;
pub mod path_set;
pub mod query;
pub mod query_budget;
pub mod reach;
pub mod read_audit;
pub mod read_freshness;
pub mod record;
pub mod schema_lineage;
pub mod schema_migration;
pub mod social;
pub mod social_envelope;
pub mod social_paging;
pub mod space_binding;
pub mod subscription;
pub mod term;
pub mod version;
pub mod view;

/// Name of this module root, for registry/coverage tooling.
pub const ROOT_NAME: &str = "graph";
