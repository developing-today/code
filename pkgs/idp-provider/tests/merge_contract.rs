#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::merge::{MERGE_ACTOR, MERGE_OFFER_TTL_SECS, MergeOfferStore};

#[test]
fn merge_offer_store_lifecycle_open_claim_restore_and_take() {
    assert!(!MERGE_ACTOR.is_empty());
    assert!(MERGE_OFFER_TTL_SECS > 0);

    let store = MergeOfferStore::new();
    let offer = store.open("primary-acct", "github:primary");
    assert_eq!(offer.primary_account_id, "primary-acct");
    assert!(offer.secondary_account_id.is_none());

    let fetched = store.get(&offer.id).unwrap();
    assert_eq!(fetched.id, offer.id);
    assert_eq!(store.for_account("primary-acct").len(), 1);

    let claimed = store
        .claim(&offer.id, "secondary-acct", "google:secondary")
        .unwrap();
    assert_eq!(
        claimed.secondary_account_id.as_deref(),
        Some("secondary-acct")
    );

    let taken = store.take(&offer.id).unwrap();
    assert_eq!(taken.id, offer.id);
    assert!(store.get(&offer.id).is_none());

    store.restore(taken);
    assert!(store.get(&offer.id).is_some());
}
