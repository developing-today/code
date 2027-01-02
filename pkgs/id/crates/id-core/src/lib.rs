//! Foundation leaf modules of the `id` crate.
//!
//! Phase 1 of the pkgs/id crate split (#3447): the modules here are the
//! crate's leaves — everything in the binary crate depends on them, they
//! depended on (almost) nothing in it. The binary crate re-exports each
//! module at its historical `crate::` path, so no call site outside the
//! moved modules changed.
//!
//! The two historical exceptions are handled explicitly:
//!
//! - [`Refusal`] lived in `directory` but is produced by [`petname`]
//!   too, so the definition moved here; `directory` re-exports it.
//! - `world_limits` aggregates the limit types of the sandbox, native
//!   and session layers, so `SandboxLimits`, `NativeLimits` and
//!   `MAX_WORLD_MODULE_BYTES` are defined there and re-exported at their
//!   historical paths, and its `RuntimeLimits::from_args` takes a
//!   `WorldLimitArgs` trait the binary crate implements for its CLI
//!   argument struct. Since step 1 of the split (#4403) `world_limits`
//!   lives in the `id-caps` crate together with `world_caps` and
//!   `world_manifest`; `id-caps` depends on this crate for shared leaf
//!   primitives (`abuse`, `canonical_cbor`, `freshness`, `graph`,
//!   `id_shape`, `jini_lease`, `json_unique`, `presentation_policy`, and
//!   `signed_envelope`), never the reverse.
//!
//! ## Module map
//!
//! - **Identity, URIs, namespaces, and bundles**: [`content_id`],
//!   [`id_namespace`], [`id_uri`], [`id_uri_format`], [`id_uri_parse`],
//!   [`id_uri_v2`], [`idbundle`], [`idbundle_v2`], [`location_ref`],
//!   [`namespace_definition`], [`petname_skeleton`], [`vfs_location`],
//!   [`world_definition`], and [`world_key_status`].
//! - **Cryptography, custody, auth, and recovery**: [`cose_key_thumbprint`],
//!   [`custody`], [`effect_recovery`], [`existence_receipt`], [`hash_profile`],
//!   [`hex`], [`iroh_hash`], [`key_envelope`], [`login_binding`], [`memo_trust`],
//!   [`oidc_login`], [`opaque_login`], [`recovery_codes`], [`seed_phrase`],
//!   [`setup_ceremony`], and [`setup_statement`].
//! - **Access, leases, safety, and policy boundaries**: [`access`],
//!   [`admission_gate`], [`block_list`], [`boundary`], [`boundary_surfaces`],
//!   [`cap_area`], [`deprecation_notice`], [`holders`], [`ip_evidence`],
//!   [`lease`], [`lease_bridge`], [`lease_delegation`], [`lease_map`],
//!   [`lease_signed`], [`membership`], [`pcap_redaction`], [`private_holders`],
//!   [`rejection`], [`residency`], [`residency_inventory`], [`sanctions`],
//!   [`sanctions_store`], [`threat_feed`], and [`threat_feed_state`].
//! - **Graph, data structures, encoding, and persistence**: [`append_list`],
//!   [`append_list_client`], [`array_address`], [`array_order`],
//!   [`array_shorthand`], [`cbor_time`], [`durable_write`], [`frames`],
//!   [`fresh_host_import`], [`game_persistence`], [`gtfs_schedule`],
//!   [`migration_control`], [`numeric_order`], [`numeric_value`],
//!   [`partial_replication`], [`portable_graph`], [`schema_lens`],
//!   [`social_object`], [`stream_record`],
//!   [`text`], [`time`], [`triples`], [`tuple`], and [`typed_value`].
//! - **Discovery, networking, and sync**: [`connectivity`], [`discovery`],
//!   [`discovery_search`], [`interest_plan`], [`intranet`], [`port`],
//!   [`swarm`], [`swarm_fetch`], [`sync_history`], [`sync_method`],
//!   [`transport_advertisement`], and [`waiting`].
//! - **Presentation and localization**: [`layout`], [`localization`],
//!   [`localization_bundle`], [`presentation_asset`], [`presentation_fallback`],
//!   [`presentation_filter`], and [`wearable_checklist`].
//! - **Feature- and test-gated modules**: `petname`, `screen_codec`, and
//!   `world_presentation` (feature `world-state`); `qr` (feature `qr`); and
//!   `test_forgeries` (`cfg(any(test, feature = "test-utils"))`).

pub mod abuse;
pub mod access;
pub mod admission_gate;
pub mod append_list;
pub mod append_list_client;
pub mod array_address;
pub mod array_order;
pub mod array_shorthand;
pub mod block_list;
pub mod boundary;
pub mod boundary_surfaces;
pub mod canonical_cbor;
pub mod cap_area;
pub mod cbor_date;
pub mod cbor_time;
pub mod connectivity;
pub mod content_id;
pub mod cose_key_thumbprint;
pub mod custody;
pub mod deprecation_notice;
pub mod diagnostic_envelope;
pub mod discovery;
pub mod discovery_search;
pub mod durable_write;
pub mod effect_recovery;
pub mod existence_receipt;
pub mod fork_quarantine;
pub mod frames;
pub mod fresh_host_import;
pub mod freshness;
pub mod game_persistence;
pub mod graph;
pub mod gtfs_schedule;
pub mod hash_profile;
pub mod hex;
pub mod history_read;
pub mod hlc;
pub mod holder_bloom;
pub mod holders;
pub mod id_namespace;
pub mod id_shape;
pub mod id_uri;
pub mod id_uri_format;
pub mod id_uri_parse;
pub mod id_uri_v2;
pub mod idbundle;
pub mod idbundle_v2;
pub mod interest_plan;
pub mod intranet;
pub mod ip_evidence;
pub mod iroh_hash;
pub mod jini_lease;
pub mod json_unique;
pub mod key_envelope;
pub mod layout;
pub mod lease;
pub mod lease_bridge;
pub mod lease_delegation;
pub mod lease_map;
pub mod lease_renewal;
pub mod lease_signed;
pub mod localization;
pub mod localization_bundle;
pub mod location_ref;
pub mod login_binding;
pub mod membership;
pub mod memo_trust;
pub mod migration_control;
pub mod namespace_definition;
pub mod numeric_order;
pub mod numeric_value;
pub mod oidc_login;
pub mod opaque_login;
pub mod partial_replication;
pub mod pcap_redaction;
pub mod port;
pub mod portable_graph;
pub mod presentation_asset;
pub mod presentation_fallback;
pub mod presentation_filter;
pub mod presentation_policy;
pub mod private_holders;
pub mod reader_policy;
pub mod recovery_codes;
pub mod rejection;
pub mod replication_scope;
pub mod residency;
pub mod residency_inventory;
pub mod sanctions;
pub mod sanctions_store;
pub mod schema_lens;
pub mod schema_lens_graph;
pub mod schema_version_reader;
pub mod seed_phrase;
pub mod setup_ceremony;
pub mod setup_statement;
pub mod signed_envelope;
pub mod social_object;
pub mod stream_record;
pub mod swarm;
pub mod swarm_fetch;
pub mod sync_history;
pub mod sync_method;
pub mod text;
pub mod threat_feed;
pub mod threat_feed_ops;
pub mod threat_feed_state;
pub mod time;
pub mod transport_advertisement;
pub mod triples;
pub mod tuple;
pub mod typed_value;
mod unicode;
pub use unicode::is_format_char;
pub mod vfs_location;
pub mod waiting;
pub mod wearable_checklist;
pub mod world_definition;
pub mod world_key_status;

#[cfg(any(test, feature = "test-utils"))]
pub mod test_forgeries;

#[cfg(feature = "world-state")]
pub mod petname;
pub mod petname_skeleton;
#[cfg(feature = "world-state")]
pub mod screen_codec;
#[cfg(feature = "world-state")]
pub mod world_presentation;

#[cfg(feature = "qr")]
pub mod qr;

/// A request the directory refuses, carried in the error so transports can
/// choose a status without parsing messages.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// No valid credential, session or key was presented.
    #[error("{0}")]
    Unauthenticated(String),
    /// The caller is known but may not do this.
    #[error("{0}")]
    Forbidden(String),
    /// The named account, group or member does not exist.
    #[error("{0}")]
    NotFound(String),
    /// The change clashes with what already exists.
    #[error("{0}")]
    Conflict(String),
    /// Too many requests for the same thing in a short time.
    #[error("{0}")]
    RateLimited(String),
}

/// Filename for the server's Ed25519 keypair.
///
/// The node's long-term identity key, stored in the node's data directory.
pub const KEY_FILE: &str = ".iroh-key";

/// Filename for the client's Ed25519 keypair.
///
/// Used when connecting to remote peers. Separate from the server key to allow
/// different identities for serving vs. connecting.
pub const CLIENT_KEY_FILE: &str = ".iroh-key-client";

/// Filename for the serve lock file.
///
/// Created when `id serve` is running. Contains the node ID and addresses
/// for local clients to connect. Automatically removed on clean shutdown.
pub const SERVE_LOCK: &str = ".iroh-serve.lock";

/// Checks if a string is a valid node ID format.
///
/// A valid node ID is exactly 64 hexadecimal characters (representing a
/// 32-byte Ed25519 public key). This function only validates the format,
/// not whether the node actually exists.
///
/// # Arguments
///
/// * `s` - The string to check
///
/// # Returns
///
/// `true` if the string is exactly 64 hex characters, `false` otherwise.
///
/// # Example
///
/// ```rust
/// use id_core::is_node_id;
///
/// // Valid node ID (64 hex chars)
/// assert!(is_node_id("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
///
/// // Invalid: too short
/// assert!(!is_node_id("0123456789abcdef"));
///
/// // Invalid: contains non-hex characters
/// assert!(!is_node_id("ghijklmnopqrstuv0123456789abcdef0123456789abcdef0123456789abcd"));
/// ```
pub fn is_node_id(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}
