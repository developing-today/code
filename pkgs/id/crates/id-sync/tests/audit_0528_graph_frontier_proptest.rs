//! Property-based audit tests for `id_sync::graph_frontier::GraphFrontier`
//! covering `roster_len`, cache telemetry, multi-group authorization isolation,
//! strict origin hex boundary validation, and live shared-store updates
//! (Refs #4406, Refs #25105).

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

fn open_store_with_members(
    creator: &SigningKey,
    extra_members: &[SigningKey],
) -> Result<(tempfile::TempDir, SharedEventStore<EventStore>, Hash), String> {
    let dir = tempfile::tempdir().map_err(|err| format!("tempdir failed: {err}"))?;
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| format!("EventStore::open failed: {err}"))?;
    let mut initial_members = Vec::with_capacity(1 + extra_members.len());
    initial_members.push((individual(creator), Access::manage()));
    for member in extra_members {
        initial_members.push((individual(member), Access::read()));
    }
    let create = GroupAction::Create { initial_members };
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
    fn roster_len_tracks_member_count_and_populates_cache_metrics(
        creator_seed in prop::array::uniform32(any::<u8>()),
        extra_seeds in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..4),
        bad_group in "[g-zG-Z_!@#]{0,68}",
        unknown_bytes in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let creator = pkey(creator_seed);
        let mut extras = Vec::new();
        for seed in extra_seeds {
            let candidate = pkey(seed);
            if candidate.verifying_key() != creator.verifying_key()
                && !extras.iter().any(|k: &SigningKey| k.verifying_key() == candidate.verifying_key())
            {
                extras.push(candidate);
            }
        }
        let expected_len = 1 + extras.len();
        let Ok((_dir, shared, group)) = open_store_with_members(&creator, &extras) else {
            return Err(TestCaseError::fail("failed to initialize test EventStore"));
        };
        let frontier = GraphFrontier::new(shared);
        let group_text = format!("{group}");
        let padded_group = format!("  \t{group}\n ");

        prop_assert_eq!(frontier.roster_len(&group_text), Some(expected_len));
        prop_assert_eq!(frontier.roster_len(&padded_group), Some(expected_len));
        prop_assert!(frontier.roster_cache_entries() >= 1);
        prop_assert!(frontier.roster_cache_payload_bytes() > 0);

        // Malformed group strings always return None.
        prop_assert_eq!(frontier.roster_len(&bad_group), None);

        // A well-formed but unknown group has an empty roster: roster_len
        // returns Some(0) (None is reserved for malformed group strings —
        // GraphFrontier::roster_len over the store's roster(), which
        // answers an empty roster for a group with no members).
        let unknown = Hash::digest(&unknown_bytes);
        if unknown != group {
            let unknown_text = format!("{unknown}");
            prop_assert_eq!(frontier.roster_len(&unknown_text), Some(0));
        }
    }

    #[test]
    fn multi_group_isolation_prevents_cross_group_authorization_leak(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_b in prop::array::uniform32(any::<u8>()),
    ) {
        let key_a = pkey(seed_a);
        let key_b = pkey(seed_b);
        prop_assume!(key_a.verifying_key() != key_b.verifying_key());

        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            return Err(TestCaseError::fail("EventStore::open failed"));
        };
        let create_a = GroupAction::Create {
            initial_members: vec![(individual(&key_a), Access::manage())],
        };
        let create_b = GroupAction::Create {
            initial_members: vec![(individual(&key_b), Access::manage())],
        };
        let Ok((ev_a, body_a)) = build_group_op(&key_a, 0, None, Vec::new(), None, &create_a) else {
            return Err(TestCaseError::fail("build_group_op A failed"));
        };
        let Ok((ev_b, body_b)) = build_group_op(&key_b, 0, None, Vec::new(), None, &create_b) else {
            return Err(TestCaseError::fail("build_group_op B failed"));
        };
        let group_a = ev_a.id;
        let group_b = ev_b.id;
        prop_assume!(group_a != group_b);

        if store.ingest_with_body(&ev_a.bytes, Some(&body_a), 0).is_err()
            || store.ingest_with_body(&ev_b.bytes, Some(&body_b), 0).is_err()
        {
            return Err(TestCaseError::fail("ingest group A/B failed"));
        }

        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let hex_a = key_hex(&key_a);
        let hex_b = key_hex(&key_b);
        let text_a = format!("{group_a}");
        let text_b = format!("{group_b}");

        prop_assert!(frontier.is_authorized(&hex_a, &text_a));
        prop_assert!(!frontier.is_authorized(&hex_a, &text_b));
        prop_assert!(frontier.is_authorized(&hex_b, &text_b));
        prop_assert!(!frontier.is_authorized(&hex_b, &text_a));
        prop_assert_eq!(frontier.roster_len(&text_a), Some(1));
        prop_assert_eq!(frontier.roster_len(&text_b), Some(1));
    }

    #[test]
    fn origin_hex_boundaries_fail_closed_on_whitespace_prefix_or_length_drift(
        creator_seed in prop::array::uniform32(any::<u8>()),
        extra_nibble in "[0-9a-f]",
    ) {
        let creator = pkey(creator_seed);
        let Ok((_dir, shared, group)) = open_store_with_members(&creator, &[]) else {
            return Err(TestCaseError::fail("failed to initialize test EventStore"));
        };
        let frontier = GraphFrontier::new(shared);
        let creator_lower = key_hex(&creator);
        let creator_upper = creator_lower.to_ascii_uppercase();
        let group_text = format!("{group}");

        // Exact 64-hex lower and upper case origins are accepted.
        prop_assert!(frontier.is_authorized(&creator_lower, &group_text));
        prop_assert!(frontier.is_authorized(&creator_upper, &group_text));

        // Leading/trailing whitespace, 0x prefix, truncation, and extra nibbles fail closed.
        let padded = format!(" {creator_lower} ");
        let prefixed = format!("0x{creator_lower}");
        let truncated = &creator_lower[..62];
        let extended = format!("{creator_lower}{extra_nibble}");

        prop_assert!(!frontier.is_authorized(&padded, &group_text));
        prop_assert!(!frontier.is_authorized(&prefixed, &group_text));
        prop_assert!(!frontier.is_authorized(truncated, &group_text));
        prop_assert!(!frontier.is_authorized(&extended, &group_text));
        prop_assert!(!frontier.is_authorized("", &group_text));
    }

    #[test]
    fn cloned_frontier_reflects_live_member_add_and_remove_in_lockstep(
        creator_seed in prop::array::uniform32(any::<u8>()),
        member_seed in prop::array::uniform32(any::<u8>()),
    ) {
        let creator = pkey(creator_seed);
        let member = pkey(member_seed);
        prop_assume!(creator.verifying_key() != member.verifying_key());

        let Ok((_dir, shared, group)) = open_store_with_members(&creator, &[]) else {
            return Err(TestCaseError::fail("failed to initialize test EventStore"));
        };
        let frontier = GraphFrontier::new(shared);
        let clone_frontier = frontier.clone();
        let group_text = format!("{group}");
        let member_hex = key_hex(&member);

        prop_assert_eq!(clone_frontier.roster_len(&group_text), Some(1));
        prop_assert!(!clone_frontier.is_authorized(&member_hex, &group_text));

        // Add member via the shared store handle exposed by `frontier.store()`.
        let add_action = GroupAction::Add {
            member: individual(&member),
            access: Access::read(),
        };
        let Ok((add_ev, add_body)) =
            build_group_op(&creator, 1, Some(group), vec![group], Some(group), &add_action)
        else {
            return Err(TestCaseError::fail("build add op failed"));
        };
        if frontier
            .store()
            .ingest(&add_ev.bytes, Some(&add_body), 1)
            .is_err()
        {
            return Err(TestCaseError::fail("ingest add op failed"));
        }

        prop_assert_eq!(clone_frontier.roster_len(&group_text), Some(2));
        prop_assert!(clone_frontier.is_authorized(&member_hex, &group_text));

        // Remove member and verify revocation propagates immediately to clones.
        let remove_action = GroupAction::Remove {
            member: individual(&member),
        };
        let Ok((rem_ev, rem_body)) = build_group_op(
            &creator,
            2,
            Some(add_ev.id),
            vec![add_ev.id],
            Some(group),
            &remove_action,
        ) else {
            return Err(TestCaseError::fail("build remove op failed"));
        };
        if frontier
            .store()
            .ingest(&rem_ev.bytes, Some(&rem_body), 2)
            .is_err()
        {
            return Err(TestCaseError::fail("ingest remove op failed"));
        }

        prop_assert_eq!(clone_frontier.roster_len(&group_text), Some(1));
        prop_assert!(!clone_frontier.is_authorized(&member_hex, &group_text));
    }
}
