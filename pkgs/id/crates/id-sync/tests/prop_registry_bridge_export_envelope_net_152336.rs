//! Property-based tests spanning `registry`, `bridge_export`, and `envelope_net`
//! (`id-sync`, Wave 2).

use ed25519_dalek::SigningKey;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{MAX_EXPORT_PAGE, export_page_limit};
use id_sync::envelope_net::ENVELOPE_ALPN;
use id_sync::registry::{MAX_POLICY_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registry_publish_verify_and_wire_roundtrip(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        policy in "[a-zA-Z0-9 ._-]{1,64}",
        now in 1_u64..10_000_000,
    ) {
        prop_assume!(seed != other_seed);
        prop_assert!(ENVELOPE_ALPN.starts_with(b"/"));

        let too_long = "a".repeat(MAX_POLICY_CHARS + 1);
        prop_assert!(Registry::new(SigningKey::from_bytes(&seed), too_long).is_err());

        let mut reg = Registry::new(SigningKey::from_bytes(&seed), policy).map_err(failed("registry builds"))?;
        let reg_key = reg.registry_key();
        let other_key = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();

        let published = reg.publish(now).map_err(failed("registry publishes"))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg_key).is_ok());
        prop_assert!(published.verify_from(&other_key).is_err());

        let wire = published.to_bytes().map_err(failed("signed list encodes"))?;
        let decoded = SignedRegistryList::from_bytes(&wire).map_err(failed("signed list decodes"))?;
        prop_assert_eq!(&decoded, &published);
        prop_assert!(decoded.verify_from(&reg_key).is_ok());
    }

    #[test]
    fn bridge_export_page_limit_always_clamped(
        max_event_bytes in 1_usize..131_072,
        max_response_bytes in 0_usize..4_194_304,
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let limit = export_page_limit(&limits, max_response_bytes);
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&limit));
    }
}
