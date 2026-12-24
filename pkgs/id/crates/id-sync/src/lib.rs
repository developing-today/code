//! Sync layer of the `id` crate.
//!
//! Step 3 of the pkgs/id crate split (#3447 umbrella, #4406): the sync
//! family lives here — [`log_sync`] (the p2panda log-sync sessions and
//! the range-sync bridge), the wire layer ([`protocol`], the meta
//! protocol; [`fileops`], the file operations the protocol serves;
//! [`dht`], the opt-in mainline lookup policy) and the wire half of
//! [`meta_client`] (request/response plumbing over an open connection).
//!
//! Step 3c added the friend-envelope and artifact transfer family:
//! [`envelope`] (the signed wire type, out of the facade's directory),
//! [`envelope_net`] and [`envelope_outbox`] (their transport and durable
//! queue) and [`artifact`] (signed artifacts and their push/pull
//! transfer). Their seam to `id-worlds` and `id-directory` is
//! [`host::SessionHost`] (implemented for `WorldHub` in `id-worlds`) plus
//! [`artifact::ArtifactSink`] (implemented for `Directory` in `id-directory`).
//!
//! The facade re-exports each module at its historical `id::` path, so
//! no call site outside the moved modules changed. The `MetaClient`
//! enum composition is in `id-cli` (`meta_client`), over this crate's
//! [`meta_client`] request/response plumbing. Among workspace crates,
//! this crate depends on `id-caps`, `id-core`, `id-events`, `id-store`,
//! and `id-wire`.
//!
//! ## Modules
//!
//! - **Log/graph sync, admission & replay:** [`log_sync`], [`admission`],
//!   [`graph_frontier`], [`hosted_graph_sync`], [`pio`], [`replay`],
//!   [`receive_budget`], [`serving_limits`], [`snapshot_serving`].
//! - **Wire protocols, framing & client profiles:** [`protocol`],
//!   [`fileops`], [`meta_client`], [`transfer`], [`host`],
//!   [`canonical_envelope`], [`wire_frame`], [`profile_negotiation`],
//!   [`thin_codec`], [`rich_profile`], [`server_profile`].
//! - **Friend envelopes, artifacts & hosted bridge:** [`envelope`],
//!   [`envelope_net`], [`envelope_outbox`], [`artifact`], [`bridge`],
//!   [`bridge_export`], [`bridge_http`].
//! - **Discovery, announcements, registries & DHT:** [`dht`], `world_dht`
//!   (`#[cfg(feature = "dht")]`), [`announcement`], [`announcement_pkarr`],
//!   [`announcement_relay`], [`world_facts_pkarr`], [`discovery_client`],
//!   [`discovery_join`], [`discovery_resolver`], [`lan_ticket`],
//!   [`listing`], [`negative_cache`], [`registry`], [`registry_query`],
//!   [`registry_signals`], [`registry_view`].
//! - **Federation & chained relay:** [`federation`], [`fanout_answer`],
//!   [`chained_message`], [`relay_gate`], [`relay_ingest`],
//!   [`forwarding_sink`].

pub mod admission;
pub mod announcement;
pub mod announcement_pkarr;
pub mod announcement_relay;
pub mod artifact;
pub mod bridge;
pub mod bridge_export;
pub mod bridge_http;
pub mod canonical_envelope;
pub mod chained_message;
mod checked_json;
pub mod dht;
pub mod discovery_client;
pub mod discovery_join;
pub mod discovery_resolver;
pub mod envelope;
pub mod envelope_net;
pub mod envelope_outbox;
pub mod fanout_answer;
pub mod federation;
pub mod fileops;
pub mod forwarding_sink;
pub mod graph_frontier;
pub(crate) mod hex;
pub mod host;
pub mod hosted_graph_sync;
pub mod lan_ticket;
pub mod listing;
pub mod log_sync;
pub mod meta_client;
pub mod negative_cache;
pub mod pio;
pub mod profile_negotiation;
pub mod protocol;
pub mod receive_budget;
pub mod registry;
pub mod registry_query;
pub mod registry_signals;
pub mod registry_view;
pub mod relay_gate;
pub mod relay_ingest;
pub mod replay;
pub mod rich_profile;
pub mod server_profile;
pub mod serving_limits;
pub mod snapshot_serving;
pub mod thin_codec;
pub mod transfer;
pub mod wire_frame;
#[cfg(feature = "dht")]
pub mod world_dht;
pub mod world_facts_pkarr;
