//! Spec-derived test table: Signed Namespace Delegations (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/namespace_delegation.rs`.
//!
//! - `NamespaceDelegation::new` validates the Ed25519 `delegate_key`, prefix
//!   components, and `lease_expires_at`, and `payload_bytes`/`from_payload`
//!   round-trips canonical CBOR losslessly.
//! - `sign` and `open` verify `NAMESPACE_DELEGATION_DOMAIN`
//!   (`id/ns-delegation`), `NAMESPACE_DELEGATION_SCHEMA` (`id.ns.delegation/v1`),
//!   and reject wrong domain/context with `WrongDomain`.
//! - `OpenedNamespaceDelegation::is_live(now)` is true iff `now < lease_expires_at`
//!   (or `<=` per exact boundary) and `renew` enforces liveness (`Expired`),
//!   strictly greater `lease_expires_at` (`LeaseNotExtended`), original
//!   delegator signer (`WrongSigner`), and `supersedes == Some(prev.id())`.
//!
//! Coverage statement: covers `NAMESPACE_DELEGATION_DOMAIN`,
//! `NAMESPACE_DELEGATION_SCHEMA`, `NamespaceDelegation::new`,
//! `payload_bytes`/`from_payload`, `sign`, `open`,
//! `OpenedNamespaceDelegation::is_live`, `renew`, and
//! `NamespaceDelegationError`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::BindingComparison;
use id_core::graph::namespace_delegation::{
    NAMESPACE_DELEGATION_DOMAIN, NAMESPACE_DELEGATION_SCHEMA, NamespaceDelegation,
    NamespaceDelegationError, open,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::LogicalGraphId;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn delegation_cbor_sign_open_and_wrong_domain_table() {
    assert_eq!(NAMESPACE_DELEGATION_DOMAIN, "id/ns-delegation");
    assert_eq!(NAMESPACE_DELEGATION_SCHEMA, "id.ns.delegation/v1");

    let delegator = key(1);
    let delegate = key(2);
    let ns = LogicalGraphId::new([0x33; 32]);
    let dispatch = ProfileDispatch::default();

    let del = NamespaceDelegation::new(
        ns,
        vec!["docs".to_owned(), "guides".to_owned()],
        BindingComparison::CaseInsensitive,
        delegate.verifying_key().to_bytes(),
        1_000,
        None,
    )
    .unwrap();

    let payload = del.payload_bytes().unwrap();
    assert_eq!(NamespaceDelegation::from_payload(&payload).unwrap(), del);

    let opened = del.sign("owner", &delegator).unwrap();
    assert_eq!(opened.delegation(), &del);
    assert_eq!(opened.envelope().body.domain, NAMESPACE_DELEGATION_DOMAIN);

    let reopened = open(opened.envelope().clone(), &dispatch).unwrap();
    assert_eq!(reopened.id(), opened.id());
    assert_eq!(reopened.delegation(), &del);

    // Wrong domain rejected
    let mut bad_env = opened.envelope().clone();
    bad_env.body.domain = "id/other".to_owned();
    assert_eq!(
        open(bad_env, &dispatch),
        Err(NamespaceDelegationError::WrongDomain)
    );
}

#[test]
fn delegation_liveness_and_renewal_guards_table() {
    let delegator = key(3);
    let rogue = key(4);
    let delegate = key(5);
    let ns = LogicalGraphId::new([0x44; 32]);

    let del = NamespaceDelegation::new(
        ns,
        vec!["team".to_owned()],
        BindingComparison::Exact,
        delegate.verifying_key().to_bytes(),
        500,
        None,
    )
    .unwrap();
    let opened = del.sign("owner", &delegator).unwrap();

    assert!(opened.is_live(499));
    assert!(!opened.is_live(501));

    // Renewing after expiry fails with Expired
    assert!(matches!(
        opened.renew(600, 1_000, "owner", &delegator),
        Err(NamespaceDelegationError::Expired {
            expires_at: 500,
            now: 600
        })
    ));

    // Renewing without strictly extending lease fails with LeaseNotExtended
    assert_eq!(
        opened.renew(400, 500, "owner", &delegator),
        Err(NamespaceDelegationError::LeaseNotExtended)
    );
    assert_eq!(
        opened.renew(400, 450, "owner", &delegator),
        Err(NamespaceDelegationError::LeaseNotExtended)
    );

    // Renewing with a different signer fails with WrongSigner
    assert_eq!(
        opened.renew(400, 900, "rogue", &rogue),
        Err(NamespaceDelegationError::WrongSigner)
    );

    // Valid renewal chains supersedes and extends lease
    let renewed = opened.renew(400, 900, "owner", &delegator).unwrap();
    assert_eq!(renewed.delegation().supersedes, Some(opened.id()));
    assert_eq!(renewed.delegation().lease_expires_at, 900);
    assert_eq!(renewed.envelope().body.predecessor, Some(opened.id()));
}
