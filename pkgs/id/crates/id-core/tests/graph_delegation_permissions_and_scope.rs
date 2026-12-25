#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::delegation::{
    DelegationError, MAX_SCOPE_PREFIXES, Permission, Permissions, Scope,
};
use id_core::graph::term::Term;

fn seg(text: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: text.as_bytes().to_vec(),
    }
}

#[test]
fn permissions_bits_validation_and_coverage() {
    let all = Permissions::from_bits(Permissions::ALL_BITS).unwrap();
    for p in [
        Permission::Read,
        Permission::Append,
        Permission::Edit,
        Permission::Moderate,
        Permission::Delegate,
    ] {
        assert!(all.has(p));
    }
    assert!(matches!(
        Permissions::from_bits(32),
        Err(DelegationError::Malformed(_))
    ));
    assert!(matches!(
        Permissions::from_bits(u8::MAX),
        Err(DelegationError::Malformed(_))
    ));

    let rw = Permissions::of(&[Permission::Read, Permission::Append]);
    let r = Permissions::of(&[Permission::Read]);
    assert!(rw.covers(r));
    assert!(!r.covers(rw));
    assert_eq!(rw.bits(), 3);
}

#[test]
fn scope_sorts_dedups_enforces_cap_and_checks_prefix_containment() {
    let s1 = Scope::new(vec![
        vec![seg("posts"), seg("2026")],
        vec![seg("notes")],
        vec![seg("notes")],
    ])
    .unwrap();
    assert_eq!(s1.prefixes().len(), 2);
    assert!(s1.covers_path(&[seg("notes"), seg("a")]));
    assert!(s1.covers_path(&[seg("posts"), seg("2026"), seg("1")]));
    assert!(!s1.covers_path(&[seg("posts"), seg("2025")]));

    let narrower = Scope::new(vec![vec![seg("notes"), seg("sub")]]).unwrap();
    assert!(s1.contains(&narrower));
    assert!(!narrower.contains(&s1));

    let wildcard = Scope::new(vec![Vec::new()]).unwrap();
    assert!(wildcard.covers_path(&[seg("anything")]));
    assert!(wildcard.contains(&s1));

    let at_cap: Vec<Vec<Term>> = (0..MAX_SCOPE_PREFIXES)
        .map(|i| vec![seg(&format!("p{i}"))])
        .collect();
    assert!(Scope::new(at_cap).is_ok());

    let over_cap: Vec<Vec<Term>> = (0..=MAX_SCOPE_PREFIXES)
        .map(|i| vec![seg(&format!("p{i}"))])
        .collect();
    assert!(matches!(
        Scope::new(over_cap),
        Err(DelegationError::Malformed(_))
    ));
}
