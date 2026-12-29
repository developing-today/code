//! Worlds layer of the `id` crate.
//!
//! Step 5 of the pkgs/id crate split (#3447 umbrella, #4408): the
//! world family lives here, over `id-core`, `id-caps`, `id-store`,
//! `id-events`, `id-groups`, `id-sync`, and `id-directory`.
//!
//! Contents:
//!
//! - The runtime: [`world`] (core, actor, replica, replication,
//!   handle), [`world_session`], [`world_hub`], [`world_net`],
//!   [`world_store`], [`world_records`], [`world_compile`],
//!   [`world_functions`], [`world_intent`], [`world_native`], [`world_fixture`],
//!   [`world_cache`] and, under the `sandbox-exec` feature, [`sandbox`] —
//!   the wasmtime guest runner whose fuel budgets are the split's
//!   determinism canary — `world_function_host`, the per-function
//!   instances behind [`world_functions`], and `world_function_tick`,
//!   the per-tick mapping over them.
//! - [`host`]: host mode's supervisor state for #10693 (packet P1) — the
//!   lifecycle host file, transitions, rebuild, per-state census, and
//!   the replaying supervisor over one data root; [`host_opener`] puts
//!   its admission rule around a hub's storage opener; [`host_migration`]
//!   orchestrates atomic live world migration between hosts (#20627);
//!   [`host_replica`] manages hosted read-only world replicas (#20628).
//! - [`creator_announcements`]: scheduled creator announcements — the
//!   durable local schedule and its evaluator, which fires late after
//!   downtime and records the lateness (#13743).
//! - [`creator_dashboard`]: the author's dashboard projection —
//!   per-world publication state, join/run aggregate counts and
//!   moderation queue counts, rebuilt from journals, records and the
//!   review queue, counts only (#16615).
//! - [`creator_endpoint`]: public-endpoint serving of the author's
//!   dashboard — v1 author authentication and role checks, per-world
//!   author opt-out, the node's own rows and no endpoint-only
//!   metrics (#16616).
//! - [`creator_growth`]: growth and retention views — day-bucketed
//!   join series and returning-key counts with minimum-bucket
//!   suppression, rebuilt from journals, counts only (#16618).
//! - [`creator_index`]: the author-scoped local index over the author's
//!   own worlds and programs, rebuilt from journals and records, with
//!   build time and staleness (#13741).
//! - [`creator_org_views`]: read-only organization views (text and JSON)
//!   over the creator index, publish states and announcement schedule
//!   (#13745).
//! - [`creator_placement`]: featured-placement signals as deterministic
//!   functions over public registry facts, plus the recompute tool
//!   anyone can run to verify a served listing's signals (#16617).
//! - [`program_bundle`]: the signed single-file program bundle (#8280,
//!   design D1-D3): export, verify and fork, fully offline.
//! - [`program_update`]: update discovery and the update envelope
//!   decision for installed program bundles (#8546, design v2 §§4–5).
//! - [`release_manifest`]: the release manifest — the journal-format
//!   support window this build reads and writes, derived from the
//!   journal constants so it cannot drift from the binary (#18850).
//! - [`program_publish_state`]: draft / published journal facts per
//!   program version (#13742), keyed to the #6278 bundle record.
//! - [`safety_appeal`]: appeals against logged moderation actions,
//!   linked by action hash and decided through the review queue (#14467).
//! - [`safety_report`]: public-world safety reports — the signed
//!   report fact and its operator-scoped intake (#14464).
//! - [`safety_review_queue`]: the moderator review queue over report
//!   facts, with signed closures (#14465).
//! - [`safety_transparency`]: the read-only, replayable transparency
//!   log view over the moderation record (#14466).
//! - [`shell_contract`]: the F13.1 shell contract the native shell
//!   speaks.
//! - [`groups::worlds`]: seam 6 of the design — the groups→worlds
//!   bridge is the consumer side of the relationship, so it lives in
//!   the worlds crate, over the group model in `id-events`.
//! - [`blob_gate`]: the blob gate's folded-worlds adapter, which
//!   folds through the bridge above (step 4 parked it in the facade
//!   to move together with the bridge; it cannot live in `id-groups`,
//!   which is below this crate and must not name world types).
//! - [`capacity_honesty`]: the operator's capacity report — distance
//!   to cap, measured trend and time-to-cap for members, storage and
//!   fan-out, with unmeasured or stale dimensions reported as
//!   unavailable (#23054).
//! - [`capture_bridge`]: the flat-file high-frequency capture bridge —
//!   a MAC-chained local ring whose frames seal into compressed
//!   `id.blob/v1` segments, each committed by one signed journal entry
//!   and replayed with exact equivalence (#21503).
//! - Hosted-world operations & persistence: [`host_snapshots`],
//!   [`host_drill`], [`host_drill_schedule`], [`instance_persistence`],
//!   [`instance_pool`], [`world_export`], [`world_template`],
//!   [`world_storage`], [`world_owner_report`], [`world_doctor`],
//!   [`release_preflight`], plus `#[cfg(unix)]` `host_control` and
//!   `node_control`.
//! - Transport, terminal & presentation surfaces: [`multi_transport`],
//!   [`multi_node_session`], [`world_replication_net`], [`world_profile`],
//!   [`world_line`], [`world_terminal`], [`world_telnet`],
//!   [`input_framing`], [`chat_anchor_render`], [`kitty_graphics`],
//!   [`kitty_still`], [`kitty_fastpath`], [`shell_listing`], plus
//!   `#[cfg(feature = "ssh")]` `world_ssh` and
//!   `#[cfg(feature = "sandbox-exec")]` `world_dev`.
//! - Program gallery & registry: [`program_registry`],
//!   [`program_registry_net`], [`program_registry_pkarr`],
//!   [`program_gallery`], [`program_gallery_admission`],
//!   [`program_gallery_operator`].
//! - Metering, memoization, attachments & authorization:
//!   [`account_charge`], [`guest_burn`], [`attachment_dispatch`],
//!   [`runtime_memo`], [`world_memo`], [`world_memo_shared`],
//!   [`world_blob_authorization`], [`world_caller_context`].
//! - The directory cluster — [`directory`], [`directory_auth`],
//!   [`directory_view`], [`directory_mail`] — is owned by `id-directory`.
//!   This crate re-exports those modules for compatibility; `WorldCore`
//!   persists directory state as part of the world runtime.
//! - Runtime, multi-node, and transport plumbing: [`attachment_dispatch`]
//!   (#12640), [`instance_persistence`], [`instance_pool`] (#6285),
//!   [`multi_node_session`] (#20629), [`multi_transport`],
//!   [`world_blob_authorization`], [`world_caller_context`],
//!   [`world_profile`], and [`world_replication_net`].
//! - Hosted-world operations, drills, and custody: [`host_snapshots`]
//!   (#13739), [`host_drill`] (#13744), [`host_drill_schedule`] (#22982),
//!   [`release_preflight`], [`world_export`] (#10695), [`world_template`],
//!   [`world_storage`] (#11776), [`world_owner_report`] (#11774),
//!   [`world_doctor`], and (`#[cfg(unix)]`) `host_control` (#10696) and
//!   `node_control` (#10697), plus (`sandbox-exec` feature) `world_dev`.
//! - Billing and deterministic memoisation: [`account_charge`] (#1067),
//!   [`guest_burn`] (#1067), [`runtime_memo`], [`world_memo`] (#18747),
//!   and [`world_memo_shared`].
//! - Program registry and gallery: [`program_registry`] (#8281),
//!   [`program_registry_net`], [`program_registry_pkarr`],
//!   [`program_gallery`] (#10003), [`program_gallery_admission`] (#10005),
//!   [`program_gallery_operator`] (#10004), and [`shell_listing`].
//! - Terminal, graphics, and line-mode surfaces: [`chat_anchor_render`]
//!   (#5873), [`input_framing`], [`kitty_graphics`] (#13623),
//!   [`kitty_still`] (#13623), [`kitty_fastpath`] (#21541), [`world_line`],
//!   [`world_terminal`], [`world_telnet`], and (`ssh` feature) `world_ssh`.
//!
//! The facade re-exports each module at its historical `id::` path,
//! so no call site outside the moved modules changed. The module
//! aliases below (`frames`, `world_caps`, …) exist so the moved
//! modules' `crate::` paths resolve exactly as they did in the
//! facade; they name the lower crates that own those modules.

/// The port contract (`world-store` port kind) this crate's adapters
/// advertise against, owned by `id-core` (slice 9110-02, #10160).
pub use id_core::port;

pub mod account_charge;
pub mod attachment_dispatch;
pub mod blob_gate;
pub mod capacity_honesty;
pub mod capture_bridge;
pub mod chat_anchor_render;
pub mod compile_credits;
pub mod creator_announcements;
pub mod creator_dashboard;
pub mod creator_endpoint;
pub mod creator_growth;
pub mod creator_index;
pub mod creator_org_views;
pub mod creator_placement;
pub mod groups;
pub mod guest_burn;
pub mod host;
#[cfg(unix)]
pub mod host_control;
pub mod host_drill;
pub mod host_drill_schedule;
pub mod host_migration;
pub mod host_opener;
pub mod host_replica;
pub mod host_snapshots;
pub mod input_framing;
pub mod instance_persistence;
pub mod instance_pool;
pub mod kitty_fastpath;
pub mod kitty_graphics;
pub mod kitty_still;
pub mod multi_node_session;
pub mod multi_transport;
#[cfg(unix)]
pub mod node_control;
pub mod program_bundle;
pub mod program_gallery;
pub mod program_gallery_admission;
pub mod program_gallery_operator;
pub mod program_publish_state;
pub mod program_registry;
pub mod program_registry_net;
pub mod program_registry_pkarr;
pub mod program_update;
pub mod release_manifest;
pub mod release_preflight;
pub mod runtime_memo;
pub mod safety_appeal;
pub mod safety_report;
pub mod safety_review_queue;
pub mod safety_transparency;
#[cfg(feature = "sandbox-exec")]
pub mod sandbox;
mod session_host;
pub mod shell_contract;
pub mod shell_listing;
pub mod vm_observability;
pub mod world;
pub mod world_blob_authorization;
pub mod world_cache;
pub mod world_cache_pins;
pub mod world_caller_context;
pub mod world_compile;
#[cfg(feature = "sandbox-exec")]
pub mod world_dev;
pub mod world_doctor;
pub mod world_export;
pub mod world_fixture;
#[cfg(feature = "sandbox-exec")]
pub mod world_function_host;
#[cfg(feature = "sandbox-exec")]
pub mod world_function_tick;
pub mod world_functions;
pub mod world_hub;
pub mod world_intent;
pub mod world_line;
pub mod world_memo;
pub mod world_memo_shared;
pub mod world_native;
pub mod world_net;
pub mod world_owner_report;
pub mod world_profile;
pub mod world_records;
pub mod world_replication_net;
pub mod world_session;
#[cfg(feature = "ssh")]
pub mod world_ssh;
pub mod world_storage;
pub mod world_store;
pub mod world_telnet;
pub mod world_template;
pub mod world_terminal;

pub use id_caps::world_caps;
pub use id_caps::world_limits;
pub use id_core::abuse;
pub use id_core::connectivity;
pub use id_core::frames;
pub(crate) use id_core::is_format_char;
pub use id_core::petname;
pub(crate) use id_core::text;
pub(crate) use id_core::time;
pub use id_core::world_presentation;
pub use id_directory::directory;
pub use id_directory::directory_auth;
pub use id_directory::directory_mail;
pub use id_directory::directory_view;
pub use id_events::event_store;
pub use id_store::chain;
pub use id_store::store;
pub use id_store::tags;
pub use id_sync::artifact;
pub use id_sync::envelope_outbox;

#[cfg(test)]
pub(crate) use id_core::test_forgeries;

/// Venue capability probe for the QUIC (UDP) test suites (#12488).
///
/// The `world_net` / `world_records` / `world_replication_net` tests dial
/// iroh endpoints over loopback UDP. Some venues forbid UDP outright —
/// in the Muse sandbox `sendto` fails with EPERM even on loopback — so
/// there a handshake can never complete, no matter how generous the
/// deadline, and every dial test burns its full connect timeout before
/// failing. A test that needs the transport calls
/// [`test_transport::skip_if_no_udp_loopback`] first: where UDP loopback
/// works nothing changes; where it cannot, the test skips with a printed
/// line naming the test and the venue defect instead of a bare timeout.
#[cfg(test)]
pub(crate) mod test_transport {
    use std::net::UdpSocket;
    use std::sync::OnceLock;
    use std::time::Duration;

    /// `Some(reason)` when this venue cannot move a UDP datagram over
    /// loopback, with the OS error that proved it; `None` when it can.
    /// Probed once per test process.
    fn udp_loopback_unusable_reason() -> Option<&'static str> {
        static PROBE: OnceLock<Option<String>> = OnceLock::new();
        PROBE
            .get_or_init(|| {
                let probe = (|| {
                    let socket = UdpSocket::bind("127.0.0.1:0")?;
                    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
                    let addr = socket.local_addr()?;
                    socket.send_to(b"udp-loopback-probe", addr)?;
                    let mut buf = [0_u8; 32];
                    let (n, _) = socket.recv_from(&mut buf)?;
                    if buf[..n] == *b"udp-loopback-probe" {
                        Ok(())
                    } else {
                        Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "probe payload mismatch",
                        ))
                    }
                })();
                match probe {
                    Ok(()) => None,
                    Err(err) => Some(err.to_string()),
                }
            })
            .as_deref()
    }

    /// Guard for a test that dials or syncs over iroh/QUIC. Returns
    /// `true` — after printing the skip line naming `test` — when the
    /// venue has no UDP loopback and the test must skip; `false` when
    /// the test should run normally.
    pub(crate) fn skip_if_no_udp_loopback(test: &str) -> bool {
        match udp_loopback_unusable_reason() {
            Some(reason) => {
                eprintln!(
                    "skipping {test}: UDP loopback transport unavailable in this venue \
                     ({reason}); QUIC/iroh tests need UDP — see #12488"
                );
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
pub(crate) mod test_tracing {
    /// Two-step defence for the audit-capture tests (#13200).
    ///
    /// The whole audit stream is emitted from one callsite
    /// (`world::actor::emit_audit_record`). A callsite's interest is
    /// computed once, when the callsite first registers, from
    /// whichever dispatcher is current on the *registering thread*.
    /// Any test that drives an actor without a capture dispatcher can
    /// therefore register the audit callsite with `Interest::never`
    /// (its thread's default is empty), and from then on the `info!`
    /// macro skips the event before any dispatcher is consulted: a
    /// capture test running in parallel silently loses audit records
    /// — a few, or its whole capture. The flakes clustered at the
    /// start of a capture (seed 1) and vanished standalone.
    ///
    /// Step 1, `register_audit_callsite`: before installing its
    /// capture dispatcher, the test emits one warm-up record under a
    /// throwaway dispatcher on its own thread. That registers the
    /// audit callsite (registration happens exactly once per process)
    /// under a real subscriber, so no foreign thread's first emission
    /// can register it under an empty default later, mid-capture.
    ///
    /// Step 2, `rebuild_interest_cache`: if some earlier foreign
    /// emission already registered the callsite with `never`, the
    /// warm-up changes nothing — so immediately after `set_default`
    /// installs the capture dispatcher, the test rebuilds the
    /// interest cache on its own thread, recomputing the audit
    /// callsite's interest from a dispatcher that wants it. After
    /// that, the interest can only be recomputed by a full rebuild,
    /// and every full rebuild (triggered by any new `Dispatch`)
    /// includes this test's live dispatcher, so the capture stays
    /// live for the test's duration.
    pub(crate) fn register_audit_callsite() {
        let _guard = tracing::subscriber::set_default(tracing_subscriber::registry());
        crate::world::emit_audit_record(&crate::world::AuditRecord {
            schema_version: 2,
            timestamp_ms: 0,
            world_id: "capture-warmup".to_owned(),
            actor: "test".to_owned(),
            action: "capture_warmup".to_owned(),
            parameters: serde_json::json!({}),
            outcome: "warmup".to_owned(),
            target: "capture-warmup".to_owned(),
            correlation_id: "audit:0".to_owned(),
        });
    }

    /// Step 2 of the audit-capture defence: see the module note above.
    pub(crate) fn rebuild_interest_cache() {
        tracing::callsite::rebuild_interest_cache();
    }
}
