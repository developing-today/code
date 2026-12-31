#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::graph_frontier`
//! (Run 74 audit, Refs #4406, Refs #20785).
//!
//! ABI.md Boundary Note (2026-12-31, Run 212):
//! - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//!   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//!   and `pkgs/id/examples/roc-stdio/platform.roc`.
//! - Pure Rust property-test suite for `id_sync::graph_frontier`; declares no FFI exports,
//!   host shims, or Roc platform bindings (zero ABI drift).
//! - Refs #20792, Refs #20785.

use std::fmt::Write as _;

use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hex32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn pkey(seed: u8) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&[seed; 32])
}

fn pkey_hex(key: &p2panda_core::SigningKey) -> String {
    hex32(key.verifying_key().as_bytes())
}

fn author(key: &p2panda_core::SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn group_op(
    key: &p2panda_core::SigningKey,
    seq: p2panda_core::SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> (Event, Vec<u8>) {
    let body = id_core::membership::body::encode_body(action).expect("encode group action");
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
    let event = sign(key, seq, backlink, Some(&body), ext).expect("sign group op");
    (event, body)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn fail_closed_on_malformed_origin_or_group_strings(
        bad_origin in "[^0-9a-fA-F]{1,32}",
        bad_group in "[^0-9a-fA-F]{1,32}",
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open store");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
        prop_assert_eq!(frontier.roster_cache_entries(), 0);
        prop_assert_eq!(frontier.roster_cache_payload_bytes(), 0);
    }

    #[test]
    fn unknown_well_formed_group_hash_authorizes_nobody(
        origin_bytes in any::<[u8; 32]>(),
        group_seed in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open store");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let origin_hex = hex32(&origin_bytes);
        let group_hex = Hash::digest(&group_seed).to_string();
        prop_assert!(!frontier.is_authorized(&origin_hex, &group_hex));
    }

    #[test]
    fn resolved_roster_authorizes_initial_members_and_denies_stranger_and_removed(
        alice_seed in 1u8..=80,
        bob_seed in 81u8..=160,
        stranger_seed in 161u8..=240,
    ) {
        let alice = pkey(alice_seed);
        let bob = pkey(bob_seed);
        let stranger = pkey(stranger_seed);

        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open");

        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_ev, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_ev.id;
        store
            .ingest_with_body(&create_ev.bytes, Some(&create_body), 0)
            .expect("ingest create");

        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());
        let cloned = frontier.clone();
        let group_str = group.to_string();

        prop_assert_eq!(frontier.roster_len(&group_str), Some(2));
        prop_assert!(frontier.is_authorized(&pkey_hex(&alice), &group_str));
        prop_assert!(frontier.is_authorized(&pkey_hex(&bob), &group_str));
        prop_assert!(!frontier.is_authorized(&pkey_hex(&stranger), &group_str));
        // Whitespace around group hash is trimmed safely.
        let group_line = format!("  {}\n", group_str);
        prop_assert!(cloned.is_authorized(&pkey_hex(&alice), &group_line));

        // Remove Bob and confirm cloned frontier immediately reflects revocation.
        let remove = GroupAction::Remove {
            member: individual(&bob),
        };
        let (rem_ev, rem_body) = group_op(&alice, 1, Some(group), vec![group], Some(group), &remove);
        shared
            .write(|s| Ok(s.ingest_with_body(&rem_ev.bytes, Some(&rem_body), 0)?))
            .expect("ingest remove");

        prop_assert_eq!(cloned.roster_len(&group_str), Some(1));
        prop_assert!(cloned.is_authorized(&pkey_hex(&alice), &group_str));
        prop_assert!(!cloned.is_authorized(&pkey_hex(&bob), &group_str));
    }
}
