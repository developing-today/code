//! Cross-module property-based tests for `platform_operand`, `world_powers`,
//! and `world_facts` in `id-caps` (`Refs #20785`, `Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Degraded, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn make_profile(pure: &[&str], impure: &[&str]) -> CapabilityProfile {
    CapabilityProfile {
        pure: pure.iter().map(|s| (*s).to_owned()).collect(),
        impure: impure.iter().map(|s| (*s).to_owned()).collect(),
        certified: true,
    }
}

fn make_platform(components: Vec<String>, offered: Vec<String>) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "desk".to_owned(),
        identity: ProviderIdentity([5; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components,
        offered_capabilities: offered,
        reserved_extensions: Vec::new(),
    }
}

fn arb_mode() -> impl Strategy<Value = CompositionMode> {
    prop_oneof![
        Just(CompositionMode::Embed),
        Just(CompositionMode::Integrate),
    ]
}

fn arb_persistence() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn arb_powers() -> impl Strategy<Value = WorldPowers> {
    (0u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("valid 9-bit WorldPowers", WorldPowers::from_bits)
}

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid 7-bit WorldScopes", WorldScopes::from_bits)
}

fn arb_world_facts() -> impl Strategy<Value = WorldFacts> {
    (
        "[a-z][a-z0-9-]{1,16}",
        any::<[u8; 32]>(),
        any::<u64>(),
        "[a-z][a-z0-9-]{1,16}",
        prop::collection::vec("[a-z][a-z0-9_.]{1,12}", 1..=4),
        arb_persistence(),
        "[0-9a-f]{64}",
        any::<u64>(),
        prop::option::of(any::<u64>()),
    )
        .prop_map(
            |(
                world,
                operator_bytes,
                epoch,
                ruleset,
                exercised_capabilities,
                persistence_policy,
                platform_digest,
                issued_at,
                expires_at,
            )| WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world,
                operator: ProviderIdentity(operator_bytes),
                epoch,
                ruleset,
                exercised_capabilities,
                persistence_policy,
                platform_digest,
                issued_at,
                expires_at,
            },
        )
}

proptest! {
    #[test]
    fn platform_operand_backed_and_degraded_partition(
        mode in arb_mode(),
        has_accel_comp in any::<bool>(),
        has_accel_cap in any::<bool>(),
        has_canvas_comp in any::<bool>(),
        has_canvas_cap in any::<bool>(),
    ) {
        let mut comps = Vec::new();
        let mut offered = Vec::new();
        if has_accel_comp {
            comps.push("accelerator".to_owned());
        }
        if has_accel_cap {
            offered.push("gpu.compute".to_owned());
        }
        if has_canvas_comp {
            comps.push("canvas".to_owned());
        }
        if has_canvas_cap {
            offered.push("canvas.draw".to_owned());
        }

        let parent = make_profile(&["layout.self"], &[]);
        let child = make_profile(&["Screen"], &[]);
        let specs = [
            OptionalSpecialization {
                component: "accelerator".to_owned(),
                profile: make_profile(&[], &["gpu.compute"]),
                fallback: Fallback::Unspecialized,
            },
            OptionalSpecialization {
                component: "canvas".to_owned(),
                profile: make_profile(&["canvas.draw"], &[]),
                fallback: Fallback::Unspecialized,
            },
        ];
        let decl = make_platform(comps, offered);

        let composed = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        )
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        prop_assert_eq!(composed.integrated.len() + composed.degraded.len(), 2);

        let accel_backed = has_accel_comp && has_accel_cap;
        let canvas_backed = has_canvas_comp && has_canvas_cap;
        prop_assert_eq!(composed.integrated.contains(&"accelerator".to_owned()), accel_backed);
        prop_assert_eq!(composed.integrated.contains(&"canvas".to_owned()), canvas_backed);

        if !accel_backed {
            let expected_why = if !has_accel_comp {
                Absence::MissingComponent
            } else {
                Absence::MissingCapabilities(vec!["gpu.compute".to_owned()])
            };
            let accelerator_degraded = composed.degraded.contains(&Degraded {
                component: "accelerator".to_owned(),
                why: expected_why,
            });
            prop_assert!(
                accelerator_degraded,
                "expected accelerator to be degraded with the expected reason"
            );
        }

        match mode {
            CompositionMode::Embed => prop_assert!(composed.outcome.unified.is_none()),
            CompositionMode::Integrate => {
                let unified = composed
                    .outcome
                    .unified
                    .as_ref()
                    .ok_or_else(|| TestCaseError::fail("Integrate mode must produce unified profile"))?;
                prop_assert_eq!(unified.impure.contains("gpu.compute"), accel_backed);
                prop_assert_eq!(unified.pure.contains("canvas.draw"), canvas_backed);
            }
        }
    }

    #[test]
    fn platform_operand_refuse_fallback_collects_all_required_missing(
        mode in arb_mode(),
        has_accel_comp in any::<bool>(),
        has_accel_cap in any::<bool>(),
        has_canvas_comp in any::<bool>(),
        has_canvas_cap in any::<bool>(),
    ) {
        let mut comps = Vec::new();
        let mut offered = Vec::new();
        if has_accel_comp {
            comps.push("accelerator".to_owned());
        }
        if has_accel_cap {
            offered.push("gpu.compute".to_owned());
        }
        if has_canvas_comp {
            comps.push("canvas".to_owned());
        }
        if has_canvas_cap {
            offered.push("canvas.draw".to_owned());
        }

        let parent = make_profile(&["layout.self"], &[]);
        let child = make_profile(&["Screen"], &[]);
        let specs = [
            OptionalSpecialization {
                component: "accelerator".to_owned(),
                profile: make_profile(&[], &["gpu.compute"]),
                fallback: Fallback::Refuse,
            },
            OptionalSpecialization {
                component: "canvas".to_owned(),
                profile: make_profile(&["canvas.draw"], &[]),
                fallback: Fallback::Refuse,
            },
        ];
        let decl = make_platform(comps, offered);

        let res = evaluate_on_platform(mode, &parent, &child, &specs, &decl, &PROVIDER_REGISTRY);
        let accel_ok = has_accel_comp && has_accel_cap;
        let canvas_ok = has_canvas_comp && has_canvas_cap;
        let expected_missing = usize::from(!accel_ok) + usize::from(!canvas_ok);

        if expected_missing == 0 {
            let composed = res.map_err(|e| TestCaseError::fail(format!("{e}")))?;
            prop_assert_eq!(composed.integrated.len(), 2);
            prop_assert!(composed.degraded.is_empty());
        } else {
            let err = match res {
                Err(e) => e,
                Ok(_) => return Err(TestCaseError::fail("expected RequiredAbsent error")),
            };
            prop_assert_eq!(err.platform.as_str(), "desk");
            prop_assert_eq!(err.missing.len(), expected_missing);
            let msg = format!("{err}");
            prop_assert!(msg.contains("desk"));
            for item in &err.missing {
                prop_assert!(msg.contains(&item.component));
            }
        }
    }

    #[test]
    fn world_powers_from_bits_and_boolean_algebra(
        raw in any::<u16>(),
        a in arb_powers(),
        b in arb_powers(),
    ) {
        let valid = raw & !WorldPowers::all_recognized().bits() == 0;
        prop_assert_eq!(WorldPowers::from_bits(raw).is_some(), valid);

        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(b.contains(a.intersect(b)));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));

        let diff = a.difference(b);
        prop_assert!(diff.intersect(b).is_empty());
        prop_assert_eq!(diff.union(a.intersect(b)), a);

        prop_assert_eq!(a.count(), a.bits().count_ones());
        prop_assert_eq!(a.is_empty(), a.count() == 0);
    }

    #[test]
    fn world_powers_name_roundtrip_and_display(
        powers in arb_powers(),
        unknown in "[A-Z][a-z]{2,10}",
    ) {
        let names: Vec<&str> = powers.names().collect();
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(powers));
        prop_assert_eq!(
            u32::try_from(names.len()).ok(),
            Some(powers.count())
        );
        prop_assert_eq!(format!("{powers}"), names.join(","));

        // Uppercase-prefixed names are never in NAMED (all lowercase snake_case).
        prop_assert_eq!(WorldPowers::from_name(&unknown), None);
        let mut with_unknown = names;
        with_unknown.push(&unknown);
        prop_assert_eq!(WorldPowers::from_names(with_unknown), None);
    }

    #[test]
    fn world_powers_implied_by_effective_and_tag_guard(
        scopes in arb_scopes(),
        granted in arb_powers(),
        tag in "[a-z0-9_-]{0,16}",
    ) {
        let implied = WorldPowers::implied_by(scopes);
        prop_assert_eq!(implied.contains(WorldPowers::INSTALL), scopes.is_builder());
        let mod_powers = WorldPowers::REVOKE
            .union(WorldPowers::BOOT)
            .union(WorldPowers::MUTE);
        prop_assert_eq!(implied.contains(mod_powers), scopes.is_moderator());
        prop_assert_eq!(WorldPowers::effective(scopes, granted), implied.union(granted));

        let needed = power_to_change_tag(&tag);
        if tag == MUTED_TAG {
            prop_assert_eq!(needed, WorldPowers::MUTE);
        } else {
            prop_assert_eq!(needed, WorldPowers::TAG);
        }
    }

    #[test]
    fn world_facts_canonical_bytes_roundtrip_and_tamper_rejection(
        facts in arb_world_facts(),
        trailing_byte in any::<u8>(),
    ) {
        let bytes = facts.canonical_bytes();
        let decoded = WorldFacts::from_canonical_bytes(&bytes)
            .map_err(|e| TestCaseError::fail(format!("unexpected decode error: {e:?}")))?;
        prop_assert_eq!(&decoded, &facts);

        let hex = facts.digest();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(facts.digest_bytes(), decoded.digest_bytes());

        let mut extended = bytes.clone();
        extended.push(trailing_byte);
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&extended),
            Err(WorldFactsRefusal::MalformedEncoding)
        );

        let truncated = &bytes[..bytes.len().saturating_sub(1)];
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(truncated),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
    }

    #[test]
    fn world_facts_signed_wire_roundtrip_and_signature_verification(
        key_seed in any::<[u8; 32]>(),
        mut facts in arb_world_facts(),
        flip_idx in 0usize..64usize,
        short_len in 0usize..64usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        facts.operator = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let signed = SignedWorldFacts::sign(facts, &key);
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        let wire = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&wire)
            .map_err(|e| TestCaseError::fail(format!("unexpected wire decode error: {e:?}")))?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.verify_signature(), Ok(()));

        let mut tampered = decoded;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(tampered.verify_signature(), Err(WorldFactsRefusal::BadSignature));

        let short_slice = &wire[..short_len];
        prop_assert_eq!(
            SignedWorldFacts::from_bytes(short_slice),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
    }

    #[test]
    fn world_facts_validate_epoch_expiry_and_subset_invariants(
        key_seed in any::<[u8; 32]>(),
        prev_epoch in prop::option::of(0u64..1000u64),
        epoch in 0u64..1000u64,
        issued_at in 0u64..10_000u64,
        expires_at in prop::option::of(0u64..10_000u64),
        offer_second_cap in any::<bool>(),
        wrong_digest in any::<bool>(),
    ) {
        let cap0 = (*CATALOG.first().ok_or_else(|| TestCaseError::fail("empty CATALOG"))?).to_owned();
        let cap1 = (*CATALOG.get(1).ok_or_else(|| TestCaseError::fail("CATALOG < 2"))?).to_owned();

        let mut offered = vec![cap0.clone()];
        if offer_second_cap {
            offered.push(cap1.clone());
        }
        let platform = make_platform(vec!["core".to_owned()], offered);

        let key = SigningKey::from_bytes(&key_seed);
        let digest = if wrong_digest {
            "0".repeat(64)
        } else {
            platform.digest()
        };
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "arena".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset: "standard".to_owned(),
            exercised_capabilities: vec![cap0, cap1.clone()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: digest,
            issued_at,
            expires_at,
        };

        let res = validate_world_facts(&facts, &platform, prev_epoch);
        if let Some(prev) = prev_epoch && epoch <= prev {
            prop_assert_eq!(
                res,
                Err(WorldFactsRefusal::EpochNotForward {
                    previous: prev,
                    offered: epoch,
                })
            );
        } else if let Some(exp) = expires_at && exp <= issued_at {
            prop_assert_eq!(res, Err(WorldFactsRefusal::ExpiryNotAfterIssue));
        } else if wrong_digest && facts.platform_digest != platform.digest() {
            prop_assert_eq!(res, Err(WorldFactsRefusal::PlatformDigestMismatch));
        } else if !offer_second_cap {
            prop_assert_eq!(res, Err(WorldFactsRefusal::CapabilityNotOffered(cap1)));
        } else {
            prop_assert_eq!(res, Ok(()));
            let signed = SignedWorldFacts::sign(facts, &key);
            prop_assert_eq!(signed.verify_and_validate(&platform, prev_epoch), Ok(()));
        }
    }

    #[test]
    fn world_facts_persistence_policy_name_roundtrip(
        policy in arb_persistence(),
        bogus in "[A-Z]{2,12}",
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        prop_assert_eq!(PersistencePolicy::from_name(&bogus), None);
        let all: BTreeSet<&str> = [
            PersistencePolicy::Ephemeral.name(),
            PersistencePolicy::LocalDurable.name(),
            PersistencePolicy::ReplicatedDurable.name(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(all.len(), 3);
    }
}
