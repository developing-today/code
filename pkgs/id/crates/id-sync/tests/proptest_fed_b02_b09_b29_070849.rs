#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `federation::slices::b02_key_revocation`,
//! `federation::slices::b09_anti_entropy`, and `federation::slices::b29_receipt_contradiction`.
//! Refs #4406, #20785.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence, RevocationError,
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, RecipientSet, sign_commitment,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b02_revocation_interval_and_registry_quarantine_flag_partition(
        key in any::<[u8; 32]>(),
        t_prior in 10u64..100,
        t_effective in 100u64..200,
        t_suspect in 200u64..300,
        t_until in 300u64..400,
    ) {
        let mut reg = RevocationRegistry::new();
        reg.admit("r-prior".to_owned(), key, "p1".to_owned(), t_prior, 1, None, b"a".to_vec())
            .unwrap();
        reg.admit("r-suspect".to_owned(), key, "p1".to_owned(), t_suspect, 1, None, b"b".to_vec())
            .unwrap();

        // Inverted interval is rejected.
        let inverted = RevocationRecord {
            record_id: "bad-inv".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: t_until,
            effective_until: Some(t_effective),
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_until,
        };
        prop_assert!(!inverted.interval_valid());
        prop_assert!(matches!(
            reg.apply_revocation(inverted),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected Err");

        // Valid bounded revocation covers [t_effective, t_until).
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: t_effective,
            effective_until: Some(t_until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_suspect + 1,
        };
        prop_assert!(rev.interval_valid());
        prop_assert!(!rev.covers(t_prior));
        prop_assert!(rev.covers(t_effective));
        prop_assert!(rev.covers(t_suspect));
        prop_assert!(!rev.covers(t_until));

        let affected = reg.apply_revocation(rev).unwrap();
        prop_assert_eq!(affected, vec!["r-prior".to_owned(), "r-suspect".to_owned()]);

        let prior_rec = reg.find_record("r-prior").unwrap();
        let suspect_rec = reg.find_record("r-suspect").unwrap();
        prop_assert!(matches!(prior_rec.status, RecordStatus::Flagged { .. }), "expected Flagged");
        prop_assert_eq!(prior_rec.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert!(!suspect_rec.status.is_releasable());

        // Inside interval is denied; at t_until (exclusive end) is allowed again.
        prop_assert_eq!(
            reg.admission_decision(&key, "p1", t_suspect),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(reg.admission_decision(&key, "p1", t_until), Decision::Allow);

        // Witness covering t_prior clears r-prior to Valid.
        reg.revalidate(
            "r-prior",
            &RevalidationEvidence::WitnessedGoodThrough { through: t_prior },
            t_suspect + 5,
        )
        .unwrap();
        prop_assert_eq!(
            reg.find_record("r-prior").unwrap().status.historical_validity(),
            HistoricalValidity::Valid
        );
    }

    #[test]
    fn b09_inventory_divergence_is_symmetric_and_exact(
        obj1 in any::<[u8; 32]>(),
        obj2 in any::<[u8; 32]>(),
        set_a in proptest::collection::btree_set(any::<[u8; 32]>(), 0..6),
        set_b in proptest::collection::btree_set(any::<[u8; 32]>(), 0..6),
    ) {
        prop_assume!(obj1 != obj2);
        let mut map_local = BTreeMap::new();
        map_local.insert(obj1, set_a.clone());
        map_local.insert(obj2, set_a.clone());

        let mut map_remote = BTreeMap::new();
        map_remote.insert(obj1, set_a.clone());
        map_remote.insert(obj2, set_b.clone());

        let local = Inventory::from_object_versions(map_local);
        let remote = Inventory::from_object_versions(map_remote);

        // Identical inventory has zero divergence.
        prop_assert!(divergence(&local, &local).is_empty());

        // Digest equality matches set equality for obj2.
        prop_assert_eq!(
            object_digest(&obj2, &set_a) == object_digest(&obj2, &set_b),
            set_a == set_b
        );

        let d_lr = diverged_objects(&local.summary(), &remote.summary());
        let d_rl = diverged_objects(&remote.summary(), &local.summary());
        prop_assert_eq!(&d_lr, &d_rl);

        let divs = divergence(&local, &remote);
        if set_a == set_b {
            prop_assert!(divs.is_empty());
        } else {
            prop_assert_eq!(divs.len(), 1);
            prop_assert_eq!(divs[0].object_id, obj2);
            let exp_missing_local: Vec<[u8; 32]> = set_b.difference(&set_a).copied().collect();
            let exp_missing_remote: Vec<[u8; 32]> = set_a.difference(&set_b).copied().collect();
            prop_assert_eq!(&divs[0].missing_local, &exp_missing_local);
            prop_assert_eq!(&divs[0].missing_remote, &exp_missing_remote);
        }
    }

    #[test]
    fn b29_recipient_set_root_is_permutation_and_duplicate_invariant(
        key_seed in any::<[u8; 32]>(),
        keys in proptest::collection::vec(any::<[u8; 32]>(), 1..8),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
    ) {
        let mut rev_keys = keys.clone();
        rev_keys.reverse();
        let mut dup_keys = keys.clone();
        dup_keys.push(keys[0]);

        let s1 = RecipientSet::Exact(keys.clone());
        let s2 = RecipientSet::Exact(rev_keys);
        let s3 = RecipientSet::Exact(dup_keys);

        prop_assert_eq!(s1.root(), s2.root());
        prop_assert_eq!(s1.root(), s3.root());
        for k in &keys {
            prop_assert!(s1.contains(k));
        }

        let signing = SigningKey::from_bytes(&key_seed);
        let body_a = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: s1,
            scope: "scope/main".to_owned(),
            policy_digest: [0x11; 32],
            authorization: [0x22; 32],
            issued_at: 100,
            valid_from: 100,
            valid_until: 200,
            retention_policy: [0x22; 32],
            retention_expires: 1_000,
            signer: "signer-1".to_owned(),
            signer_key: signing.verifying_key().to_bytes(),
        };
        let body_b = CommitmentBody {
            recipients: s2,
            ..body_a.clone()
        };
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
        prop_assert_eq!(
            sign_commitment(&body_a, &signing).signature,
            sign_commitment(&body_b, &signing).signature
        );
    }
}
