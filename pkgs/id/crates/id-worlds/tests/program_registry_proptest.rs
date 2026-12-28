//! Property-based tests for `id_worlds::program_registry`.
//!
//! Covers idempotent publish/list/fetch round-trips, `ListQuery` filtering,
//! `AdmitAuthors` admission policy enforcement, D1 provenance violation
//! refusal and `provenance_conflicts` detection, signed `unpublish` finality
//! vs operator `remove`, and `Registry::open_dir` persistence across reloads.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_registry::{
    AdmitAll, AdmitAuthors, ListQuery, Registry, RegistryError, provenance_conflicts,
    sign_unpublish,
};
use proptest::prelude::*;

fn name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,18}".prop_map(|s| s)
}

fn build_bundle(
    payload: Vec<u8>,
    name: &str,
    version: u64,
    author: &SigningKey,
) -> Result<ProgramBundle, TestCaseError> {
    export(
        payload,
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
    .map_err(|e| TestCaseError::fail(format!("export failed: {e}")))
}

proptest! {
    #[test]
    fn publish_idempotence_query_filtering_and_policy_enforcement(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        name_a in name_strategy(),
        name_b in name_strategy(),
        ver_a in 1u64..1_000u64,
        ver_b in 1u64..1_000u64,
        payload_a in prop::collection::vec(any::<u8>(), 1..64),
        payload_b in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let alice = SigningKey::from_bytes(&alice_seed);
        let bob = SigningKey::from_bytes(&bob_seed);
        let bundle_a = build_bundle(payload_a.clone(), &name_a, ver_a, &alice)?;
        let bundle_b = build_bundle(payload_b.clone(), &name_b, ver_b, &bob)?;

        // Open registry admits both (unless same hash under different identities).
        let mut reg = Registry::in_memory(AdmitAll);
        prop_assert!(reg.is_empty());

        let bytes_a = bundle_a.to_bytes();
        let Ok(rec_a) = reg.publish(&bytes_a) else {
            return Err(TestCaseError::fail("publish bundle_a failed"));
        };
        // Republishing identical bytes is idempotent.
        let Ok(rec_a2) = reg.publish(&bytes_a) else {
            return Err(TestCaseError::fail("idempotent republish failed"));
        };
        prop_assert_eq!(&rec_a, &rec_a2);
        prop_assert_eq!(reg.len(), 1);

        let hash_a = bundle_a.manifest().content_hash.clone();
        let Some(fetched_a) = reg.fetch(&hash_a) else {
            return Err(TestCaseError::fail("fetch missing published bundle"));
        };
        let Ok(decoded_a) = ProgramBundle::decode(&fetched_a) else {
            return Err(TestCaseError::fail("fetched bytes did not decode"));
        };
        prop_assert_eq!(decoded_a.identity(), bundle_a.identity());

        // AdmitAuthors policy only admits listed verifying keys.
        let mut restricted = Registry::in_memory(AdmitAuthors::new([alice.verifying_key()]));
        prop_assert!(restricted.publish(&bytes_a).is_ok());
        if alice.verifying_key() != bob.verifying_key() {
            let res = restricted.publish(&bundle_b.to_bytes());
            prop_assert!(matches!(res, Err(RegistryError::NotAdmitted(_))));
            if let Err(err) = res {
                prop_assert_eq!(err.code(), "not_admitted");
            }
        }

        // ListQuery filters accurately by author and name.
        let by_author = reg.list(&ListQuery {
            author: Some(bundle_a.manifest().author.clone()),
            name: None,
        });
        prop_assert_eq!(by_author, vec![rec_a.clone()]);
        let by_name = reg.list(&ListQuery {
            author: None,
            name: Some(name_a),
        });
        prop_assert_eq!(by_name, vec![rec_a]);
    }

    #[test]
    fn provenance_violation_is_refused_and_detected_by_provenance_conflicts(
        seed in any::<[u8; 32]>(),
        name in name_strategy(),
        version in 1u64..10_000u64,
        payload_a in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let author = SigningKey::from_bytes(&seed);
        let mut payload_b = payload_a.clone();
        payload_b[0] ^= 0xff;

        let bundle_a = build_bundle(payload_a, &name, version, &author)?;
        let bundle_b = build_bundle(payload_b, &name, version, &author)?;

        let mut reg = Registry::in_memory(AdmitAll);
        let Ok(rec_a) = reg.publish(&bundle_a.to_bytes()) else {
            return Err(TestCaseError::fail("initial publish failed"));
        };
        let conflict_res = reg.publish(&bundle_b.to_bytes());
        prop_assert!(
            matches!(
                conflict_res,
                Err(RegistryError::ProvenanceViolation { .. })
            ),
            "expected provenance violation for conflicting publish"
        );
        if let Err(err) = conflict_res {
            prop_assert_eq!(err.code(), "provenance_violation");
        }

        // Identical records produce zero conflicts; differing hashes produce one conflict.
        prop_assert!(provenance_conflicts(&[rec_a.clone(), rec_a.clone()]).is_empty());
        let conflicts = provenance_conflicts(&[rec_a, bundle_b.record()]);
        prop_assert_eq!(conflicts.len(), 1);
        prop_assert_eq!(&conflicts[0].first, &bundle_a.identity());
        prop_assert_eq!(&conflicts[0].second, &bundle_b.identity());
    }

    #[test]
    fn signed_unpublish_is_final_while_operator_remove_allows_republish(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        name in name_strategy(),
        version in 1u64..10_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let alice = SigningKey::from_bytes(&alice_seed);
        let bob = SigningKey::from_bytes(&bob_seed);
        let bundle = build_bundle(payload, &name, version, &alice)?;
        let bytes = bundle.to_bytes();
        let hash = bundle.manifest().content_hash.clone();

        let mut reg = Registry::in_memory(AdmitAll);
        prop_assert!(reg.publish(&bytes).is_ok());

        // Operator remove delists but permits republishing the same bundle.
        prop_assert!(reg.remove(&hash).is_ok());
        prop_assert!(reg.is_empty());
        prop_assert!(reg.publish(&bytes).is_ok());

        // Foreign signature is refused for unpublish.
        if alice.verifying_key() != bob.verifying_key() {
            let bad_sig = sign_unpublish(&hash, &bob);
            let res = reg.unpublish(&hash, &bad_sig);
            prop_assert!(matches!(res, Err(RegistryError::UnpublishSignature)));
            prop_assert_eq!(reg.len(), 1);
        }

        // Author's signature withdraws permanently.
        let good_sig = sign_unpublish(&hash, &alice);
        prop_assert!(reg.unpublish(&hash, &good_sig).is_ok());
        prop_assert!(reg.is_empty());
        let repub = reg.publish(&bytes);
        prop_assert!(matches!(repub, Err(RegistryError::Withdrawn(_))));
        if let Err(err) = repub {
            prop_assert_eq!(err.code(), "withdrawn");
        }
    }

    #[test]
    fn open_dir_persists_published_bundles_and_withdrawals(
        seed in any::<[u8; 32]>(),
        name_keep in name_strategy(),
        name_drop in name_strategy(),
        payload_keep in prop::collection::vec(any::<u8>(), 1..48),
        payload_drop in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        prop_assume!(payload_keep != payload_drop);
        let author = SigningKey::from_bytes(&seed);
        let b_keep = build_bundle(payload_keep, &name_keep, 1, &author)?;
        let b_drop = build_bundle(payload_drop, &name_drop, 2, &author)?;

        let Ok(tmp) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let Ok(mut reg) = Registry::open_dir(tmp.path(), AdmitAll) else {
            return Err(TestCaseError::fail("open_dir failed"));
        };
        prop_assert!(reg.publish(&b_keep.to_bytes()).is_ok());
        prop_assert!(reg.publish(&b_drop.to_bytes()).is_ok());

        let drop_hash = b_drop.manifest().content_hash.clone();
        let sig = sign_unpublish(&drop_hash, &author);
        prop_assert!(reg.unpublish(&drop_hash, &sig).is_ok());
        drop(reg);

        let Ok(mut reloaded) = Registry::open_dir(tmp.path(), AdmitAll) else {
            return Err(TestCaseError::fail("reload open_dir failed"));
        };
        prop_assert_eq!(reloaded.len(), 1);
        prop_assert!(reloaded.fetch(&b_keep.manifest().content_hash).is_some());
        prop_assert!(reloaded.fetch(&drop_hash).is_none());
        prop_assert!(matches!(
            reloaded.publish(&b_drop.to_bytes()),
            Err(RegistryError::Withdrawn(_))
        ));
    }
}
