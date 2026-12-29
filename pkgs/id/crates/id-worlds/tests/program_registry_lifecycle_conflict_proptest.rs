//! Property-based tests for `id_worlds::program_registry` covering publish
//! idempotency, admission policy enforcement, provenance-violation detection,
//! signed unpublish persistence across `open_dir` reloads, and listing filters.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_registry::{
    AdmitAll, AdmitAuthors, ListQuery, Registry, RegistryError, provenance_conflicts,
    sign_unpublish, unpublish_message,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn make_bundle(
    payload: &[u8],
    name: &str,
    version: u64,
    author: &SigningKey,
) -> Option<ProgramBundle> {
    export(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .ok()
}

proptest! {
    #[test]
    fn publish_idempotent_fetch_and_remove_allows_republish(
        seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        name in "[a-z][a-z0-9-]{1,12}",
        version in 1u64..100u64,
    ) {
        let author = SigningKey::from_bytes(&seed);
        let built = make_bundle(&payload, &name, version, &author);
        prop_assert!(built.is_some());
        if let Some(bundle) = built {
            let bytes = bundle.to_bytes();
            let hash = bundle.manifest().content_hash.clone();
            let mut reg = Registry::in_memory(AdmitAll);

            let r1 = reg.publish(&bytes);
            prop_assert!(r1.is_ok());
            let r2 = reg.publish(&bytes);
            prop_assert_eq!(r1.clone(), r2);
            prop_assert_eq!(reg.len(), 1);
            prop_assert!(!reg.is_empty());

            prop_assert_eq!(reg.fetch(&hash), Some(bytes.clone()));
            let got = reg.get(&hash);
            prop_assert!(got.is_some());
            if let (Ok(rec), Some((got_rec, got_id))) = (r1.clone(), got) {
                prop_assert_eq!(got_rec, rec);
                prop_assert_eq!(got_id, bundle.identity());
            }

            // Operator remove delists and allows republishing the exact same bytes.
            let removed = reg.remove(&hash);
            prop_assert_eq!(removed, r1.clone());
            prop_assert!(reg.is_empty());
            prop_assert_eq!(reg.fetch(&hash), None);
            prop_assert!(matches!(reg.remove(&hash), Err(RegistryError::NotFound(_))));

            let republished = reg.publish(&bytes);
            prop_assert_eq!(republished, r1);
            prop_assert_eq!(reg.len(), 1);
        }
    }

    #[test]
    fn admit_authors_enforces_allowlist(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        name in "[a-z][a-z0-9]{1,10}",
    ) {
        prop_assume!(alice_seed != bob_seed);
        let alice = SigningKey::from_bytes(&alice_seed);
        let bob = SigningKey::from_bytes(&bob_seed);
        let mut reg = Registry::in_memory(AdmitAuthors::new([alice.verifying_key()]));

        if let Some(a_bundle) = make_bundle(&payload, &name, 1, &alice) {
            prop_assert!(reg.publish(&a_bundle.to_bytes()).is_ok());
        }
        if let Some(b_bundle) = make_bundle(&payload, &name, 1, &bob) {
            let refused = reg.publish(&b_bundle.to_bytes());
            prop_assert!(matches!(refused, Err(RegistryError::NotAdmitted(_))));
            if let Err(err) = refused {
                prop_assert_eq!(err.code(), "not_admitted");
            }
        }
        prop_assert_eq!(reg.len(), 1);
    }

    #[test]
    fn provenance_violation_refused_and_conflicts_detected(
        seed in any::<[u8; 32]>(),
        p1 in prop::collection::vec(any::<u8>(), 1..32),
        p2 in prop::collection::vec(any::<u8>(), 1..32),
        name in "[a-z][a-z0-9]{1,10}",
        version in 1u64..50u64,
    ) {
        prop_assume!(p1 != p2);
        let author = SigningKey::from_bytes(&seed);
        let b1 = make_bundle(&p1, &name, version, &author);
        let b2 = make_bundle(&p2, &name, version, &author);
        prop_assert!(b1.is_some());
        prop_assert!(b2.is_some());
        if let (Some(bundle1), Some(bundle2)) = (b1, b2) {
            let mut reg = Registry::in_memory(AdmitAll);
            let rec1 = reg.publish(&bundle1.to_bytes());
            prop_assert!(rec1.is_ok());

            let err = reg.publish(&bundle2.to_bytes());
            prop_assert!(matches!(err, Err(RegistryError::ProvenanceViolation { .. })), "expected Err");
            if let Err(ref e) = err {
                prop_assert_eq!(e.code(), "provenance_violation");
            }

            // Duplicate identical records produce zero conflicts; conflicting pair produces 1.
            let r1 = bundle1.record();
            let r2 = bundle2.record();
            prop_assert!(provenance_conflicts(&[r1.clone(), r1.clone()]).is_empty());
            let conflicts = provenance_conflicts(&[r1, r2.clone(), r2]);
            prop_assert_eq!(conflicts.len(), 1);
            prop_assert_eq!(&conflicts[0].first, &bundle1.identity());
            prop_assert_eq!(&conflicts[0].second, &bundle2.identity());
        }
    }

    #[test]
    fn unpublish_requires_author_sig_and_persists_across_open_dir(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        name in "[a-z][a-z0-9]{1,10}",
        version in 1u64..20u64,
    ) {
        prop_assume!(alice_seed != bob_seed);
        let alice = SigningKey::from_bytes(&alice_seed);
        let bob = SigningKey::from_bytes(&bob_seed);
        let tmp = TempDir::new();
        prop_assert!(tmp.is_ok());
        if let (Ok(dir), Some(bundle)) = (tmp, make_bundle(&payload, &name, version, &alice)) {
            let bytes = bundle.to_bytes();
            let hash = bundle.manifest().content_hash.clone();

            // Domain-separated message ends with the content hash bytes.
            prop_assert!(unpublish_message(&hash).ends_with(hash.as_bytes()));

            let opened = Registry::open_dir(dir.path(), AdmitAll);
            prop_assert!(opened.is_ok());
            if let Ok(mut reg) = opened {
                prop_assert!(reg.publish(&bytes).is_ok());

                // Wrong author's signature must fail with UnpublishSignature.
                let bob_sig = sign_unpublish(&hash, &bob);
                let bad = reg.unpublish(&hash, &bob_sig);
                prop_assert!(matches!(bad, Err(RegistryError::UnpublishSignature)));
                if let Err(e) = bad {
                    prop_assert_eq!(e.code(), "unpublish_signature");
                }
                prop_assert_eq!(reg.len(), 1);

                // Author's own signature withdraws permanently.
                let alice_sig = sign_unpublish(&hash, &alice);
                prop_assert!(reg.unpublish(&hash, &alice_sig).is_ok());
                prop_assert!(reg.is_empty());

                let repub = reg.publish(&bytes);
                prop_assert!(matches!(repub, Err(RegistryError::Withdrawn(_))));
                if let Err(e) = repub {
                    prop_assert_eq!(e.code(), "withdrawn");
                }
            }

            // Reload from disk: withdrawal still blocks republishing.
            let reloaded = Registry::open_dir(dir.path(), AdmitAll);
            prop_assert!(reloaded.is_ok());
            if let Ok(mut reg2) = reloaded {
                prop_assert!(reg2.is_empty());
                prop_assert!(matches!(reg2.publish(&bytes), Err(RegistryError::Withdrawn(_))));
            }
        }
    }

    #[test]
    fn list_filters_by_author_and_name(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        v1 in 1u64..10u64,
        v2 in 11u64..20u64,
    ) {
        prop_assume!(alice_seed != bob_seed);
        let alice = SigningKey::from_bytes(&alice_seed);
        let bob = SigningKey::from_bytes(&bob_seed);
        let mut reg = Registry::in_memory(AdmitAll);

        if let Some(b1) = make_bundle(b"alpha-1", "alpha", v1, &alice) {
            let alice_hex = b1.manifest().author.clone();
            prop_assert!(reg.publish(&b1.to_bytes()).is_ok());
            if let Some(b2) = make_bundle(b"alpha-2", "alpha", v2, &alice) {
                prop_assert!(reg.publish(&b2.to_bytes()).is_ok());
            }
            if let Some(b3) = make_bundle(b"beta-1", "beta", 1, &bob) {
                prop_assert!(reg.publish(&b3.to_bytes()).is_ok());
            }

            prop_assert_eq!(reg.list(&ListQuery::default()).len(), 3);
            prop_assert_eq!(
                reg.list(&ListQuery {
                    author: Some(alice_hex),
                    name: None,
                })
                .len(),
                2
            );
            prop_assert_eq!(
                reg.list(&ListQuery {
                    author: None,
                    name: Some("beta".to_owned()),
                })
                .len(),
                1
            );
        }
    }
}
