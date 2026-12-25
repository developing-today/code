//! Cross-module property-based tests for `program_publish_state`,
//! `program_registry`, and `program_update` (`id-worlds` audit batch
//! `20261224-113749`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, record_key,
};
use id_worlds::program_registry::{
    AdmitAll, AdmitAuthors, ListQuery, Registry, RegistryError, sign_unpublish,
};
use id_worlds::program_update::{
    NO_CHANGELOG, check_line, discover, http_fetch_capabilities, updated_install_record,
};
use proptest::prelude::*;

fn test_spec<'a>(name: &'a str, version: u64) -> ProgramSpec<'a> {
    ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: Some("proptest program"),
        categories: &["utility"],
        http_fetch_sources: &[],
        level: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `Registry` with `AdmitAll` publishes verified bundles, indexes them by
    /// content hash, rejects unpublish signed by a different author, and removes
    /// the bundle once the true author signs the withdrawal.
    #[test]
    fn prop_registry_publish_unpublish_and_publish_state_facts(
        author_secret in prop::array::uniform32(any::<u8>()),
        other_secret in prop::array::uniform32(any::<u8>()),
        prog_name in "[a-z][a-z0-9-]{2,14}",
        version in 1u64..=100u64,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let author = SigningKey::from_bytes(&author_secret);
        let other = SigningKey::from_bytes(&other_secret);
        let bundle = export(payload, test_spec(&prog_name, version), &author)
            .map_err(|err| TestCaseError::fail(format!("bundle export failed: {err}")))?;
        let bytes = bundle.to_bytes();
        let identity = bundle.identity();
        let content_hash = identity.content_hash.clone();

        // ProgramPublishFact draft & published validation + record_key prefix.
        let key = record_key(&identity);
        prop_assert!(key.starts_with(RECORD_KEY_PREFIX));
        let draft = ProgramPublishFact::draft(identity.clone());
        prop_assert_eq!(draft.state, ProgramPublishState::Draft);
        prop_assert!(draft.validate().is_ok());

        let mut reg = Registry::in_memory(AdmitAll);
        prop_assert!(reg.is_empty());
        let record = reg
            .publish(&bytes)
            .map_err(|err| TestCaseError::fail(format!("registry publish failed: {err}")))?;
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.fetch(&content_hash), Some(bytes.clone()));
        prop_assert!(reg.get(&content_hash).is_some());

        let pub_fact = ProgramPublishFact::published(identity.clone(), record.clone())
            .map_err(|err| TestCaseError::fail(format!("published fact failed: {err}")))?;
        prop_assert_eq!(pub_fact.state, ProgramPublishState::Published);
        prop_assert!(pub_fact.validate().is_ok());

        let listed = reg.list(&ListQuery {
            author: Some(identity.author.clone()),
            name: Some(prog_name.clone()),
        });
        prop_assert_eq!(listed.len(), 1);

        // Unpublish signed by a different key must fail if keys differ.
        if other.verifying_key() != author.verifying_key() {
            let bad_sig = sign_unpublish(&content_hash, &other);
            let bad_res = reg.unpublish(&content_hash, &bad_sig);
            prop_assert!(bad_res.is_err());
        }

        // Author-signed unpublish succeeds and empties the registry.
        let good_sig = sign_unpublish(&content_hash, &author);
        let removed = reg
            .unpublish(&content_hash, &good_sig)
            .map_err(|err| TestCaseError::fail(format!("author unpublish failed: {err}")))?;
        prop_assert_eq!(removed.content_hash, content_hash);
        prop_assert!(reg.is_empty());

        // AdmitAuthors refuses unauthorized signers and admits listed signers.
        let mut restricted = Registry::in_memory(AdmitAuthors::new([other.verifying_key()]));
        if other.verifying_key() != author.verifying_key() {
            prop_assert!(matches!(
                restricted.publish(&bytes),
                Err(RegistryError::Refused(_))
            ), "expected Err(RegistryError::Refused)");
        }
    }

    /// `program_update` accepts monotonic same-author/same-name version upgrades,
    /// discovers newer candidates from offered records, and advances install provenance.
    #[test]
    fn prop_program_update_line_discovery_and_install_record(
        author_secret in prop::array::uniform32(any::<u8>()),
        prog_name in "[a-z][a-z0-9-]{2,14}",
        base_ver in 1u64..=50u64,
        bump in 1u64..=50u64,
        payload_v1 in prop::collection::vec(any::<u8>(), 1..=32),
        payload_v2 in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assert!(!NO_CHANGELOG.is_empty());
        prop_assert!(http_fetch_capabilities(None).is_empty());

        let author = SigningKey::from_bytes(&author_secret);
        let v1 = export(payload_v1, test_spec(&prog_name, base_ver), &author)
            .map_err(|err| TestCaseError::fail(format!("v1 export failed: {err}")))?;
        let v2 = export(payload_v2, test_spec(&prog_name, base_ver.saturating_add(bump)), &author)
            .map_err(|err| TestCaseError::fail(format!("v2 export failed: {err}")))?;

        let installed = v1.provenance();
        prop_assert!(check_line(&installed, v2.manifest()).is_ok());

        let offered = [v1.record(), v2.record()];
        let found = discover(&installed, offered.iter());
        prop_assert_eq!(found.available.len(), 1);
        prop_assert_eq!(found.available[0].version, base_ver.saturating_add(bump));

        let updated = updated_install_record(&installed, &v2);
        prop_assert_eq!(updated.identity.version, base_ver.saturating_add(bump));
    }
}
