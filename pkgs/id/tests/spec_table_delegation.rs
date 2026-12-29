#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::delegation`.
//!
//! Covers delegation domain/profile constants, `Profile::INITIAL`,
//! `Permissions` bitmask construction and coverage lattice, and `Scope`
//! canonical prefix deduplication, path matching, and containment.

use id_core::graph::delegation::{
    DELEGATION_PROFILE, DelegationError, GRANT_DOMAIN, ID_PROFILE, MAX_NONCE_BYTES,
    MAX_SCOPE_PREFIXES, PAYLOAD_VERSION, Permission, Permissions, Profile, REVOCATION_DOMAIN,
    Scope, TRANSFER_ACCEPT_DOMAIN, TRANSFER_OFFER_DOMAIN, TRANSFER_PURPOSE,
};
use id_core::graph::term::Term;
use id_core::id_shape::HashProfile;

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

#[test]
fn spec_table_constants_and_initial_profile() {
    assert_eq!(GRANT_DOMAIN, "id/delegation-grant");
    assert_eq!(REVOCATION_DOMAIN, "id/delegation-revocation");
    assert_eq!(TRANSFER_OFFER_DOMAIN, "id/space-transfer-offer");
    assert_eq!(TRANSFER_ACCEPT_DOMAIN, "id/space-transfer-accept");
    assert_eq!(TRANSFER_PURPOSE, "id/space-transfer");
    assert_eq!(DELEGATION_PROFILE, "delegation/v1");
    assert_eq!(PAYLOAD_VERSION, 1);
    assert_eq!(MAX_NONCE_BYTES, 64);
    assert_eq!(MAX_SCOPE_PREFIXES, 64);
    assert_eq!(ID_PROFILE, HashProfile::RawBlake3_256);

    assert_eq!(Profile::INITIAL.max_depth, 16);
    assert_eq!(Profile::INITIAL.clock_skew_secs, 300);
    assert_eq!(Profile::INITIAL.max_revocation_staleness_secs, 24 * 60 * 60);
}

#[test]
fn spec_table_permissions_bitmask_and_coverage() {
    assert_eq!(Permissions::ALL_BITS, 31);
    assert_eq!(Permissions::default().bits(), 0);

    let rw = Permissions::of(&[Permission::Read, Permission::Append]);
    assert!(rw.has(Permission::Read));
    assert!(rw.has(Permission::Append));
    assert!(!rw.has(Permission::Edit));
    assert!(!rw.has(Permission::Moderate));
    assert!(!rw.has(Permission::Delegate));

    let read_only = Permissions::of(&[Permission::Read]);
    assert!(rw.covers(read_only));
    assert!(!read_only.covers(rw));

    let all = Permissions::from_bits(Permissions::ALL_BITS).unwrap();
    assert!(all.covers(rw));
    assert!(all.has(Permission::Delegate));

    for bad_bits in [32_u8, 64, 128, 255] {
        assert!(
            matches!(
                Permissions::from_bits(bad_bits),
                Err(DelegationError::Malformed(_))
            ),
            "bits {bad_bits}"
        );
    }
}

#[test]
fn spec_table_scope_dedup_coverage_and_limits() {
    let p_a = vec![term("space"), term("alpha")];
    let p_b = vec![term("space"), term("beta")];
    let p_root = vec![term("space")];

    let deduped = Scope::new(vec![p_b.clone(), p_a.clone(), p_b.clone()]).unwrap();
    assert_eq!(deduped.prefixes().len(), 2);

    assert!(deduped.covers_path(&[term("space"), term("alpha"), term("doc")]));
    assert!(!deduped.covers_path(&[term("space"), term("gamma")]));

    let wider = Scope::new(vec![p_root]).unwrap();
    assert!(wider.contains(&deduped));
    assert!(!deduped.contains(&wider));

    let wildcard = Scope::new(vec![Vec::new()]).unwrap();
    assert!(wildcard.covers_path(&[term("anything")]));
    assert!(wildcard.contains(&wider));

    let too_many: Vec<Vec<Term>> = (0..=MAX_SCOPE_PREFIXES)
        .map(|i| vec![term(&format!("p{i}"))])
        .collect();
    assert!(matches!(
        Scope::new(too_many),
        Err(DelegationError::Malformed(_))
    ));
}
