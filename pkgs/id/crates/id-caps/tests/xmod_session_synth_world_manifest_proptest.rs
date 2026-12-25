#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property tests spanning `session_synth::manifest`,
//! `session_synth::synth`, and `world_manifest`.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::session_synth::{
    SessionSynthRequest, StorageAccessMode, StorageScopeKind, StorageScopePolicy, SynthVerdict,
    WorldPreflightManifest, cli_terminal_platform_declaration, synthesize_session_caps,
    verify_synthesis_symmetry,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_caps::world_manifest::{
    WorldManifest, WorldState, apply, fold_reported_ceiling, plan, round_trip,
};
use proptest::prelude::*;

const SCOPES: [StorageScopeKind; 3] = [
    StorageScopeKind::PerWorldUser,
    StorageScopeKind::PerWorld,
    StorageScopeKind::PerUser,
];

const MODES: [StorageAccessMode; 2] = [StorageAccessMode::Ro, StorageAccessMode::Rw];

const SAFE_CAPS: [&str; 4] = ["time.now", "random.u64", "kv.get", "kv.set"];

fn arb_scope() -> impl Strategy<Value = StorageScopeKind> {
    (0usize..SCOPES.len()).prop_map(|i| SCOPES[i])
}

fn arb_mode() -> impl Strategy<Value = StorageAccessMode> {
    (0usize..MODES.len()).prop_map(|i| MODES[i])
}

fn arb_policy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        arb_scope(),
        arb_mode(),
        proptest::option::of(1u64..10_000_000),
        proptest::option::of(1u64..10_000),
    )
        .prop_map(|(s, m, b, f)| StorageScopePolicy::new(s, m, b, f))
}

fn arb_cap_subset() -> impl Strategy<Value = Vec<&'static str>> {
    proptest::collection::btree_set(0usize..SAFE_CAPS.len(), 0..=4)
        .prop_map(|idxs| idxs.into_iter().map(|i| SAFE_CAPS[i]).collect())
}

proptest! {
    #[test]
    fn storage_scope_policy_wire_round_trip_narrow_lattice_and_partition_digest(
        a in arb_policy(),
        b in arb_policy(),
        c in arb_policy(),
        world_id in "world-[a-z]{3,8}",
        pk in any::<[u8; 32]>(),
    ) {
        // Wire round-trips.
        prop_assert_eq!(StorageScopeKind::from_wire_name(a.scope.wire_name()), Some(a.scope));
        prop_assert_eq!(StorageAccessMode::from_wire_name(a.mode.wire_name()), Some(a.mode));

        // Lattice meet algebra for narrow().
        prop_assert_eq!(a.narrow(&b), b.narrow(&a));
        prop_assert_eq!(a.narrow(&b).narrow(&c), a.narrow(&b.narrow(&c)));
        prop_assert_eq!(a.narrow(&a), a.clone());

        let met = a.narrow(&b);
        prop_assert!(met.scope <= a.scope && met.scope <= b.scope);
        prop_assert!(met.mode <= a.mode && met.mode <= b.mode);

        // Partition digest is deterministic and binds world_id.
        let d1 = a.partition_digest(&world_id, &pk);
        let d2 = a.partition_digest(&world_id, &pk);
        prop_assert_eq!(d1, d2);
        let other_world = format!("{world_id}-other");
        // Production binds world_id into the digest only for the
        // PerWorldUser scope; other scopes are world-independent.
        // The digest binds world_id for PerWorldUser and PerWorld;
        // only PerUser is world-independent.
        if a.scope == StorageScopeKind::PerUser {
            prop_assert_eq!(d1, a.partition_digest(&other_world, &pk));
        } else {
            prop_assert_ne!(d1, a.partition_digest(&other_world, &pk));
        }
    }

    #[test]
    fn preflight_manifest_cbor_json_signature_and_synthesis_symmetry(
        world_id in "world-[a-z]{3,8}",
        release_digest in "[0-9a-f]{16}",
        req_caps in arb_cap_subset(),
        policy in arb_policy(),
        key_seed in any::<[u8; 32]>(),
        seq in 1u64..10_000,
    ) {
        let client_decl = cli_terminal_platform_declaration(id_caps::declaration::ProviderIdentity([3u8; 32]), 1, 1_700_000_000);
        let req_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(req_caps.iter().map(|c| CapExpr::atom(*c)).collect()),
            optional: Vec::new(),
        };
        let host_ceiling = CapOfferSet::from_names(SAFE_CAPS.iter().copied());
        let purity = req_caps.iter().fold(PurityLevel::L1Pure, |acc, name| {
            acc.join(PROVIDER_REGISTRY.min_purity_level_for_name(name))
        });

        let mut manifest = WorldPreflightManifest::build(
            world_id,
            release_digest,
            purity,
            vec![client_decl.platform.clone()],
            &req_doc,
            &host_ceiling,
            None,
            vec![client_decl.clone()],
            Some(policy),
            &PROVIDER_REGISTRY,
        )
        .unwrap();

        manifest.verify_digest().unwrap();
        manifest.validate(&PROVIDER_REGISTRY).unwrap();

        let signing_key = SigningKey::from_bytes(&key_seed);
        manifest.sign(&signing_key).unwrap();
        manifest.verify_signature().unwrap();

        let etag = manifest.etag();
        prop_assert!(manifest.matches_if_none_match(&etag));

        // Canonical CBOR and JSON round-trips preserve digest and signature.
        let cbor = manifest.to_canonical_cbor().unwrap();
        let from_cbor = WorldPreflightManifest::from_canonical_cbor(&cbor, &PROVIDER_REGISTRY).unwrap();
        prop_assert_eq!(from_cbor.manifest_digest_hex(), manifest.manifest_digest_hex());
        from_cbor.verify_signature().unwrap();

        let json = manifest.to_canonical_json().unwrap();
        let from_json = WorldPreflightManifest::from_canonical_json(&json, &PROVIDER_REGISTRY).unwrap();
        prop_assert_eq!(from_json.manifest_digest_hex(), manifest.manifest_digest_hex());

        // Session synthesis succeeds cleanly and satisfies client/server symmetry.
        let denied = BTreeSet::new();
        let request = SessionSynthRequest {
            manifest: &manifest,
            client_platform: &client_decl,
            operator_ceiling: Some(&host_ceiling),
            client_param_ceilings: None,
            user_denied: &denied,
            scanned: None,
            storage_scope_override: None,
            agreed_at_seq: seq,
            previous_agreement: None,
            approval_policy: None,
            workspace_purity: None,
            previous_parity_snapshot: None,
            registry: &PROVIDER_REGISTRY,
        };
        let outcome = synthesize_session_caps(&request).unwrap();
        prop_assert_eq!(outcome.verdict, SynthVerdict::Start);
        let agreement = outcome.agreement.as_ref().unwrap();
        verify_synthesis_symmetry(&outcome, &outcome).unwrap();
    }

    #[test]
    fn world_manifest_round_trip_and_plan_apply_idempotence(
        seed in any::<u64>(),
        grants in arb_cap_subset(),
        ceiling_caps in arb_cap_subset(),
    ) {
        let mut desired = WorldManifest::default();
        desired.seed = Some(seed);
        desired.grants = Some(grants.iter().map(|s| (*s).to_owned()).collect());
        desired.ceiling = fold_reported_ceiling(
            ceiling_caps.iter().map(|s| (*s).to_owned()).collect(),
        );
        desired.schedules = Some(BTreeMap::new());

        desired.validate().unwrap();
        let rt = round_trip(&desired).unwrap();
        prop_assert_eq!(rt.seed, desired.seed);

        let mut state = WorldState::default();
        let steps = plan(&desired, &state);
        let applied = apply(&steps, &mut state).unwrap();
        prop_assert_eq!(applied, steps.len());

        // Re-planning after apply converges to zero steps.
        let after = plan(&desired, &state);
        prop_assert!(after.is_empty());
    }
}
