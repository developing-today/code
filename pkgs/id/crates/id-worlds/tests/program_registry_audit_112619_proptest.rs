//! Property-based audit tests for `id_worlds::program_registry`.
//!
//! Run `20261228-112619` — covers `Registry` publish idempotence, list/get/fetch
//! round-trips, `AdmitAuthors` policy enforcement, provenance violation and
//! `provenance_conflicts` detection, signed `unpublish` vs operator `remove`,
//! and `open_dir` persistence across restarts.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_registry::{
    AdmitAll, AdmitAuthors, ListQuery, Registry, RegistryError, provenance_conflicts,
    sign_unpublish,
};
use proptest::prelude::*;

fn name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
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
    .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Publishing a valid bundle is idempotent for identical bytes, populates
    /// `get`/`fetch`/`list`, and respects `ListQuery` author/name filters.
    #[test]
    fn publish_idempotence_get_fetch_and_list_filtering(
        secret in any::<[u8; 32]>(),
        name in name_strategy(),
        version in 1u64..10_000u64,
        payload in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        let author = SigningKey::from_bytes(&secret);
        let bundle = build_bundle(payload, &name, version, &author)?;
        let raw = bundle.to_bytes();
        let hash = bundle.manifest().content_hash.clone();

        let mut reg = Registry::in_memory(AdmitAll);
        prop_assert!(reg.is_empty());

        let Ok(rec1) = reg.publish(&raw) else {
            return Err(TestCaseError::fail("initial publish failed"));
        };
        let Ok(rec2) = reg.publish(&raw) else {
            return Err(TestCaseError::fail("idempotent republish failed"));
        };
        prop_assert_eq!(&rec1, &rec2);
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(!reg.is_empty());

        let got = reg.get(&hash);
        prop_assert_eq!(got.map(|(r, _)| r), Some(rec1.clone()));

        let Some(fetched) = reg.fetch(&hash) else {
            return Err(TestCaseError::fail("fetch returned None for published bundle"));
        };
        let Ok(decoded) = ProgramBundle::decode(&fetched) else {
            return Err(TestCaseError::fail("decoded fetched bundle failed"));
        };
        prop_assert!(rec1.describes(&decoded));

        let by_author = reg.list(&ListQuery {
            author: Some(bundle.manifest().author.clone()),
            name: None,
        });
        prop_assert_eq!(by_author, vec![rec1.clone()]);

        let by_name = reg.list(&ListQuery {
            author: None,
            name: Some(name),
        });
        prop_assert_eq!(by_name, vec![rec1]);

        let miss = reg.list(&ListQuery {
            author: None,
            name: Some("nonexistent-program-zzz".to_owned()),
        });
        prop_assert!(miss.is_empty());
    }

    /// Publishing two distinct payloads under the same `(author, name, version)`
    /// fails closed with `RegistryError::ProvenanceViolation`, and
    /// `provenance_conflicts` reports the pair exactly once while ignoring
    /// duplicate identical records.
    #[test]
    fn provenance_violation_and_conflicts_detection(
        secret in any::<[u8; 32]>(),
        name in name_strategy(),
        version in 1u64..10_000u64,
        payload_a in proptest::collection::vec(any::<u8>(), 1..64),
        extra_byte in any::<u8>(),
    ) {
        let mut payload_b = payload_a.clone();
        payload_b.push(extra_byte);

        let author = SigningKey::from_bytes(&secret);
        let b1 = build_bundle(payload_a, &name, version, &author)?;
        let b2 = build_bundle(payload_b, &name, version, &author)?;

        let mut reg = Registry::in_memory(AdmitAll);
        let Ok(r1) = reg.publish(&b1.to_bytes()) else {
            return Err(TestCaseError::fail("first publish failed"));
        };
        let err = reg.publish(&b2.to_bytes());
        prop_assert!(matches!(
            err,
            Err(RegistryError::ProvenanceViolation { ref offered, .. })
                if offered == &b2.manifest().content_hash
        ), "expected Err");
        prop_assert_eq!(reg.len(), 1);

        // Identical duplicates yield zero conflicts; distinct hashes yield one.
        prop_assert!(provenance_conflicts(&[r1.clone(), r1.clone()]).is_empty());
        let conflicts = provenance_conflicts(&[r1, b2.record()]);
        prop_assert_eq!(conflicts.len(), 1);
    }

    /// `AdmitAuthors` admits bundles signed by allowlisted keys and refuses
    /// any distinct author key with `RegistryError::NotAdmitted`.
    #[test]
    fn admit_authors_policy_gates_publishing(
        allowed_secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        name in name_strategy(),
        payload in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(allowed_secret != other_secret);
        let allowed = SigningKey::from_bytes(&allowed_secret);
        let other = SigningKey::from_bytes(&other_secret);

        let mut reg = Registry::in_memory(AdmitAuthors::new([allowed.verifying_key()]));
        let b_allowed = build_bundle(payload.clone(), &name, 1, &allowed)?;
        let b_other = build_bundle(payload, &name, 1, &other)?;

        prop_assert!(reg.publish(&b_allowed.to_bytes()).is_ok());
        let refused = reg.publish(&b_other.to_bytes());
        prop_assert!(matches!(refused, Err(RegistryError::NotAdmitted(_))));
        if let Err(err) = refused {
            prop_assert_eq!(err.code(), "not_admitted");
        }
        prop_assert_eq!(reg.len(), 1);
    }

    /// `unpublish` requires a valid signature from the bundle's author and
    /// permanently blocks republishing that exact hash, whereas operator
    /// `remove` allows republishing the same bundle bytes.
    #[test]
    fn unpublish_vs_remove_and_signature_enforcement(
        author_secret in any::<[u8; 32]>(),
        impostor_secret in any::<[u8; 32]>(),
        name in name_strategy(),
        payload in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(author_secret != impostor_secret);
        let author = SigningKey::from_bytes(&author_secret);
        let impostor = SigningKey::from_bytes(&impostor_secret);

        let bundle = build_bundle(payload, &name, 1, &author)?;
        let raw = bundle.to_bytes();
        let hash = bundle.manifest().content_hash.clone();

        let mut reg = Registry::in_memory(AdmitAll);
        if reg.publish(&raw).is_err() {
            return Err(TestCaseError::fail("publish failed"));
        }

        // Operator remove delists and allows republishing.
        prop_assert!(reg.remove(&hash).is_ok());
        prop_assert!(reg.is_empty());
        prop_assert!(reg.publish(&raw).is_ok());

        // Impostor signature is refused and leaves the bundle listed.
        let bad_sig = sign_unpublish(&hash, &impostor);
        prop_assert!(matches!(
            reg.unpublish(&hash, &bad_sig),
            Err(RegistryError::UnpublishSignature)
        ));
        prop_assert_eq!(reg.len(), 1);

        // Author signature withdraws and blocks republishing.
        let good_sig = sign_unpublish(&hash, &author);
        prop_assert!(reg.unpublish(&hash, &good_sig).is_ok());
        prop_assert!(reg.is_empty());
        prop_assert!(matches!(
            reg.publish(&raw),
            Err(RegistryError::Withdrawn(ref w)) if w == &hash
        ));
    }

    /// Directory-backed registries persist both published bundles and author
    /// withdrawals across `Registry::open_dir` reloads.
    #[test]
    fn open_dir_persists_bundles_and_withdrawals_across_reopen(
        secret in any::<[u8; 32]>(),
        name_keep in name_strategy(),
        suffix in "[a-z]{2,4}",
        payload_keep in proptest::collection::vec(any::<u8>(), 1..64),
        payload_drop in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let name_drop = format!("{name_keep}-{suffix}");
        let author = SigningKey::from_bytes(&secret);
        let b_keep = build_bundle(payload_keep, &name_keep, 1, &author)?;
        let b_drop = build_bundle(payload_drop, &name_drop, 1, &author)?;
        let hash_keep = b_keep.manifest().content_hash.clone();
        let hash_drop = b_drop.manifest().content_hash.clone();

        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let Ok(mut reg) = Registry::open_dir(dir.path(), AdmitAll) else {
            return Err(TestCaseError::fail("open_dir failed"));
        };
        if reg.publish(&b_keep.to_bytes()).is_err() || reg.publish(&b_drop.to_bytes()).is_err() {
            return Err(TestCaseError::fail("publish failed"));
        }
        let sig = sign_unpublish(&hash_drop, &author);
        if reg.unpublish(&hash_drop, &sig).is_err() {
            return Err(TestCaseError::fail("unpublish failed"));
        }
        drop(reg);

        let Ok(mut reopened) = Registry::open_dir(dir.path(), AdmitAll) else {
            return Err(TestCaseError::fail("reopen failed"));
        };
        prop_assert_eq!(reopened.len(), 1);
        prop_assert!(reopened.get(&hash_keep).is_some());
        prop_assert!(reopened.get(&hash_drop).is_none());
        prop_assert!(matches!(
            reopened.publish(&b_drop.to_bytes()),
            Err(RegistryError::Withdrawn(ref w)) if w == &hash_drop
        ));
    }
}
