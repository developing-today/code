//! Property-based tests for federation slice `b06_rejection_events`.

use std::collections::BTreeSet;

use id_sync::federation::slices::b06_rejection_events::{
    GENESIS, ObservedGate, REASON_CLASSES, has_ambiguous_key_bindings, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, SignerAuthorization};
use proptest::prelude::*;

proptest! {
    #[test]
    fn policy_digest_is_order_invariant_across_signers(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        id_a in "[a-z0-9_-]{1,16}",
        id_b in "[a-z0-9_-]{1,16}",
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let mut scopes_a = BTreeSet::new();
        scopes_a.insert("scope-a".to_owned());
        let mut scopes_b = BTreeSet::new();
        scopes_b.insert("scope-b".to_owned());

        let sa = SignerAuthorization {
            identity: id_a,
            verifying_key: key_a,
            scopes: scopes_a,
        };
        let sb = SignerAuthorization {
            identity: id_b,
            verifying_key: key_b,
            scopes: scopes_b,
        };
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };

        let d1 = policy_digest(&[sa.clone(), sb.clone()], freshness);
        let d2 = policy_digest(&[sb, sa], freshness);
        prop_assert_eq!(d1, d2);
    }

    #[test]
    fn observed_gate_starts_empty_with_genesis_head(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let gate = ObservedGate::new(Vec::new(), freshness);
        prop_assert!(!gate.export_enabled());
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().len(), 0);
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert!(gate.log().verify_chain().is_ok());
        prop_assert_eq!(gate.policy_digest(), policy_digest(&[], freshness));
    }

    #[test]
    fn distinct_key_and_identity_pair_is_not_ambiguous(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(key_a != key_b);
        let signers = vec![
            SignerAuthorization {
                identity: "alice".to_owned(),
                verifying_key: key_a,
                scopes: BTreeSet::new(),
            },
            SignerAuthorization {
                identity: "bob".to_owned(),
                verifying_key: key_b,
                scopes: BTreeSet::new(),
            },
        ];
        prop_assert!(!has_ambiguous_key_bindings(&signers));
    }
}

#[test]
fn reason_classes_are_unique_and_empty_chain_verifies() {
    let unique: BTreeSet<&str> = REASON_CLASSES.into_iter().collect();
    assert_eq!(unique.len(), REASON_CLASSES.len());
    assert_eq!(GENESIS, [0u8; 32]);
    assert!(verify_chain(&[]).is_ok());
}
