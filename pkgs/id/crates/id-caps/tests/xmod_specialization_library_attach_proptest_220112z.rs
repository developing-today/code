//! Cross-module property-based tests coupling `specialization` and `library_attach`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T22:01:12Z
//! - Timestamp (America/Chicago): 2026-12-25T16:01:12-06:00
//! - Seed: `Gemini|2026-12-25T22:01:12Z|2026-12-25T16:01:12-06:00`
//! - Refs #4403, Refs #25105

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest,
};
use proptest::prelude::*;

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("cap.render".to_owned()),
        Just("cap.audio".to_owned()),
        Just("cap.storage".to_owned()),
        Just("cap.net".to_owned()),
        Just("cap.fs".to_owned()),
    ]
}

fn arb_platform() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("roc-world".to_owned()),
        Just("roc-web-wasm".to_owned()),
        Just("roc-terminal".to_owned()),
    ]
}

fn arb_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::RawHttpHeaders),
        Just(SpecializationKind::HttpCookies),
        Just(SpecializationKind::HttpSseStream),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::KittyKeyboard),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::GeminiClientCert),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_entry(id: String) -> impl Strategy<Value = SpecializationEntry> {
    (
        arb_platform(),
        arb_kind(),
        arb_severity(),
        any::<bool>(),
        prop::collection::vec(arb_cap_name(), 0..=4),
    )
        .prop_map(
            move |(platform, kind, divergence, affects_other_platforms, requires_capabilities)| {
                SpecializationEntry {
                    id: id.clone(),
                    platform,
                    kind,
                    divergence,
                    summary: "specialization summary".to_owned(),
                    affects_other_platforms,
                    other_platform_behavior: "portable fallback".to_owned(),
                    requires_capabilities,
                    params: BTreeMap::new(),
                }
            },
        )
}

proptest! {
    /// `SpecializationManifest::canonical_bytes` and `digest_hex` are invariant
    /// under entry permutation and `requires_capabilities` permutation, and
    /// `has_blocking_divergence` agrees with `max_divergence == Some(RulesDivergent)`.
    #[test]
    fn specialization_manifest_digest_permutation_invariance(
        e1 in arb_entry("spec-a".to_owned()),
        e2 in arb_entry("spec-b".to_owned()),
        e3 in arb_entry("spec-c".to_owned()),
        mode_identical in any::<bool>(),
    ) {
        let mode = if mode_identical {
            EquivalenceMode::IdenticalRules
        } else {
            EquivalenceMode::PlatformDivergent
        };
        prop_assert_eq!(mode.is_identical_rules(), mode_identical);
        prop_assert_eq!(mode.is_platform_divergent(), !mode_identical);

        let m1 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries: vec![e1.clone(), e2.clone(), e3.clone()],
        };

        let mut e1_rev = e1;
        e1_rev.requires_capabilities.reverse();
        let mut e2_rev = e2;
        e2_rev.requires_capabilities.reverse();
        let mut e3_rev = e3;
        e3_rev.requires_capabilities.reverse();

        let m2 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries: vec![e3_rev, e1_rev, e2_rev],
        };

        prop_assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
        prop_assert_eq!(m1.digest(), m2.digest());
        prop_assert_eq!(m1.digest_hex(), m2.digest_hex());
        prop_assert_eq!(m1.digest_hex().len(), 64);
        prop_assert_eq!(m1.entry_count(), 3);
        prop_assert_eq!(
            m1.has_blocking_divergence(),
            m1.max_divergence() == Some(DivergenceSeverity::RulesDivergent),
        );
    }

    /// `LibraryVersion` parses its own `Display` output losslessly and preserves
    /// lexicographic ordering across `(major, minor, patch)`.
    #[test]
    fn library_version_display_parse_and_ordering(
        a_maj in 0u64..=100,
        a_min in 0u64..=100,
        a_pat in 0u64..=100,
        b_maj in 0u64..=100,
        b_min in 0u64..=100,
        b_pat in 0u64..=100,
    ) {
        let a = LibraryVersion {
            major: a_maj,
            minor: a_min,
            patch: a_pat,
        };
        let b = LibraryVersion {
            major: b_maj,
            minor: b_min,
            patch: b_pat,
        };
        let parsed_a = LibraryVersion::parse(&a.to_string());
        let parsed_b = LibraryVersion::parse(&b.to_string());
        prop_assert_eq!(parsed_a, Ok(a));
        prop_assert_eq!(parsed_b, Ok(b));
        prop_assert_eq!(a.cmp(&b), (a_maj, a_min, a_pat).cmp(&(b_maj, b_min, b_pat)));
    }

    /// `AttachmentRegistry::attach` enforces intersection-only capability
    /// composition (`requirements <= held_caps ∩ world_ceiling`) and tick-boundary
    /// visibility: staged attaches are invisible until `begin_tick`, and refused
    /// attaches name every widening capability exhaustively.
    #[test]
    fn attachment_registry_intersection_and_tick_boundary(
        ceiling in prop::collection::btree_set(arb_cap_name(), 0..=5),
        held in prop::collection::btree_set(arb_cap_name(), 0..=5),
        reqs in prop::collection::btree_set(arb_cap_name(), 0..=5),
        major in 1u64..=5,
        minor in 0u64..=5,
        patch in 0u64..=5,
    ) {
        let mut reg = AttachmentRegistry::new(ceiling.clone(), BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "widget".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: held.clone(),
        });

        let offer = LibraryOffer {
            library_id: "lib-hash-01".to_owned(),
            version: LibraryVersion { major, minor, patch },
            requirements: reqs.clone(),
            declares_migration: false,
        };

        // Unauthorized actor is always refused before any capability check.
        let unauth = reg.attach("stranger", "ent-1", offer.clone());
        prop_assert_eq!(
            unauth,
            Err(AttachRefusal::NotAuthorized {
                actor: "stranger".to_owned()
            })
        );

        let allowed: BTreeSet<String> = held.intersection(&ceiling).cloned().collect();
        let expected_widening: BTreeSet<String> = reqs.difference(&allowed).cloned().collect();

        let res = reg.attach("owner-1", "ent-1", offer);
        if expected_widening.is_empty() {
            prop_assert_eq!(res, Ok(()));
            // Not yet live before begin_tick.
            prop_assert!(reg.attachment("ent-1", "lib-hash-01").is_none());
            let snap = reg.begin_tick();
            prop_assert!(snap.is_attached("ent-1", "lib-hash-01"));
            prop_assert!(reg.attachment("ent-1", "lib-hash-01").is_some());
        } else {
            prop_assert_eq!(
                res,
                Err(AttachRefusal::CapabilityWidening {
                    widening: expected_widening
                })
            );
            let snap = reg.begin_tick();
            prop_assert!(!snap.is_attached("ent-1", "lib-hash-01"));
        }
    }
}
