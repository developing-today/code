//! Property-based and boundary tests for `id_sync::graph_frontier`.
//!
//! Covers fail-closed identifier parsing, dynamic membership add/remove synchronization
//! across cloned `GraphFrontier` handles, whitespace trimming behavior on group vs.
//! origin identifiers, unknown-group roster sizing, and observability cache invariants
//! (Refs #3796, Refs #13043).

use std::collections::BTreeSet;

use anyhow::Result;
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

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn author_key(key: &SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn origin_hex(key: &SigningKey) -> String {
    encode_hex(key.verifying_key().as_bytes())
}

fn individual(key: &SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author_key(key)))
}

fn sign_group_op(
    key: &SigningKey,
    seq: SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> Result<(Event, Vec<u8>)> {
    let body = encode_body(action)?;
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
    let event = sign(key, seq, backlink, Some(&body), ext)?;
    Ok((event, body))
}

fn open_shared_store() -> Result<(tempfile::TempDir, SharedEventStore<EventStore>)> {
    let dir = tempfile::tempdir()?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    Ok((dir, SharedEventStore::new(store)))
}

fn to_prop_err(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(format!("{err}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn dynamic_add_and_remove_members_match_resolved_roster_and_clones(
        admin_seed in 1_u8..=40,
        ops in prop::collection::vec((41_u8..=45, any::<bool>()), 1..=8),
    ) {
        let (_dir, shared) = open_shared_store().map_err(to_prop_err)?;
        let admin = signing_key(admin_seed);
        let create = GroupAction::Create {
            initial_members: vec![(individual(&admin), Access::manage())],
        };
        let (create_event, create_body) =
            sign_group_op(&admin, 0, None, Vec::new(), None, &create).map_err(to_prop_err)?;
        let group = create_event.id;
        shared
            .ingest(&create_event.bytes, Some(&create_body), 0)
            .map_err(to_prop_err)?;

        let frontier = GraphFrontier::new(shared.clone());
        let cloned = frontier.clone();
        let group_text = group.to_string();

        let mut expected_members = BTreeSet::new();
        expected_members.insert(admin_seed);
        let mut seq = 1;
        let mut prev_id = group;

        for (member_seed, want_present) in ops {
            let currently_present = expected_members.contains(&member_seed);
            if want_present && !currently_present {
                let member_key = signing_key(member_seed);
                let add = GroupAction::Add {
                    member: individual(&member_key),
                    access: Access::read(),
                };
                let (ev, body) = sign_group_op(
                    &admin,
                    seq,
                    Some(prev_id),
                    vec![prev_id],
                    Some(group),
                    &add,
                )
                .map_err(to_prop_err)?;
                shared.ingest(&ev.bytes, Some(&body), 0).map_err(to_prop_err)?;
                prev_id = ev.id;
                seq += 1;
                expected_members.insert(member_seed);
            } else if !want_present && currently_present {
                let member_key = signing_key(member_seed);
                let remove = GroupAction::Remove {
                    member: individual(&member_key),
                };
                let (ev, body) = sign_group_op(
                    &admin,
                    seq,
                    Some(prev_id),
                    vec![prev_id],
                    Some(group),
                    &remove,
                )
                .map_err(to_prop_err)?;
                shared.ingest(&ev.bytes, Some(&body), 0).map_err(to_prop_err)?;
                prev_id = ev.id;
                seq += 1;
                expected_members.remove(&member_seed);
            }

            prop_assert_eq!(frontier.roster_len(&group_text), Some(expected_members.len()));
            prop_assert_eq!(cloned.roster_len(&group_text), Some(expected_members.len()));

            for candidate in [admin_seed, 41, 42, 43, 44, 45, 99] {
                let cand_origin = origin_hex(&signing_key(candidate));
                let should_authorize = expected_members.contains(&candidate);
                prop_assert_eq!(
                    frontier.is_authorized(&cand_origin, &group_text),
                    should_authorize
                );
                prop_assert_eq!(
                    cloned.is_authorized(&cand_origin, &group_text),
                    should_authorize
                );
            }

            prop_assert!(frontier.roster_cache_entries() >= 1);
            prop_assert!(frontier.roster_cache_payload_bytes() > 0);
        }
    }

    #[test]
    fn malformed_origin_and_group_inputs_fail_closed(
        bad_origins in prop::collection::vec("[^0-9a-fA-F]{1,16}|[0-9a-f]{0,63}|[0-9a-f]{65,80}", 1..=8),
        bad_groups in prop::collection::vec("[^0-9a-fA-F]{1,16}|[0-9a-f]{0,63}|[0-9a-f]{65,80}", 1..=8),
        valid_seed in 1_u8..=200,
    ) {
        let (_dir, shared) = open_shared_store().map_err(to_prop_err)?;
        let frontier = GraphFrontier::new(shared);
        let valid_origin = origin_hex(&signing_key(valid_seed));
        let valid_group = Hash::digest([valid_seed; 4]).to_string();

        for bad_origin in &bad_origins {
            prop_assert!(!frontier.is_authorized(bad_origin, &valid_group));
        }
        for bad_group in &bad_groups {
            prop_assert!(!frontier.is_authorized(&valid_origin, bad_group));
            prop_assert_eq!(frontier.roster_len(bad_group), None);
        }
    }

    #[test]
    fn group_whitespace_is_trimmed_while_origin_whitespace_fails_closed(
        seed in 1_u8..=200,
        pad_left in "[ \t\n]{1,4}",
        pad_right in "[ \t\n]{1,4}",
    ) {
        let (_dir, shared) = open_shared_store().map_err(to_prop_err)?;
        let admin = signing_key(seed);
        let create = GroupAction::Create {
            initial_members: vec![(individual(&admin), Access::manage())],
        };
        let (create_event, create_body) =
            sign_group_op(&admin, 0, None, Vec::new(), None, &create).map_err(to_prop_err)?;
        let group_text = create_event.id.to_string();
        shared
            .ingest(&create_event.bytes, Some(&create_body), 0)
            .map_err(to_prop_err)?;

        let frontier = GraphFrontier::new(shared);
        let origin = origin_hex(&admin);
        let padded_group = format!("{pad_left}{group_text}{pad_right}");
        let padded_origin = format!("{pad_left}{origin}{pad_right}");

        prop_assert_eq!(frontier.roster_len(&padded_group), Some(1));
        prop_assert!(frontier.is_authorized(&origin, &padded_group));
        prop_assert!(!frontier.is_authorized(&padded_origin, &group_text));
    }

    #[test]
    fn unknown_valid_hashes_report_zero_roster_len_and_refuse_origins(
        digests in prop::collection::vec(any::<[u8; 32]>(), 1..=8),
        seed in 1_u8..=250,
    ) {
        let (_dir, shared) = open_shared_store().map_err(to_prop_err)?;
        let frontier = GraphFrontier::new(shared);
        let origin = origin_hex(&signing_key(seed));

        for bytes in digests {
            let group_text = Hash::digest(bytes).to_string();
            prop_assert_eq!(frontier.roster_len(&group_text), Some(0));
            prop_assert!(!frontier.is_authorized(&origin, &group_text));
        }
    }
}

#[test]
fn empty_store_observability_starts_at_zero_and_rejects_empty_inputs() -> Result<()> {
    let (_dir, shared) = open_shared_store()?;
    let frontier = GraphFrontier::new(shared);
    assert_eq!(frontier.roster_cache_entries(), 0);
    assert_eq!(frontier.roster_cache_payload_bytes(), 0);
    assert_eq!(frontier.roster_len(""), None);
    assert_eq!(frontier.roster_len("   "), None);
    assert!(!frontier.is_authorized("", ""));
    Ok(())
}

#[test]
fn leading_plus_and_wrong_length_origins_fail_closed() -> Result<()> {
    let (_dir, shared) = open_shared_store()?;
    let admin = signing_key(12);
    let create = GroupAction::Create {
        initial_members: vec![(individual(&admin), Access::manage())],
    };
    let (create_event, create_body) =
        sign_group_op(&admin, 0, None, Vec::new(), None, &create)?;
    let group_text = create_event.id.to_string();
    shared.ingest(&create_event.bytes, Some(&create_body), 0)?;

    let frontier = GraphFrontier::new(shared);
    let origin = origin_hex(&admin);
    let plus_origin = format!("+{}", &origin[1..]);
    let short_origin = &origin[..62];
    let long_origin = format!("{origin}00");

    assert!(frontier.is_authorized(&origin, &group_text));
    assert!(!frontier.is_authorized(&plus_origin, &group_text));
    assert!(!frontier.is_authorized(short_origin, &group_text));
    assert!(!frontier.is_authorized(&long_origin, &group_text));
    Ok(())
}

#[test]
fn uppercase_origin_hex_matches_resolved_member() -> Result<()> {
    let (_dir, shared) = open_shared_store()?;
    let admin = signing_key(27);
    let create = GroupAction::Create {
        initial_members: vec![(individual(&admin), Access::manage())],
    };
    let (create_event, create_body) =
        sign_group_op(&admin, 0, None, Vec::new(), None, &create)?;
    let group_text = create_event.id.to_string();
    shared.ingest(&create_event.bytes, Some(&create_body), 0)?;

    let frontier = GraphFrontier::new(shared);
    let upper_origin = origin_hex(&admin).to_ascii_uppercase();
    assert!(frontier.is_authorized(&upper_origin, &group_text));
    Ok(())
}
