//! Cross-module property-based tests for `program_publish_state`,
//! `program_registry`, and `program_registry_pkarr`
//! (audit run `20261223-102501`, pick #2 `[c691524eecdb]`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::program_registry::{AdmitAll, AdmitAuthors, ListQuery, Registry, sign_unpublish};
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched, resolve_pointers, sign_pointers,
};
use id_worlds::world::Records;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Registry` publish/fetch/list/unpublish invariants:
    /// - publishing a valid signed bundle is idempotent,
    /// - `AdmitAuthors` admits only allowlisted authors,
    /// - `unpublish` rejects signatures from another author and succeeds for the owner,
    /// - `ProgramPublishFact` records round-trip cleanly through `Records` and `parse_fact`.
    #[test]
    fn program_registry_and_publish_state_roundtrip(
        author_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,12}",
        version in 1u64..1000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(author_seed != other_seed);
        let author = SigningKey::from_bytes(&author_seed);
        let other = SigningKey::from_bytes(&other_seed);

        let bundle = export(
            payload,
            ProgramSpec {
                name: &name,
                version,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let bundle_bytes = bundle.to_bytes();

        // AdmitAuthors rejects unallowlisted author and admits allowlisted author.
        let mut restricted = Registry::in_memory(AdmitAuthors::new([other.verifying_key()]));
        prop_assert!(restricted.publish(&bundle_bytes).is_err());

        let mut registry = Registry::in_memory(AdmitAll);
        let rec1 = registry
            .publish(&bundle_bytes)
            .map_err(|err| TestCaseError::fail(format!("publish 1 failed: {err}")))?;
        let rec2 = registry
            .publish(&bundle_bytes)
            .map_err(|err| TestCaseError::fail(format!("publish 2 failed: {err}")))?;
        prop_assert_eq!(&rec1, &rec2);
        prop_assert_eq!(registry.len(), 1);
        let Ok(rec1_manifest) = rec1.verify() else {
            return Err(TestCaseError::fail("published record must verify"));
        };
        let rec1_hash = rec1_manifest.content_hash.clone();

        let fetched = registry
            .fetch(&rec1_hash)
            .ok_or_else(|| TestCaseError::fail("fetch returned None"))?;
        prop_assert_eq!(fetched, bundle_bytes);

        let listed = registry.list(&ListQuery {
            author: Some(rec1_manifest.author.clone()),
            name: Some(name),
        });
        prop_assert_eq!(listed.len(), 1);

        // ProgramPublishFact round-trip in Records.
        let identity = rec1_manifest.identity();
        let key = record_key(&identity);
        prop_assert!(key.starts_with(RECORD_KEY_PREFIX));

        let mut records = Records::default();
        prop_assert_eq!(
            state_in(&records, &identity)
                .map_err(|err| TestCaseError::fail(format!("state_in default failed: {err}")))?,
            ProgramPublishState::Draft
        );

        let pub_fact = ProgramPublishFact::published(identity.clone(), rec1.clone())
            .map_err(|err| TestCaseError::fail(format!("published fact failed: {err}")))?;
        pub_fact
            .validate()
            .map_err(|err| TestCaseError::fail(format!("validate failed: {err}")))?;
        let val = serde_json::to_value(&pub_fact)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let parsed_fact = parse_fact(&val)
            .map_err(|err| TestCaseError::fail(format!("parse_fact failed: {err}")))?;
        prop_assert_eq!(&parsed_fact, &pub_fact);

        record_fact(&mut records, &pub_fact)
            .map_err(|err| TestCaseError::fail(format!("record_fact failed: {err}")))?;
        prop_assert_eq!(
            state_in(&records, &identity)
                .map_err(|err| TestCaseError::fail(format!("state_in after record failed: {err}")))?,
            ProgramPublishState::Published
        );
        prop_assert_eq!(
            fact_in(&records, &identity)
                .map_err(|err| TestCaseError::fail(format!("fact_in failed: {err}")))?,
            Some(pub_fact)
        );

        // Unpublish rejects foreign signature and accepts author signature.
        let bad_sig = sign_unpublish(&rec1_hash, &other);
        prop_assert!(registry.unpublish(&rec1_hash, &bad_sig).is_err());
        let good_sig = sign_unpublish(&rec1_hash, &author);
        registry
            .unpublish(&rec1_hash, &good_sig)
            .map_err(|err| TestCaseError::fail(format!("unpublish failed: {err}")))?;
        prop_assert!(registry.is_empty());
    }

    /// `GalleryPkarrPointer` canonical encoding, signed packet resolution, and
    /// `check_fetched` verification round-trip cleanly and reject wrong-author keys.
    #[test]
    fn program_registry_pkarr_sign_resolve_and_check_fetched(
        author_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,12}",
        version in 1u64..10_000,
        timestamp_us in 1u64..10_000_000_000,
        payload in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        prop_assume!(author_seed != wrong_seed);
        let author = SigningKey::from_bytes(&author_seed);
        let wrong = SigningKey::from_bytes(&wrong_seed);

        let bundle = export(
            payload,
            ProgramSpec {
                name: &name,
                version,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;

        let ptr = GalleryPkarrPointer::from_manifest(bundle.manifest());
        let encoded = ptr
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);
        let decoded = GalleryPkarrPointer::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &ptr);

        check_fetched(&ptr, &bundle)
            .map_err(|err| TestCaseError::fail(format!("check_fetched failed: {err}")))?;

        let item = sign_pointers(&author, std::slice::from_ref(&ptr), timestamp_us)
            .map_err(|err| TestCaseError::fail(format!("sign_pointers failed: {err}")))?;
        let author_pub = author.verifying_key().to_bytes();
        let (resolved_ts, resolved_ptrs) = resolve_pointers(&author_pub, &item.to_relay_payload())
            .map_err(|err| TestCaseError::fail(format!("resolve_pointers failed: {err}")))?;
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved_ptrs, vec![ptr]);

        // Verifying against a different author key must fail closed.
        let wrong_pub = wrong.verifying_key().to_bytes();
        prop_assert!(resolve_pointers(&wrong_pub, &item.to_relay_payload()).is_err());
    }
}
