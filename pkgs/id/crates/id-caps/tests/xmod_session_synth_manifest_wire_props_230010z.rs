//! Cross-module property-based invariants for `session_synth::manifest`,
//! `session_synth::synth`, and `session_synth::wire_serde`
//! (Run 65, 2026-12-24T23:00:10Z, Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, OptionalClause,
};
use id_caps::session_synth::SessionSynthError;
use id_caps::session_synth::manifest::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy, WorldPreflightManifest,
};
use id_caps::session_synth::platforms::{
    BuiltinSurface, default_surface_identity, gemini_surface_platform_declaration,
};
use id_caps::session_synth::synth::{
    SessionSynthRequest, SynthVerdict, intersect_offer_sets, narrow_client_offers,
    synthesize_session_caps, verify_synthesis_symmetry,
};
use id_caps::session_synth::wire_serde::{CapOfferSetWire, CapRequirementsToml};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_scope_kind() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn arb_access_mode() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

fn arb_storage_policy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        arb_scope_kind(),
        arb_access_mode(),
        prop::option::of(1u64..=10_000_000u64),
        prop::option::of(1u64..=10_000u64),
    )
        .prop_map(|(scope, mode, max_bytes, max_files)| {
            StorageScopePolicy::new(scope, mode, max_bytes, max_files)
        })
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
    ]
}

fn arb_safe_cap_subset() -> impl Strategy<Value = Vec<&'static str>> {
    prop::sample::subsequence(
        vec!["Ui", "Line", "RocJson", "RocText", "layout.self"],
        1..=5,
    )
}

fn sample_manifest(
    world_id: &str,
    purity: PurityLevel,
    req_cap: &str,
    ceiling_caps: &[&str],
    storage: Option<StorageScopePolicy>,
) -> WorldPreflightManifest {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom(req_cap),
        optional: vec![OptionalClause {
            id: "opt-line".to_owned(),
            expr: CapExpr::atom("Line"),
            degrade_note: Some("Degrades cleanly when line output is absent".to_owned()),
        }],
    };
    let ceiling = CapOfferSet::from_names(ceiling_caps.iter().copied());
    WorldPreflightManifest::build(
        world_id,
        "blake3:2222222222222222222222222222222222222222222222222222222222222222",
        purity,
        vec![
            "roc-world".to_owned(),
            "roc-gemini".to_owned(),
            "roc-html".to_owned(),
            "roc-web-wasm".to_owned(),
            "roc-gopher".to_owned(),
            "roc-stdio".to_owned(),
        ],
        &doc,
        &ceiling,
        None,
        vec![gemini_surface_platform_declaration(
            default_surface_identity(BuiltinSurface::Gemini),
            1,
            1_700_000_000,
        )],
        storage,
        &PROVIDER_REGISTRY,
    )
    .expect("valid preflight manifest")
}

proptest! {
    #[test]
    fn storage_scope_policy_narrow_forms_commutative_associative_idempotent_meet_lattice(
        a in arb_storage_policy(),
        b in arb_storage_policy(),
        c in arb_storage_policy(),
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(a.scope.wire_name()), Some(a.scope));
        prop_assert_eq!(StorageAccessMode::from_wire_name(a.mode.wire_name()), Some(a.mode));

        let ab = a.narrow(&b);
        let ba = b.narrow(&a);
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(a.narrow(&a), a.clone());
        prop_assert_eq!(ab.narrow(&c), a.narrow(&b.narrow(&c)));

        prop_assert!(ab.scope <= a.scope && ab.scope <= b.scope);
        prop_assert!(ab.mode <= a.mode && ab.mode <= b.mode);
        if let Some(lim_a) = a.max_bytes {
            prop_assert!(ab.max_bytes.is_some_and(|v| v <= lim_a));
        }
        if let Some(lim_b) = b.max_bytes {
            prop_assert!(ab.max_bytes.is_some_and(|v| v <= lim_b));
        }
        if let Some(lim_a) = a.max_files {
            prop_assert!(ab.max_files.is_some_and(|v| v <= lim_a));
        }
        if let Some(lim_b) = b.max_files {
            prop_assert!(ab.max_files.is_some_and(|v| v <= lim_b));
        }
    }

    #[test]
    fn storage_scope_partition_digest_enforces_domain_separation_and_isolation(
        w1 in "[a-z][a-z0-9_-]{2,12}",
        w2 in "[a-z][a-z0-9_-]{2,12}",
        pk1 in any::<[u8; 32]>(),
        pk2 in any::<[u8; 32]>(),
        mode in arb_access_mode(),
    ) {
        prop_assume!(w1 != w2);
        prop_assume!(pk1 != pk2);

        let pwu = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, mode, None, None);
        prop_assert_ne!(pwu.partition_digest(&w1, &pk1), pwu.partition_digest(&w2, &pk1));
        prop_assert_ne!(pwu.partition_digest(&w1, &pk1), pwu.partition_digest(&w1, &pk2));

        let pw = StorageScopePolicy::new(StorageScopeKind::PerWorld, mode, None, None);
        prop_assert_eq!(pw.partition_digest(&w1, &pk1), pw.partition_digest(&w1, &pk2));
        prop_assert_ne!(pw.partition_digest(&w1, &pk1), pw.partition_digest(&w2, &pk1));

        let pu = StorageScopePolicy::new(StorageScopeKind::PerUser, mode, None, None);
        prop_assert_eq!(pu.partition_digest(&w1, &pk1), pu.partition_digest(&w2, &pk1));
        prop_assert_ne!(pu.partition_digest(&w1, &pk1), pu.partition_digest(&w1, &pk2));

        let ro = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, StorageAccessMode::Ro, None, None);
        let rw = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, StorageAccessMode::Rw, None, None);
        prop_assert_ne!(ro.partition_digest(&w1, &pk1), rw.partition_digest(&w1, &pk1));
    }

    #[test]
    fn wire_serde_cap_requirements_and_offer_set_round_trip_losslessly(
        caps in arb_safe_cap_subset(),
        opt_cap in prop::sample::select(vec!["Ui", "Line", "RocJson", "RocText", "layout.self"]),
    ) {
        let req_expr = if caps.len() == 1 {
            CapExpr::atom(caps[0])
        } else {
            CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect())
        };
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: req_expr,
            optional: vec![OptionalClause {
                id: "opt-clause".to_owned(),
                expr: CapExpr::atom(opt_cap),
                degrade_note: Some("optional".to_owned()),
            }],
        };
        let wire_doc = CapRequirementsToml::from_requirements_doc(&doc);
        let round_tripped = wire_doc.to_requirements_doc().expect("valid wire doc");
        prop_assert_eq!(round_tripped, doc);

        let offer = CapOfferSet::from_names(caps.iter().copied());
        let wire_offer = CapOfferSetWire::from_offer_set(&offer);
        prop_assert_eq!(wire_offer.to_offer_set(), offer);
    }

    #[test]
    fn world_preflight_manifest_sign_verify_cbor_json_and_tamper_fail_closed(
        world_id in "[a-z][a-z0-9_-]{2,14}",
        purity in arb_purity_level(),
        storage in prop::option::of(arb_storage_policy()),
        sk_bytes in any::<[u8; 32]>(),
    ) {
        let mut manifest = sample_manifest(
            &world_id,
            purity,
            "Ui",
            &["Ui", "Line", "RocJson", "RocText", "layout.self"],
            storage,
        );
        manifest.verify_digest().expect("fresh manifest digest valid");

        let sk = SigningKey::from_bytes(&sk_bytes);
        manifest.sign(&sk).expect("ed25519 sign succeeds");
        manifest.verify_signature().expect("ed25519 signature valid");

        let cbor = manifest.to_canonical_cbor().expect("canonical cbor encode");
        let from_cbor = WorldPreflightManifest::from_canonical_cbor(&cbor, &PROVIDER_REGISTRY)
            .expect("canonical cbor decode");
        prop_assert_eq!(&from_cbor, &manifest);

        let json = manifest.to_canonical_json().expect("canonical json encode");
        let from_json = WorldPreflightManifest::from_canonical_json(&json, &PROVIDER_REGISTRY)
            .expect("canonical json decode");
        prop_assert_eq!(&from_json, &manifest);

        let etag = manifest.etag();
        prop_assert!(manifest.matches_if_none_match(&etag));
        prop_assert!(!manifest.matches_if_none_match("\"deadbeef\""));

        let mut tampered = manifest;
        tampered.world_id.push_str("-tampered");
        prop_assert!(tampered.verify_digest().is_err());
        prop_assert!(tampered.verify_signature().is_err());
    }

    #[test]
    fn narrow_client_offers_forbids_widening_and_intersect_offer_sets_is_symmetric(
        a_caps in arb_safe_cap_subset(),
        b_caps in arb_safe_cap_subset(),
        override_policy in prop::option::of(arb_storage_policy()),
    ) {
        let gemini = gemini_surface_platform_declaration(
            default_surface_identity(BuiltinSurface::Gemini),
            1,
            1_700_000_000,
        );
        let mut widening_ceiling = CapOfferSet::new();
        widening_ceiling.caps.insert("http.fetch".to_owned(), BTreeMap::new());
        let err = narrow_client_offers(&gemini, Some(&widening_ceiling), &PROVIDER_REGISTRY)
            .expect_err("unoffered capability must fail closed as widening");
        prop_assert!(matches!(err, SessionSynthError::ClientOfferWidening { .. }), "expected SessionSynthError::ClientOfferWidening");

        let set_a = CapOfferSet::from_names(a_caps.iter().copied());
        let set_b = CapOfferSet::from_names(b_caps.iter().copied());
        let ab = intersect_offer_sets(&set_a, &set_b, override_policy.as_ref(), &PROVIDER_REGISTRY)
            .expect("intersect a b");
        let ba = intersect_offer_sets(&set_b, &set_a, override_policy.as_ref(), &PROVIDER_REGISTRY)
            .expect("intersect b a");
        let keys_ab: BTreeSet<&String> = ab.caps.keys().collect();
        let keys_ba: BTreeSet<&String> = ba.caps.keys().collect();
        prop_assert_eq!(keys_ab, keys_ba);
        for k in ab.caps.keys() {
            prop_assert!(set_a.caps.contains_key(k) && set_b.caps.contains_key(k));
        }
    }

    #[test]
    fn synthesize_session_caps_is_deterministic_symmetric_and_honors_user_denial(
        world_id in "[a-z][a-z0-9_-]{2,14}",
        agreed_at_seq in 0u64..10_000u64,
        deny_required in any::<bool>(),
        surface_idx in 0usize..6usize,
    ) {
        let surface = BuiltinSurface::ALL[surface_idx];
        let client_decl = surface.declaration(
            default_surface_identity(surface),
            1,
            1_700_000_000,
        );
        let manifest = sample_manifest(
            &world_id,
            PurityLevel::L1Pure,
            "Ui",
            &["Ui", "Line", "RocJson", "RocText", "layout.self"],
            None,
        );
        let mut denied = BTreeSet::new();
        if deny_required {
            denied.insert("Ui".to_owned());
        }
        let req = SessionSynthRequest {
            manifest: &manifest,
            client_platform: &client_decl,
            operator_ceiling: None,
            client_param_ceilings: None,
            user_denied: &denied,
            scanned: None,
            storage_scope_override: None,
            agreed_at_seq,
            previous_agreement: None,
            approval_policy: None,
            workspace_purity: None,
            previous_parity_snapshot: None,
            registry: &PROVIDER_REGISTRY,
        };

        let server_out = synthesize_session_caps(&req).expect("server synthesis");
        let client_out = synthesize_session_caps(&req).expect("client synthesis");
        prop_assert_eq!(&server_out, &client_out);
        verify_synthesis_symmetry(&server_out, &client_out).expect("symmetry holds");

        if deny_required {
            prop_assert_eq!(server_out.verdict, SynthVerdict::Refused);
            prop_assert!(server_out.agreement.is_none());
        } else {
            prop_assert!(matches!(
                server_out.verdict,
                SynthVerdict::Start | SynthVerdict::StartDegraded
            ), "expected SynthVerdict::Start");
            prop_assert!(server_out.agreement.is_some());
        }
    }
}
