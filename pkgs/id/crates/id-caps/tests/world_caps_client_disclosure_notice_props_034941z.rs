#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `world_caps::client`,
//! `cap_disclosure`, and `cap_notice` (run `20261223-034941z`).

use std::collections::BTreeSet;

use id_caps::cap_class::CLASS_CHAT_READ;
use id_caps::cap_diff::{CapDiff, compare};
use id_caps::cap_disclosure::{
    CapabilityDisclosure, DisclosureError, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
    ReleaseDisclosureError,
};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, PROVIDER_REGISTRY,
    ProviderSide,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every entry in `CLIENT_CATALOG_ENTRIES` lives under `client.`, executes on
    /// `ProviderSide::Client`, is excluded from default ceilings, and has no
    /// side-contract violation.
    #[test]
    fn world_caps_client_catalog_entries_satisfy_side_contract(
        idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let entry = &CLIENT_CATALOG_ENTRIES[idx];
        prop_assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        prop_assert_eq!(entry.side, ProviderSide::Client);
        prop_assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        prop_assert_eq!(entry.side_contract_violation(), None);
        prop_assert!(PROVIDER_REGISTRY.get(entry.name).is_some());
    }

    /// `CapabilityDisclosure::from_scan` and `ReleaseCapabilityDisclosure::from_bound_scan`
    /// accept valid catalog sets when no scan is supplied and reject unknown names
    /// deterministically.
    #[test]
    fn cap_disclosure_validates_catalog_and_rejects_unknown_names(
        release_hash in any::<[u8; 32]>(),
        program_hash in any::<[u8; 32]>(),
        include_chat in any::<bool>(),
        unknown_slug in "[a-z]{4,10}",
    ) {
        let mut valid = BTreeSet::new();
        valid.insert("world.info".to_owned());
        if include_chat {
            valid.insert("chat.say".to_owned());
        }

        let disc = CapabilityDisclosure::from_scan(valid.clone(), None).unwrap();
        prop_assert_eq!(disc.requested_not_observed(), None);

        let target = ReleaseAuditTarget {
            release: release_hash,
            program: program_hash,
        };
        let rel_disc =
            ReleaseCapabilityDisclosure::from_bound_scan(target.clone(), valid.clone(), None);
        prop_assert!(rel_disc.is_ok());

        let bad_name = format!("bogus.{unknown_slug}");
        let mut with_unknown = valid;
        with_unknown.insert(bad_name.clone());

        let err = CapabilityDisclosure::from_scan(with_unknown.clone(), None).unwrap_err();
        prop_assert!(matches!(err, DisclosureError::UnknownRequested(ref s) if s.contains(&bad_name)));

        let rel_err =
            ReleaseCapabilityDisclosure::from_bound_scan(target, with_unknown, None).unwrap_err();
        prop_assert!(matches!(
            rel_err,
            ReleaseDisclosureError::Disclosure(DisclosureError::UnknownRequested(ref s))
                if s.contains(&bad_name)
        ));
    }

    /// `cap_notice` policy honesty line, uncomputable prompt invariants, and
    /// `apply_choice` semantics across `ConnectOnce`, `ConnectAndRemember`, and
    /// `DontConnect`.
    #[test]
    fn cap_notice_policy_honesty_and_apply_choice_invariants(
        world_suffix in "[a-z0-9-]{2,12}",
        grant_on_use in any::<bool>(),
    ) {
        let world_name = format!("world-{world_suffix}");
        let policy = if grant_on_use { "grant-on-use" } else { "deny" };

        if grant_on_use {
            prop_assert_eq!(honesty_line_for_policy(policy), Some(GRANT_ON_USE_HONESTY_LINE));
        } else {
            prop_assert_eq!(honesty_line_for_policy(policy), None);
        }

        let uncomp = uncomputable_notice(&world_name, policy);
        prop_assert!(uncomp.should_prompt());
        prop_assert_eq!(uncomp.grant_on_use, grant_on_use);

        let mut declared = BTreeSet::new();
        declared.insert("chat.read".to_owned());
        let optional = BTreeSet::new();
        let mut load_bearing = BTreeSet::new();
        load_bearing.insert(CLASS_CHAT_READ);

        let empty_base = BTreeSet::new();
        let mut new_refs = BTreeSet::new();
        new_refs.insert(CLASS_CHAT_READ);
        let diff: CapDiff = compare(&empty_base, &new_refs);

        let notice = notice_for_diff(
            &world_name,
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &load_bearing,
            &diff,
            &[],
            policy,
        );

        let mut new_owned = BTreeSet::new();
        new_owned.insert(CLASS_CHAT_READ.to_owned());
        let no_denied = BTreeSet::new();

        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_owned, &no_denied);
        prop_assert!(!dont.connects);
        prop_assert_eq!(dont.remembered, None);

        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_owned, &no_denied);
        prop_assert!(once.connects);
        prop_assert_eq!(once.remembered, None);

        let rem = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_owned, &no_denied);
        prop_assert!(rem.connects);
        prop_assert_eq!(rem.remembered, Some(new_owned));
    }
}
