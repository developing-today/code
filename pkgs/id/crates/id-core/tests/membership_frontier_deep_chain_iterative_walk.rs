//! Integration tests pinning iterative traversal in
//! `id_core::membership::frontier::CausalIndex` over deep non-auth chains.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::frontier::CausalIndex;
use p2panda_core::Hash;

#[test]
fn deep_non_auth_chain_resolves_root_and_mid_chain_auth_ops() {
    let group = Hash::digest(b"deep-group");
    let root = Hash::digest(b"root-auth");
    let mut index = CausalIndex::new();
    index.insert(root, vec![], Some(group)).unwrap();

    let mut prev = root;
    let mut mid_auth = root;
    for step in 0..5_000u32 {
        let id = Hash::digest(step.to_be_bytes());
        let auth = if step == 2_500 {
            mid_auth = id;
            Some(group)
        } else {
            None
        };
        index.insert(id, vec![prev], auth).unwrap();
        prev = id;
    }

    assert_eq!(index.frontier(&[prev], group).unwrap(), vec![mid_auth]);
    let before_mid = Hash::digest(2_499u32.to_be_bytes());
    assert_eq!(index.frontier(&[before_mid], group).unwrap(), vec![root]);
}
