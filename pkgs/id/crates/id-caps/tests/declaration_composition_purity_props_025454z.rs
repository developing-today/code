//! Property-based tests for `declaration` and `composition_purity` (Run `025454z`).

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode, evaluate};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn known_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let pool = vec![
        "Screen".to_owned(),
        "time.tick".to_owned(),
        "http.fetch".to_owned(),
        "chat.history".to_owned(),
        "client.file.read".to_owned(),
    ];
    prop::collection::btree_set(prop::sample::select(pool), 0..=5)
}

proptest! {
    #[test]
    fn contract_version_compatibility_is_major_equivalence(
        a_maj in any::<u32>(),
        a_min in any::<u32>(),
        b_maj in any::<u32>(),
        b_min in any::<u32>(),
        c_min in any::<u32>(),
    ) {
        let a = ContractVersion { major: a_maj, minor: a_min };
        let b = ContractVersion { major: b_maj, minor: b_min };
        let a_same_major = ContractVersion { major: a_maj, minor: c_min };

        prop_assert!(a.compatible_with(&a));
        prop_assert!(a.compatible_with(&a_same_major));
        prop_assert_eq!(a.compatible_with(&b), b.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), a_maj == b_maj);
    }

    #[test]
    fn provider_identity_hex_is_64_lowercase_chars_and_injective(
        bytes_a in any::<[u8; 32]>(),
        bytes_b in any::<[u8; 32]>(),
    ) {
        let id_a = ProviderIdentity(bytes_a);
        let id_b = ProviderIdentity(bytes_b);
        let hex_a = id_a.to_hex();
        let hex_b = id_b.to_hex();

        prop_assert_eq!(hex_a.len(), 64);
        prop_assert!(hex_a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_eq!(hex_a == hex_b, bytes_a == bytes_b);
    }

    #[test]
    fn unregistered_names_fail_closed_into_impure(
        known in known_subset_strategy(),
        rogue in "unregistered\\.[a-z]{3,10}",
    ) {
        let mut names = known;
        names.insert(rogue.clone());
        let profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &names);
        prop_assert!(profile.impure.contains(&rogue));
        prop_assert!(!profile.is_pure());
        prop_assert_eq!(profile.total_count(), profile.pure_count() + profile.impure_count());
        prop_assert!(profile.contains(&rogue));
    }

    #[test]
    fn embed_preserves_isolation_and_integrate_is_commutative(
        parent_names in known_subset_strategy(),
        child_names in known_subset_strategy(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let embedded = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(embedded.is_isolated());
        prop_assert!(!embedded.is_unified());
        prop_assert!(!embedded.allow_direct_ipc);
        prop_assert_eq!(&embedded.parent_effective, &parent);
        prop_assert_eq!(&embedded.child_effective, &child);
        prop_assert!(embedded.unified.is_none());

        let int_lr = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        let int_rl = evaluate(CompositionMode::Integrate, &child, &parent, &PROVIDER_REGISTRY);
        prop_assert!(!int_lr.is_isolated());
        prop_assert!(int_lr.is_unified());
        prop_assert!(int_lr.allow_direct_ipc);
        prop_assert_eq!(&int_lr.unified, &int_rl.unified);
        prop_assert_eq!(&int_lr.parent_effective, &int_lr.child_effective);
        prop_assert_eq!(int_lr.unified.as_ref(), Some(&int_lr.parent_effective));
    }
}

#[test]
fn composition_mode_accessors_and_wildcard_purity() {
    assert!(CompositionMode::Embed.is_embed());
    assert!(!CompositionMode::Embed.is_integrate());
    assert_eq!(CompositionMode::Embed.as_str(), "embed");

    assert!(!CompositionMode::Integrate.is_embed());
    assert!(CompositionMode::Integrate.is_integrate());
    assert_eq!(CompositionMode::Integrate.as_str(), "integrate");

    let empty = CapabilityProfile::empty_pure();
    assert!(empty.is_empty());
    assert!(empty.is_pure());

    let wildcard = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["*".to_owned()]),
    );
    assert!(!wildcard.is_pure());
}
