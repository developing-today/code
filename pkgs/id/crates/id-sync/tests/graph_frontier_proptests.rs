//! Property-based tests for `id_sync::graph_frontier::GraphFrontier`
//! covering fail-closed origin/group parsing, unknown-group denial,
//! whitespace/case boundary handling, and live roster add/remove propagation
//! across shared `EventStore` handles (Refs #4406, Refs #20785).

use id_core::membership::{AuthId, body::encode_body};
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::{Hash, SeqNum, SigningKey};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn pkey(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn key_hex(key: &SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn author(key: &SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn build_group_op(
    key: &SigningKey,
    seq: SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> Result<(Event, Vec<u8>), String> {
    let body = encode_body(action).map_err(|err| format!("encode_body failed: {err}"))?;
    let ext = ChainExt {
        kind: String::from("group.op"),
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
    let event =
        sign(key, seq, backlink, Some(&body), ext).map_err(|err| format!("sign failed: {err}"))?;
    Ok((event, body))
}

fn open_store_with_creator(
    creator: &SigningKey,
) -> Result<(tempfile::TempDir, SharedEventStore<EventStore>, Hash), String> {
    let dir = tempfile::tempdir().map_err(|err| format!("tempdir failed: {err}"))?;
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| format!("EventStore::open failed: {err}"))?;
    let create = GroupAction::Create {
        initial_members: vec![(individual(creator), Access::manage())],
    };
    let (create_event, create_body) = build_group_op(creator, 0, None, Vec::new(), None, &create)?;
    let group = create_event.id;
    store
        .ingest_with_body(&create_event.bytes, Some(&create_body), 0)
        .map_err(|err| format!("ingest create failed: {err}"))?;
    Ok((dir, SharedEventStore::new(store), group))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn malformed_origins_and_groups_always_fail_closed(
        creator_seed in prop::array::uniform32(any::<u8>()),
        bad_origin in "[g-zG-Z +_!@#]{0,70}",
        bad_group in "[g-zG-Z _!@#]{0,70}",
        unknown_group_bytes in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let creator = pkey(creator_seed);
        let Ok((_dir, shared, group)) = open_store_with_creator(&creator) else {
            return Err(TestCaseError::fail("failed to create test EventStore"));
        };
        let frontier = GraphFrontier::new(shared);
        let creator_hex = key_hex(&creator);
        let group_text = format!("{group}");

        // Valid creator + valid group is authorized.
        prop_assert!(frontier.is_authorized(&creator_hex, &group_text));

        // Non-hex or wrong-length origin always fails closed.
        prop_assert!(!frontier.is_authorized(&bad_origin, &group_text));

        // Leading '+' hex prefix must never be accepted even at length 64.
        let mut plus_origin = String::from("+");
        plus_origin.push_str(&creator_hex[1..]);
        prop_assert!(!frontier.is_authorized(&plus_origin, &group_text));

        // Malformed group hash always fails closed.
        prop_assert!(!frontier.is_authorized(&creator_hex, &bad_group));

        // Unknown well-formed hash fails closed unless it collides with `group`.
        let unknown = Hash::digest(&unknown_group_bytes);
        if unknown != group {
            let unknown_text = format!("{unknown}");
            prop_assert!(!frontier.is_authorized(&creator_hex, &unknown_text));
        }
    }

    #[test]
    fn group_whitespace_trimming_and_origin_hex_case_preserve_authorization(
        creator_seed in prop::array::uniform32(any::<u8>()),
        stranger_seed in prop::array::uniform32(any::<u8>()),
        leading_spaces in 0usize..4,
        trailing_spaces in 0usize..4,
    ) {
        prop_assume!(creator_seed != stranger_seed);
        let creator = pkey(creator_seed);
        let stranger = pkey(stranger_seed);
        prop_assume!(creator.verifying_key() != stranger.verifying_key());

        let Ok((_dir, shared, group)) = open_store_with_creator(&creator) else {
            return Err(TestCaseError::fail("failed to create test EventStore"));
        };
        let frontier = GraphFrontier::new(shared);
        let padded_group = format!(
            "{}{group}{}",
            " ".repeat(leading_spaces),
            " ".repeat(trailing_spaces)
        );
        let creator_upper = key_hex(&creator).to_ascii_uppercase();
        let stranger_upper = key_hex(&stranger).to_ascii_uppercase();

        prop_assert!(frontier.is_authorized(&creator_upper, &padded_group));
        prop_assert!(!frontier.is_authorized(&stranger_upper, &padded_group));
    }

    #[test]
    fn live_add_and_remove_propagate_through_shared_frontier_and_clones(
        creator_seed in prop::array::uniform32(any::<u8>()),
        member_seed in prop::array::uniform32(any::<u8>()),
        stranger_seed in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(
            creator_seed != member_seed
                && creator_seed != stranger_seed
                && member_seed != stranger_seed
        );
        let creator = pkey(creator_seed);
        let member = pkey(member_seed);
        let stranger = pkey(stranger_seed);
        prop_assume!(
            creator.verifying_key() != member.verifying_key()
                && creator.verifying_key() != stranger.verifying_key()
                && member.verifying_key() != stranger.verifying_key()
        );

        let Ok((_dir, shared, group)) = open_store_with_creator(&creator) else {
            return Err(TestCaseError::fail("failed to create test EventStore"));
        };
        let frontier = GraphFrontier::new(shared.clone());
        let frontier_clone = frontier.clone();
        let group_text = format!("{group}");
        let creator_id = key_hex(&creator);
        let member_id = key_hex(&member);
        let stranger_id = key_hex(&stranger);

        // Initially only creator is authorized.
        prop_assert!(frontier.is_authorized(&creator_id, &group_text));
        prop_assert!(!frontier.is_authorized(&member_id, &group_text));
        prop_assert!(!frontier_clone.is_authorized(&stranger_id, &group_text));

        // Add member through the shared store after frontier creation.
        let add = GroupAction::Add {
            member: individual(&member),
            access: Access::read(),
        };
        let Ok((add_ev, add_body)) =
            build_group_op(&creator, 1, Some(group), vec![group], Some(group), &add)
        else {
            return Err(TestCaseError::fail("failed to build add op"));
        };
        let add_res = shared.write(|store| {
            store.ingest_with_body(&add_ev.bytes, Some(&add_body), 0)?;
            Ok(())
        });
        prop_assert!(add_res.is_ok());

        prop_assert!(frontier.is_authorized(&member_id, &group_text));
        prop_assert!(frontier_clone.is_authorized(&member_id, &group_text));
        prop_assert!(!frontier.is_authorized(&stranger_id, &group_text));

        // Remove member through the shared store: revocation takes effect immediately.
        let remove = GroupAction::Remove {
            member: individual(&member),
        };
        let Ok((rm_ev, rm_body)) = build_group_op(
            &creator,
            2,
            Some(add_ev.id),
            vec![add_ev.id],
            Some(group),
            &remove,
        ) else {
            return Err(TestCaseError::fail("failed to build remove op"));
        };
        let rm_res = shared.write(|store| {
            store.ingest_with_body(&rm_ev.bytes, Some(&rm_body), 0)?;
            Ok(())
        });
        prop_assert!(rm_res.is_ok());

        prop_assert!(frontier.is_authorized(&creator_id, &group_text));
        prop_assert!(!frontier.is_authorized(&member_id, &group_text));
        prop_assert!(!frontier_clone.is_authorized(&member_id, &group_text));
    }
}
