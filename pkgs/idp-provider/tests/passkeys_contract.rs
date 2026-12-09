#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::passkeys::{
    BINDING_PATH, BINDING_STANDALONE, PasskeyStore, STATUS_ACTIVE, STATUS_REVOKED,
};

#[test]
fn passkey_store_constants_and_empty_not_found_contracts() {
    assert_ne!(BINDING_PATH, BINDING_STANDALONE);
    assert_ne!(STATUS_ACTIVE, STATUS_REVOKED);

    let store = PasskeyStore::open(None).unwrap();
    assert!(store.list_for_account("acct-missing").unwrap().is_empty());
    assert!(store.credential("cred-missing").unwrap().is_none());
    assert!(!store.revoke("cred-missing", "actor").unwrap());
    assert!(!store.rename("cred-missing", "laptop", "actor").unwrap());
    assert!(store.events().unwrap().is_empty());
}
