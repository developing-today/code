#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::identities::{
    ENROLLED_ACCOUNT_ROLES, IdentityStore, PROFILE_ATTRIBUTES, enrolled_account_id,
};

#[test]
fn identity_store_enrolls_and_resolves_by_identity_and_email() {
    assert!(!ENROLLED_ACCOUNT_ROLES.is_empty());
    assert!(!PROFILE_ATTRIBUTES.is_empty());

    let id1 = enrolled_account_id("github", "octocat");
    let id2 = enrolled_account_id("github", "octocat");
    let id_other = enrolled_account_id("google", "octocat");
    assert_eq!(id1, id2);
    assert_ne!(id1, id_other);

    let store = IdentityStore::open(None).unwrap();
    let enrolled = store
        .enroll_with_email("github", "octocat", Some("octo@example.com"))
        .unwrap();
    assert_eq!(enrolled.account_id, id1);

    assert_eq!(
        store.account_id_for("github", "octocat").unwrap().as_deref(),
        Some(id1.as_str())
    );
    assert_eq!(
        store.account_id_for_email("octo@example.com").unwrap().as_deref(),
        Some(id1.as_str())
    );
    assert!(store.account(&id1).unwrap().is_some());
    assert!(store.status("github", "octocat").unwrap().is_some());

    // Enrolling a second distinct identity creates a separate account.
    let second = store.enroll("google", "bob").unwrap();
    assert_ne!(second.account_id, id1);
}
