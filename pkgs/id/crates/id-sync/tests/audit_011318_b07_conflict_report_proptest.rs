//! Property-based audit tests for `federation::slices::b07_conflict_report`
//! (Refs #10248, Refs #4406).
//!
//! Verifies `VersionHeader` canonical encode/decode round-trips and malformed
//! input rejection, `conflict_key` order/duplication invariance, order-invariant
//! `policy_digest` sensitivity to retention, divergence report-first and
//! explicit resolution lifecycle, silent-merge refusal, out-of-order parent
//! holding/draining, and retention expiry protection for open reports.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy, VersionHeader,
    conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn bumped_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    if let Some(first) = seed.first_mut() {
        *first = first.wrapping_add(bump);
    }
    seed
}

fn sign_version(
    sk: &SigningKey,
    signer: &str,
    scope: &str,
    event_id: [u8; 32],
    issued_at: u64,
    header: &VersionHeader,
) -> Envelope {
    let payload = header.encode();
    let mut env = Envelope {
        signer: String::from(signer),
        verifying_key: sk.verifying_key().to_bytes(),
        signature: None,
        scope: String::from(scope),
        payload_digest: payload_digest(&payload),
        payload,
        event_id,
        issued_at,
    };
    let sig = sk.sign(&env.preimage()).to_bytes();
    env.signature = Some(sig);
    env
}

proptest! {
    #[test]
    fn prop_version_header_encode_decode_roundtrip_and_canonical_parent_sorting(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded);
        let expected_parents: Vec<[u8; 32]> =
            parents.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        prop_assert_eq!(
            decoded,
            Some(VersionHeader {
                object_id,
                resolves,
                parents: expected_parents,
                body,
            })
        );
    }

    #[test]
    fn prop_version_header_decode_rejects_bad_domain_tag_truncation_or_unsorted_parents(
        object_id in any::<[u8; 32]>(),
        p_hi in any::<[u8; 32]>(),
        bad_tag in 2u8..=255u8,
    ) {
        let valid = VersionHeader {
            object_id,
            resolves: None,
            parents: Vec::new(),
            body: vec![1, 2, 3],
        }
        .encode();

        let mut wrong_domain = valid.clone();
        if let Some(first) = wrong_domain.first_mut() {
            *first ^= 0xFF;
        }
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        let mut wrong_tag = valid.clone();
        let tag_pos = 22usize.saturating_add(32);
        if let Some(slot) = wrong_tag.get_mut(tag_pos) {
            *slot = bad_tag;
        }
        prop_assert_eq!(VersionHeader::decode(&wrong_tag), None);

        let truncated = valid.get(..10).unwrap_or(&[]);
        prop_assert_eq!(VersionHeader::decode(truncated), None);

        let mut unsorted = Vec::new();
        unsorted.extend_from_slice(b"id-sync/b07-version/v1");
        unsorted.extend_from_slice(&object_id);
        unsorted.push(0);
        unsorted.extend_from_slice(&2u32.to_be_bytes());
        unsorted.extend_from_slice(&p_hi);
        unsorted.extend_from_slice(&p_hi);
        prop_assert_eq!(VersionHeader::decode(&unsorted), None);
    }

    #[test]
    fn prop_conflict_key_is_order_and_duplicate_invariant(
        ids in prop::collection::vec(any::<[u8; 32]>(), 0..10),
    ) {
        let mut rev_dup = ids.clone();
        rev_dup.reverse();
        rev_dup.extend(ids.iter().copied());
        prop_assert_eq!(conflict_key(&ids), conflict_key(&rev_dup));
    }

    #[test]
    fn prop_policy_digest_is_order_invariant_and_sensitive_to_retention(
        seed in any::<[u8; 32]>(),
        max_age in 0u64..10_000u64,
        max_future_skew in 0u64..10_000u64,
        retain_a in 0u64..10_000u64,
    ) {
        let (_, k1) = make_key(seed);
        let (_, k2) = make_key(bumped_seed(seed, 1));
        let list_a = vec![
            SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: k1,
                scopes: BTreeSet::new(),
            },
            SignerAuthorization {
                identity: String::from("bob"),
                verifying_key: k2,
                scopes: BTreeSet::new(),
            },
        ];
        let mut list_b = list_a.clone();
        list_b.reverse();

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let ret_a = RetentionPolicy {
            retain_for: retain_a,
        };
        let ret_b = RetentionPolicy {
            retain_for: retain_a.saturating_add(1),
        };
        prop_assert_eq!(
            policy_digest(&list_a, window, ret_a),
            policy_digest(&list_b, window, ret_a)
        );
        prop_assert_ne!(
            policy_digest(&list_a, window, ret_a),
            policy_digest(&list_a, window, ret_b)
        );
    }

    #[test]
    fn prop_concurrent_versions_open_report_and_named_merge_resolves_cleanly(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..32),
        body_b in prop::collection::vec(any::<u8>(), 1..32),
        now in 100u64..10_000u64,
    ) {
        let (sk, vk) = make_key(seed);
        let mut scopes = BTreeSet::new();
        scopes.insert(String::from("sync"));

        let mut store = ConflictStore::new(
            vec![SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 120,
                max_future_skew: 10,
            },
            RetentionPolicy { retain_for: 500 },
        );

        let e_base = [1u8; 32];
        let e_a = [2u8; 32];
        let e_b = [3u8; 32];
        let e_merge = [4u8; 32];

        let env_base = sign_version(
            &sk,
            "alice",
            "sync",
            e_base,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: vec![0],
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_base, "peer-a", now),
            Ok(IngestOutcome::Applied)
        );

        let env_a = sign_version(
            &sk,
            "alice",
            "sync",
            e_a,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_base],
                body: body_a,
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_a, "peer-a", now),
            Ok(IngestOutcome::Applied)
        );

        let env_b = sign_version(
            &sk,
            "alice",
            "sync",
            e_b,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_base],
                body: body_b,
            },
        );
        let conflict_res = store.ingest(IngressPath::Remote, &env_b, "peer-b", now);
        let report_id = match conflict_res {
            Ok(IngestOutcome::Conflict(rid)) => rid,
            other => {
                prop_assert!(false, "expected Conflict outcome, got {:?}", other);
                return Ok(());
            }
        };
        prop_assert!(store.is_diverged(&object_id));
        prop_assert_eq!(store.open_report(&object_id), Some(report_id));
        prop_assert_eq!(store.heads(&object_id), vec![e_a, e_b]);

        let ckey = match store.report(&report_id) {
            Some(stored) => {
                prop_assert_eq!(stored.status, ReportStatus::Open);
                prop_assert_eq!(stored.report.report_id(), report_id);
                prop_assert_eq!(stored.report.base.as_slice(), &[e_base]);
                stored.report.conflict_key()
            }
            None => {
                prop_assert!(false, "open report missing");
                return Ok(());
            }
        };

        let env_merge = sign_version(
            &sk,
            "alice",
            "sync",
            e_merge,
            now,
            &VersionHeader {
                object_id,
                resolves: Some(ckey),
                parents: vec![e_a, e_b],
                body: vec![7, 7],
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_merge, "peer-a", now.saturating_add(1)),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert!(!store.is_diverged(&object_id));
        prop_assert_eq!(store.heads(&object_id), vec![e_merge]);
        let summary = store.summary();
        prop_assert_eq!(summary.open_reports, 0);
        prop_assert_eq!(summary.resolved_reports, 1);
    }

    #[test]
    fn prop_silent_merge_without_conflict_key_is_refused_with_resolution_required(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        now in 100u64..10_000u64,
    ) {
        let (sk, vk) = make_key(seed);
        let mut scopes = BTreeSet::new();
        scopes.insert(String::from("sync"));

        let mut store = ConflictStore::new(
            vec![SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 120,
                max_future_skew: 10,
            },
            RetentionPolicy { retain_for: 500 },
        );

        let e_a = [10u8; 32];
        let e_b = [11u8; 32];
        let e_silent = [12u8; 32];

        let env_a = sign_version(
            &sk,
            "alice",
            "sync",
            e_a,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: vec![1],
            },
        );
        let env_b = sign_version(
            &sk,
            "alice",
            "sync",
            e_b,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: vec![2],
            },
        );
        prop_assert!(store.ingest(IngressPath::Local, &env_a, "p1", now).is_ok());
        prop_assert!(matches!(
            store.ingest(IngressPath::Remote, &env_b, "p2", now),
            Ok(IngestOutcome::Conflict(_))
        ));

        let env_silent = sign_version(
            &sk,
            "alice",
            "sync",
            e_silent,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_a, e_b],
                body: vec![3],
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env_silent, "p1", now),
            Err(IngestError::ResolutionRequired {
                key: conflict_key(&[e_a, e_b]),
            })
        );
        prop_assert!(store.is_diverged(&object_id));
    }

    #[test]
    fn prop_out_of_order_child_held_then_drained_and_expire_never_drops_open_report(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        now in 100u64..10_000u64,
        retain_for in 1u64..200u64,
    ) {
        let (sk, vk) = make_key(seed);
        let mut scopes = BTreeSet::new();
        scopes.insert(String::from("sync"));

        let mut store = ConflictStore::new(
            vec![SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 120,
                max_future_skew: 10,
            },
            RetentionPolicy { retain_for },
        );

        let e_parent = [20u8; 32];
        let e_child = [21u8; 32];
        let e_fork = [22u8; 32];

        let env_child = sign_version(
            &sk,
            "alice",
            "sync",
            e_child,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_parent],
                body: vec![2],
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_child, "p1", now),
            Ok(IngestOutcome::Held)
        );
        prop_assert!(store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 1);

        let env_parent = sign_version(
            &sk,
            "alice",
            "sync",
            e_parent,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: vec![1],
            },
        );
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env_parent, "p1", now),
            Ok(IngestOutcome::Applied)
        );
        prop_assert!(!store.is_held(&e_child));
        prop_assert_eq!(store.held_count(), 0);
        prop_assert_eq!(store.heads(&object_id), vec![e_child]);

        let env_fork = sign_version(
            &sk,
            "alice",
            "sync",
            e_fork,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: vec![e_parent],
                body: vec![3],
            },
        );
        prop_assert!(matches!(
            store.ingest(IngressPath::Remote, &env_fork, "p2", now),
            Ok(IngestOutcome::Conflict(_))
        ));

        let far_future = now.saturating_add(retain_for).saturating_add(1_000);
        prop_assert_eq!(store.expire(far_future), 0);
        prop_assert_eq!(store.open_report_count(), 1);
    }
}
