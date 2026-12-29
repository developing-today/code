//! Property-based tests for `id_sync::graph_frontier` and
//! `id_sync::relay_ingest` invariants: fail-closed `GraphFrontier`
//! authorization on malformed/unknown inputs, signed-roster membership
//! add/remove synchronization, `RelayIngestMetrics` saturating totals,
//! and `ChainedRelayProtocol` debug redaction (Refs #3796).

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::chained_message::RelayedMessage;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::{AllowlistFrontier, MembershipFrontier, RelayGate};
use id_sync::relay_ingest::{
    ChainedRelayProtocol, ChainedSink, RelayBoundaryGate, RelayIngestMetrics,
};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;
use proptest::prelude::*;

const HEX_DIGITS: [char; 16] = [
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
];

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let hi = usize::from(b >> 4);
        let lo = usize::from(b & 0x0f);
        if let Some(&c) = HEX_DIGITS.get(hi) {
            out.push(c);
        }
        if let Some(&c) = HEX_DIGITS.get(lo) {
            out.push(c);
        }
    }
    out
}

fn author(key: &p2panda_core::SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn pkey_id(key: &p2panda_core::SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn group_op(
    key: &p2panda_core::SigningKey,
    seq: p2panda_core::SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> Result<(Event, Vec<u8>), TestCaseError> {
    let body = id_core::membership::body::encode_body(action)
        .map_err(|err| TestCaseError::fail(format!("encode_body failed: {err}")))?;
    let ext = ChainExt {
        kind: "group.op".to_owned(),
        group,
        after,
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    let event = sign(key, seq, backlink, Some(&body), ext)
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
    Ok((event, body))
}

#[derive(Clone, Default)]
struct NoopSink;

impl ChainedSink for NoopSink {
    fn deliver(&self, _forwarded: &RelayedMessage) {}
}

struct AllowBoundary;

impl RelayBoundaryGate for AllowBoundary {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        FrameworkOutcome::Allow
    }
}

proptest! {
    #[test]
    fn graph_frontier_fails_closed_on_malformed_or_unknown_inputs(
        origin in "[g-zG-Z !@#]{0,70}",
        bad_group in "[g-zG-Z !@#]{0,70}",
        unknown_group_bytes in any::<[u8; 32]>(),
        valid_author_bytes in any::<[u8; 32]>(),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir must succeed"));
        };
        let Ok(store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            return Err(TestCaseError::fail("EventStore::open must succeed"));
        };
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let unknown_group = Hash::digest(&unknown_group_bytes).to_string();
        let valid_origin = hex_encode(&valid_author_bytes);

        prop_assert!(!frontier.is_authorized(&origin, &unknown_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &unknown_group));
    }

    #[test]
    fn graph_frontier_tracks_roster_create_and_remove_live(
        alice_secret in any::<[u8; 32]>(),
        bob_secret in any::<[u8; 32]>(),
        stranger_secret in any::<[u8; 32]>(),
    ) {
        let alice = p2panda_core::SigningKey::from_bytes(&alice_secret);
        let bob = p2panda_core::SigningKey::from_bytes(&bob_secret);
        let stranger = p2panda_core::SigningKey::from_bytes(&stranger_secret);
        prop_assume!(
            author(&alice) != author(&bob)
                && author(&alice) != author(&stranger)
                && author(&bob) != author(&stranger)
        );

        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir must succeed"));
        };
        let Ok(store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            return Err(TestCaseError::fail("EventStore::open must succeed"));
        };
        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());

        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_ev, create_body) = group_op(&alice, 0, None, vec![], None, &create)?;
        let group = create_ev.id;
        let Ok(()) = shared.write(|s| {
            s.ingest_with_body(&create_ev.bytes, Some(&create_body), 0)?;
            Ok(())
        }) else {
            return Err(TestCaseError::fail("create ingest must succeed"));
        };

        let group_text = group.to_string();
        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&stranger), &group_text));

        // Removing Bob revokes authorization immediately on the shared frontier.
        let remove = GroupAction::Remove {
            member: individual(&bob),
        };
        let (rem_ev, rem_body) =
            group_op(&alice, 1, Some(group), vec![group], Some(group), &remove)?;
        let Ok(()) = shared.write(|s| {
            s.ingest_with_body(&rem_ev.bytes, Some(&rem_body), 0)?;
            Ok(())
        }) else {
            return Err(TestCaseError::fail("remove ingest must succeed"));
        };

        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&bob), &group_text));
    }

    #[test]
    fn relay_ingest_metrics_totals_saturate_without_overflow(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>(),
    ) {
        let metrics = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        let expected_refused = decode_refused
            .saturating_add(boundary_refused)
            .saturating_add(gate_refused);
        let expected_received = forwarded
            .saturating_add(duplicates)
            .saturating_add(expected_refused);

        prop_assert_eq!(metrics.total_refused(), expected_refused);
        prop_assert_eq!(metrics.total_received(), expected_received);
        prop_assert!(metrics.total_received() >= metrics.total_refused());
        prop_assert!(metrics.total_received() >= forwarded);
        prop_assert!(metrics.total_received() >= duplicates);
    }

    #[test]
    fn chained_relay_protocol_debug_redacts_secret_and_tracks_boundary_gate(
        secret in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let secret_hex = hex_encode(&secret);
        let gate = RelayGate::new(&key, AllowlistFrontier::default());
        let proto = ChainedRelayProtocol::new(gate, NoopSink);

        prop_assert!(!proto.has_boundary_gate());
        prop_assert_eq!(proto.metrics(), RelayIngestMetrics::default());

        let dbg_text = format!("{proto:?}");
        prop_assert!(dbg_text.contains("ChainedRelayProtocol"));
        prop_assert!(!dbg_text.contains(&secret_hex));

        let with_gate = proto.with_boundary_gate(Arc::new(AllowBoundary));
        prop_assert!(with_gate.has_boundary_gate());
    }
}
