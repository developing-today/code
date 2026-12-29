//! Command implementations for the `id` CLI tool.
//!
//! This module contains all command handlers organized by function:
//!
//! - **[`serve`]**: Server that accepts connections from peers
//! - **[`client`]**: Client endpoint creation for connecting to serve
//! - **[`put`]**: Store blobs (local, remote, stdin, files)
//! - **[`get`]**: Retrieve blobs (local, remote, by name, by hash)
//! - **[`find`]**: Search and retrieve matching blobs
//! - **[`list`]**: List stored blobs
//! - **[`id`]**: Print node identity
//! - **[`peers`]**: Discover and list known peers
//! - **[`tag`]**: Manage metadata tags (set, del, list, search)
//! - **[`repl`]**: Interactive REPL context management
//!
//! # Command Flow
//!
//! Commands follow a consistent pattern for local vs remote operations:
//!
//! ```text
//! ┌───────────────────────────────────────────────────────────────┐
//! │                      Command Entry                            │
//! └───────────────────────────────────────────────────────────────┘
//!                              │
//!                              ▼
//!              ┌───────────────────────────────┐
//!              │   Is first arg a NODE_ID?     │
//!              │      (64 hex chars)           │
//!              └───────────────────────────────┘
//!                    │                  │
//!                   Yes                 No
//!                    │                  │
//!                    ▼                  ▼
//!          ┌─────────────────┐  ┌─────────────────┐
//!          │  Remote Mode    │  │  Local Mode     │
//!          │  - Connect via  │  │  - Check for    │
//!          │    relay/direct │  │    running serve│
//!          │  - Use protocol │  │  - Open store   │
//!          └─────────────────┘  │    directly     │
//!                               └─────────────────┘
//! ```
//!
//! # Examples
//!
//! ```text
//! use id_cli::commands::{cmd_put_local_file, cmd_get_local, cmd_list};
//!
//! // Store a file
//! cmd_put_local_file("./data.txt", Some("my-data".to_string())).await?;
//!
//! // List all stored files
//! cmd_list(None, false).await?;
//!
//! // Retrieve the file
//! cmd_get_local("my-data", "./output.txt").await?;
//! ```

pub mod atlas;
pub mod backup;
pub mod claim;
pub mod client;
pub mod compact;
pub mod doc;
pub mod find;
pub mod gallery;
pub mod get;
pub mod graph_journal;
pub mod graph_query;
pub mod group;
pub mod host;
pub mod host_lan;
pub mod host_pool;
pub mod hosted;
pub mod id;
pub mod key;
pub mod keyset;
pub mod keyset_recovery;
pub mod list;
pub mod login;
#[cfg(feature = "sandbox-exec")]
pub mod match_audit;
pub mod mcp;
pub mod moderation;
pub mod nav;
pub mod peers;
pub mod petname;
pub mod publish;
pub mod put;
pub mod registry;
pub mod repl;
pub mod send;
pub mod serve;
#[cfg(feature = "web")]
pub mod serve_publications;
pub mod setup;
pub mod shell_listing;
pub mod tag;
pub mod talk;
pub mod text;
pub mod walk;
#[cfg(feature = "world-state")]
pub mod world;
pub mod writer_set;

pub use atlas::cmd_atlas;
pub use backup::{cmd_backup, cmd_instance, cmd_restore};
pub use claim::cmd_claim;
pub use client::{create_local_client_endpoint, create_local_operator_endpoint};
pub use compact::{
    CompactOptions, DEFAULT_RETAIN_RECENT, cmd_compact, cmd_compact_redb, compact_store, policy_for,
};
pub use doc::cmd_doc;
pub use find::{
    PeekOptions, SearchOptions, cmd_find, cmd_find_matches, cmd_peek, cmd_search, cmd_show,
};
pub use gallery::cmd_gallery;
pub use get::{cmd_get_local, cmd_get_multi, cmd_get_one, cmd_get_one_remote, cmd_gethash};
pub use group::{cmd_delegate, cmd_group, cmd_revoke};
pub use host::cmd_host;
pub use hosted::cmd_hosted;
pub use id::cmd_id;
pub use key::cmd_key;
pub use keyset::cmd_keyset;
pub use list::{cmd_list, cmd_list_remote};
pub use login::cmd_login;
#[cfg(feature = "sandbox-exec")]
pub use match_audit::cmd_match_audit;
pub use mcp::{cmd_mcp, cmd_mcp_with};
pub use moderation::cmd_moderation;
pub use nav::{NavExtend, cmd_nav, cmd_nav_export, cmd_nav_with, snapshot_of};
pub use peers::{PeersOptions, cmd_peers};
pub use petname::cmd_petname;
pub use publish::{cmd_publications, cmd_publish, cmd_unpublish};
pub use put::{
    cmd_put_hash, cmd_put_local_file, cmd_put_local_stdin, cmd_put_multi, cmd_put_one,
    cmd_put_one_remote,
};
pub use registry::cmd_registry;
pub use repl::{ReplContext, ReplContextInner};
pub use send::cmd_send;
pub use serve::{
    ServeInfo, ServeOptions, build_access_policy, cmd_serve, cmd_serve_with_protocol,
    create_serve_lock, get_serve_info, is_process_alive, remove_serve_lock,
};
pub use setup::cmd_setup;
pub use shell_listing::cmd_shell_listing;
pub use tag::{cmd_migrate_tags, cmd_tag};
pub use talk::cmd_talk;
pub use walk::cmd_walk;
#[cfg(feature = "world-state")]
pub use world::cmd_world;
pub use writer_set::cmd_writer_sets;
