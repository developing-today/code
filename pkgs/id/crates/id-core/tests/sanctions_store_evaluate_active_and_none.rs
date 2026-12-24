#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::boundary::{EnforcementPoint, ListVersionRef};
use id_core::sanctions::{
    DecisionOutcome, ListSource, ListVersion, SanctionsBoundary, SanctionsEntry,
};
use id_core::sanctions_store::{ListStoreError, ListVersionStore, sign_list};

#[test]
fn evaluate_active_requires_active_version_and_stamps_version_ref() {
    let key = SigningKey::from_bytes(&[3u8; 32]);
    let vk = key.verifying_key();
    let boundary = SanctionsBoundary::new(
        String::from("op-list"),
        BTreeSet::from([EnforcementPoint::AccountCreation]),
        String::from("https://appeals.example.org"),
    )
    .unwrap();
    let empty = BTreeSet::new();
    let mut store = ListVersionStore::new();

    assert_eq!(
        store.evaluate_active(
            &boundary,
            EnforcementPoint::AccountCreation,
            Some("ZZ"),
            &empty,
            &empty,
            false,
            100,
        ),
        Err(ListStoreError::NoActiveVersion {
            id: String::from("op-list"),
        })
    );

    let mut list = ListVersion {
        id: String::from("op-list"),
        version: 1,
        source: ListSource::shipped(),
        effective_from: 100,
        effective_to: None,
        entries: vec![SanctionsEntry::Country {
            code: String::from("ZZ"),
        }],
        signature: String::new(),
    };
    list.signature = sign_list(&key, &list);
    store.stage(list).unwrap();
    store.validate("op-list", 1, &vk).unwrap();
    store.activate("op-list", 1, 100).unwrap();

    let decision = store
        .evaluate_active(
            &boundary,
            EnforcementPoint::AccountCreation,
            Some("ZZ"),
            &empty,
            &empty,
            false,
            150,
        )
        .unwrap();
    assert_eq!(decision.outcome, DecisionOutcome::Deny);
    assert_eq!(
        decision.list,
        ListVersionRef {
            id: String::from("op-list"),
            version: 1,
        }
    );
}
