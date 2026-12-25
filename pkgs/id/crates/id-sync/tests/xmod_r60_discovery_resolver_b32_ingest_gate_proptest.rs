//! Property-based tests for `id_sync::discovery_resolver` and
//! `id_sync::federation::slices::b32_ingest_gate`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-sync/src/discovery_resolver.rs`
//! - `pkgs/id/crates/id-sync/src/federation/slices/b32_ingest_gate.rs`
//!
//! Refs #4406.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

fn signed_for_world(
    key: &SigningKey,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: format!("world-{seq}"),
        description: "desc".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann)
        .map_err(failed("valid announcement must sign"))
}

proptest! {
    #[test]
    fn discovery_layer_order_and_display_invariants(reg_a in any::<[u8; 32]>(), reg_b in any::<[u8; 32]>()) {
        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < Layer::Registry(reg_a));
        prop_assert_eq!(Layer::Registry(reg_a).cmp(&Layer::Registry(reg_b)), reg_a.cmp(&reg_b));
        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");
        prop_assert!(Layer::Registry(reg_a).to_string().starts_with("registry "));
    }

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        key_bytes in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        invite_seq in 1_u64..1_000_u64,
        pkarr_seq in 1_u64..1_000_u64,
        reg_seq in 1_u64..1_000_u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let world_id = key.verifying_key().to_bytes();
        let now = 50_000_u64;

        let offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(signed_for_world(&key, reg_seq, 40_000, 80_000)?)),
            (Layer::Pkarr, Offer::Announcement(signed_for_world(&key, pkarr_seq, 40_000, 80_000)?)),
            (Layer::Invite, Offer::Announcement(signed_for_world(&key, invite_seq, 40_000, 80_000)?)),
        ];

        let res = arbitrate(&world_id, offers, now).map_err(failed("valid offers must resolve"))?;
        let max_seq = invite_seq.max(pkarr_seq).max(reg_seq);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if invite_seq == max_seq {
            Layer::Invite
        } else if pkarr_seq == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.considered.len(), 3);
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn arbitrate_fails_when_all_offers_are_expired_or_absent(
        key_bytes in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq in 1_u64..1_000_u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let world_id = key.verifying_key().to_bytes();
        let expired = signed_for_world(&key, seq, 1_000, 2_000)?;
        let offers = vec![
            (Layer::Invite, Offer::Announcement(expired)),
            (Layer::Pkarr, Offer::Absent),
            (Layer::Registry(reg_key), Offer::Delisted("removed".to_owned())),
        ];
        prop_assert!(arbitrate(&world_id, offers, 3_000).is_err());
    }

    #[test]
    fn b32_freshness_window_saturating_bounds_never_overflow(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);
    }

    #[test]
    fn b32_ingest_gate_enforces_uniform_rules_across_all_ingress_paths(
        key_bytes in any::<[u8; 32]>(),
        path_idx in 0_usize..5_usize,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in any::<[u8; 32]>(),
        now in 1_000_u64..1_000_000_u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let mut scopes = BTreeSet::new();
        scopes.insert("world.alpha".to_owned());

        let auth = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes,
        };
        let window = FreshnessWindow {
            max_age: 120,
            max_future_skew: 30,
        };
        let mut gate = IngestGate::new(vec![auth], window);
        let path = IngressPath::ALL[path_idx];

        let env = sign_envelope(&key, "alice", "world.alpha", &payload, event_id, now);

        // Unsigned fails closed.
        let mut unsigned = env.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));
        prop_assert_eq!(gate.admitted_count(), 0);

        // Unauthorized scope fails closed.
        let wrong_scope = sign_envelope(&key, "alice", "world.beta", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &wrong_scope, now),
            Err(RejectReason::NotAuthorized {
                scope: "world.beta".to_owned(),
            })
        );

        // Stale and FutureSkew fail closed and classify as freshness errors.
        let stale_err = gate
            .admit(path, &env, now.saturating_add(121))
            .err().ok_or_else(|| TestCaseError::fail("stale envelope must be rejected"))?;
        prop_assert_eq!(stale_err.clone(), RejectReason::Stale);
        prop_assert!(stale_err.is_freshness_error());

        let future_err = gate
            .admit(path, &env, now.saturating_sub(31))
            .err().ok_or_else(|| TestCaseError::fail("future-skewed envelope must be rejected"))?;
        prop_assert_eq!(future_err.clone(), RejectReason::FutureSkew);
        prop_assert!(future_err.is_freshness_error());

        // First valid presentation is admitted regardless of IngressPath.
        let adm = gate.admit(path, &env, now).map_err(failed("valid signed envelope must be admitted"))?;
        prop_assert_eq!(adm.signer, "alice");
        prop_assert_eq!(adm.scope, "world.alpha");
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert_eq!(adm.path, path);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&env.payload_digest));

        // Second presentation on any path is rejected as Replay.
        let replay_err = gate
            .admit(IngressPath::ALL[(path_idx + 1) % 5], &env, now)
            .err().ok_or_else(|| TestCaseError::fail("duplicate event_id must be rejected as Replay"))?;
        prop_assert!(replay_err.is_replay());
    }
}

#[test]
fn ingress_path_all_labels_are_unique_and_non_empty() {
    let labels: BTreeSet<&str> = IngressPath::ALL.iter().map(|p| p.as_str()).collect();
    assert_eq!(labels.len(), IngressPath::ALL.len());
    assert!(labels.iter().all(|s| !s.is_empty()));
}
