//! Property-based integration tests for `id_sync::graph_frontier` (Crate Audit 1A).
//!
//! Covers fail-closed origin and group identifier parsing, `roster_len` accuracy
//! on unknown and populated groups, whitespace-padded group hash equivalence,
//! live `GroupAction::Add` / `GroupAction::Remove` convergence across cloned
//! `GraphFrontier` handles, and bounded roster cache telemetry.

use std::fmt::Write as _;

use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::{
    EventStore, MAX_ROSTER_CACHE_ENTRIES, MAX_ROSTER_CACHE_PAYLOAD_BYTES,
};
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::{Hash, SeqNum, SigningKey};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn pkey_id(key: &SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn author(key: &SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn group_op(
    key: &SigningKey,
    seq: SeqNum,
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

fn open_frontier() -> Result<
    (
        tempfile::TempDir,
        SharedEventStore<EventStore>,
        GraphFrontier,
    ),
    TestCaseError,
> {
    let dir = tempfile::tempdir()
        .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
    let shared = SharedEventStore::new(store);
    let frontier = GraphFrontier::new(shared.clone());
    Ok((dir, shared, frontier))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// Malformed origins and unparseable group IDs always fail closed:
    /// `is_authorized` returns `false` and `roster_len` returns `None`.
    #[test]
    fn malformed_identifiers_fail_closed(
        bad_origin in "[g-zG-Z0-9_-]{0,63}",
        bad_group in "[g-zG-Z0-9_-]{0,63}",
        seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let (_dir, _shared, frontier) = open_frontier()?;
        let valid_origin = pkey_id(&SigningKey::from_bytes(&seed));
        let valid_group = format!("{}", Hash::digest(&payload));

        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
        prop_assert_eq!(frontier.roster_len(&valid_group), Some(0));
    }

    /// Unknown but syntactically valid group hashes authorize nobody, report a
    /// zero-length roster, and keep roster cache counters within declared caps.
    #[test]
    fn unknown_groups_deny_and_respect_cache_bounds(
        seed in any::<[u8; 32]>(),
        probes in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..24), 1..=10),
    ) {
        let (_dir, _shared, frontier) = open_frontier()?;
        let origin = pkey_id(&SigningKey::from_bytes(&seed));

        for probe in probes {
            let group = format!("{}", Hash::digest(&probe));
            prop_assert!(!frontier.is_authorized(&origin, &group));
            prop_assert_eq!(frontier.roster_len(&group), Some(0));
        }

        prop_assert!(frontier.roster_cache_entries() <= MAX_ROSTER_CACHE_ENTRIES);
        prop_assert!(frontier.roster_cache_payload_bytes() <= MAX_ROSTER_CACHE_PAYLOAD_BYTES);
    }

    /// Live `Add` and `Remove` operations ingested through the shared store
    /// immediately converge across cloned `GraphFrontier` handles, and
    /// whitespace-padded group hashes match canonical lookups.
    #[test]
    fn live_membership_add_remove_converges_across_clones(
        admin_seed in any::<u8>(),
        member_offset in 1_u8..64_u8,
        stranger_offset in 65_u8..128_u8,
        pad_left in "[ \t]{0,3}",
        pad_right in "[ \t\n]{0,3}",
    ) {
        let admin = SigningKey::from_bytes(&[admin_seed; 32]);
        let member = SigningKey::from_bytes(&[admin_seed.wrapping_add(member_offset); 32]);
        let stranger = SigningKey::from_bytes(&[admin_seed.wrapping_add(stranger_offset); 32]);

        let (_dir, shared, frontier) = open_frontier()?;
        let clone_frontier = frontier.clone();

        let create = GroupAction::Create {
            initial_members: vec![(individual(&admin), Access::manage())],
        };
        let (create_ev, create_body) = group_op(&admin, 0, None, vec![], None, &create)?;
        let group = create_ev.id;
        let group_str = format!("{group}");
        let padded_group = format!("{pad_left}{group_str}{pad_right}");

        shared
            .ingest(&create_ev.bytes, Some(&create_body), 0)
            .map_err(|err| TestCaseError::fail(format!("ingest create failed: {err}")))?;

        prop_assert_eq!(frontier.roster_len(&group_str), Some(1));
        prop_assert_eq!(clone_frontier.roster_len(&padded_group), Some(1));
        prop_assert!(frontier.is_authorized(&pkey_id(&admin), &group_str));
        prop_assert!(clone_frontier.is_authorized(&pkey_id(&admin), &padded_group));
        prop_assert!(!frontier.is_authorized(&pkey_id(&member), &group_str));
        prop_assert!(!frontier.is_authorized(&pkey_id(&stranger), &group_str));

        let add = GroupAction::Add {
            member: individual(&member),
            access: Access::read(),
        };
        let (add_ev, add_body) =
            group_op(&admin, 1, Some(group), vec![group], Some(group), &add)?;
        shared
            .ingest(&add_ev.bytes, Some(&add_body), 0)
            .map_err(|err| TestCaseError::fail(format!("ingest add failed: {err}")))?;

        prop_assert_eq!(frontier.roster_len(&group_str), Some(2));
        prop_assert_eq!(clone_frontier.roster_len(&padded_group), Some(2));
        prop_assert!(frontier.is_authorized(&pkey_id(&member), &group_str));
        prop_assert!(clone_frontier.is_authorized(&pkey_id(&member), &padded_group));
        prop_assert!(!clone_frontier.is_authorized(&pkey_id(&stranger), &group_str));

        let remove = GroupAction::Remove {
            member: individual(&member),
        };
        let (rm_ev, rm_body) = group_op(
            &admin,
            2,
            Some(add_ev.id),
            vec![add_ev.id],
            Some(group),
            &remove,
        )?;
        shared
            .ingest(&rm_ev.bytes, Some(&rm_body), 0)
            .map_err(|err| TestCaseError::fail(format!("ingest remove failed: {err}")))?;

        prop_assert_eq!(frontier.roster_len(&group_str), Some(1));
        prop_assert_eq!(clone_frontier.roster_len(&padded_group), Some(1));
        prop_assert!(frontier.is_authorized(&pkey_id(&admin), &group_str));
        prop_assert!(!frontier.is_authorized(&pkey_id(&member), &group_str));
        prop_assert!(!clone_frontier.is_authorized(&pkey_id(&member), &padded_group));
    }
}
