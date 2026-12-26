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
//! [`meta_client`] request/response plumbing.
//!
//! Additional sync, discovery, federation, and wire-profile modules:
//!
//! - **Sync, replay, and serving boundaries**: [`admission`], [`pio`],
//!   [`replay`], [`graph_frontier`], [`hosted_graph_sync`],
//!   [`bridge_export`], [`bridge_http`], [`snapshot_serving`],
//!   [`serving_limits`], and [`receive_budget`].
//! - **Federation and relay delivery**: [`federation`],
//!   [`fanout_answer`], [`canonical_envelope`], [`chained_message`],
//!   [`forwarding_sink`], [`relay_gate`], [`relay_ingest`], and
//!   [`negative_cache`].
//! - **Discovery, announcements, and registries**: [`announcement`],
//!   [`announcement_pkarr`], [`announcement_relay`], [`world_dht`],
//!   [`world_facts_pkarr`], [`lan_ticket`], [`discovery_client`],
//!   [`discovery_join`], [`discovery_resolver`], [`listing`],
//!   [`registry`], [`registry_query`], [`registry_signals`], and
//!   [`registry_view`].
//! - **Wire frames and negotiated profiles**: [`wire_frame`],
//!   [`profile_negotiation`], [`thin_codec`], [`rich_profile`], and
//!   [`server_profile`].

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
pub mod journal_gossip_exchange;
pub mod journal_gossip_net;
pub mod meta_client;
pub mod namespace_front;
pub mod namespace_refresh;
pub mod negative_cache;
pub mod old_bytes;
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
pub mod transport_negotiation;
pub mod wire_frame;
#[cfg(feature = "dht")]
pub mod world_dht;
pub mod world_facts_pkarr;
