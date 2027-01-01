//! Additive cross-module property tests for `id_caps::declaration` and
//! `id_caps::quota_cap` (Run 156, 205932z; Refs #20785, #4403, #25105).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, DeclaredBound, EffectClass, HeartbeatRefusal,
    LifecycleState, ManifestExtension, Provenance, ProviderDeclaration, ProviderIdentity,
    SensitivityClass, SignedManifest, SignedWithdrawal, TtlClass, host_attested_identity,
    project_static,
};
use id_caps::quota_cap::{
    ExactShare, QuotaCapError, RESOURCE_VECTOR_DIMS, ResourceDimension, ResourceVector,
};
use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderSide,
    RequiredScope,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_resource_vector() -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(prop_oneof![
        Just(0u64),
        1u64..=1_000,
        Just(u64::MAX - 1),
        Just(u64::MAX),
    ])
    .prop_map(ResourceVector::from_array)
}

fn arb_positive_vector() -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(prop_oneof![
        1u64..=1_000,
        1_001u64..=100_000,
        Just(u64::MAX)
    ])
    .prop_map(ResourceVector::from_array)
}

fn make_declaration(
    key: &SigningKey,
    instance: &str,
    name: &str,
    epoch: u64,
    manifest_version: u64,
    ttl_class: TtlClass,
    issued_at: u64,
    expires_at: Option<u64>,
) -> ProviderDeclaration {
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        instance: instance.to_owned(),
        name: name.to_owned(),
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World("world-prop".to_owned()),
        ttl_class,
        issued_at,
        expires_at,
        capabilities: vec![CapabilityEntry {
            capability_id: "cap.echo".to_owned(),
            contract_version: ContractVersion { major: 1, minor: 0 },
            argument_schema: "record { msg: string }".to_owned(),
            bounds: vec![DeclaredBound::ArgsBytes(1024)],
            required_scope: RequiredScope::Chat,
            sensitivity_class: SensitivityClass::S1,
            effect_class: EffectClass::Actuation,
            default_ceiling: DefaultCeiling::Excluded,
            store_and_forward: false,
            deprecated: false,
        }],
        extensions: vec![ManifestExtension {
            namespace: "id.display".to_owned(),
            required: false,
            value: "1.0.0".to_owned(),
        }],
    }
}

const fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let rem = a % b;
        a = b;
        b = rem;
    }
    a
}

proptest! {
    #[test]
    fn declaration_canonical_bytes_and_digest_deterministic_and_tamper_sensitive(
        seed in any::<u8>(),
        version in 1u64..=10_000,
        epoch in 0u64..=1_000,
        issued_at in 0u64..=100_000,
        ttl_secs in 1u64..=86_400,
        flip_idx in 0usize..64,
        flip_bit in 0u8..8,
        store_and_forward in any::<bool>(),
        deprecated in any::<bool>(),
    ) {
        let key = signing_key(seed);
        let mut decl = make_declaration(
            &key,
            "inst-a",
            "host.prop.alpha",
            epoch,
            version,
            TtlClass::Heartbeat(ttl_secs),
            issued_at,
            Some(issued_at.saturating_add(ttl_secs).saturating_add(1)),
        );
        if let Some(cap) = decl.capabilities.first_mut() {
            cap.store_and_forward = store_and_forward;
            cap.deprecated = deprecated;
        }

        let bytes_a = decl.canonical_bytes();
        let bytes_b = decl.canonical_bytes();
        prop_assert_eq!(&bytes_a, &bytes_b);

        let digest_a = decl.digest();
        let digest_b = decl.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert_eq!(digest_a.len(), 64);
        prop_assert!(digest_a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let signed = SignedManifest::sign(decl.clone(), &key);
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        // Flipping any bit of the Ed25519 signature must fail verification.
        let mut bad_sig = signed.clone();
        if let Some(slot) = bad_sig.signature.get_mut(flip_idx) {
            *slot ^= 1u8 << flip_bit;
        }
        prop_assert_eq!(bad_sig.verify_signature(), Err(DeclarationRefusal::BadSignature));

        // Mutating a signed field must change digest and fail signature verification.
        let mut tampered = signed;
        tampered.declaration.manifest_version = version.saturating_add(1);
        prop_assert_ne!(tampered.declaration.digest(), digest_a);
        prop_assert_eq!(tampered.verify_signature(), Err(DeclarationRefusal::BadSignature));
    }

    #[test]
    fn declaration_registry_filing_monotonic_version_and_epoch_enforced(
        seed in any::<u8>(),
        epoch1 in 1u64..=100,
        v1 in 2u64..=500,
        v_delta in 1u64..=50,
        e_delta in 1u64..=50,
    ) {
        let key = signing_key(seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let mut registry = DeclarationRegistry::new();

        let d1 = SignedManifest::sign(
            make_declaration(&key, "main", "host.mono", epoch1, v1, TtlClass::Session, 10, Some(1_000)),
            &key,
        );
        let Ok(digest1) = registry.file_signed(&d1, 20) else {
            return Err(TestCaseError::fail("initial valid filing must succeed"));
        };
        prop_assert!(registry.declaration_view().is_empty());
        prop_assert!(registry.resolve_tuple(&identity, "cap.echo", v1).is_none());

        // Same version or lower version in the same epoch must refuse with RollbackVersion.
        let d_same = SignedManifest::sign(
            make_declaration(&key, "main", "host.mono", epoch1, v1, TtlClass::Session, 10, Some(1_000)),
            &key,
        );
        prop_assert_eq!(registry.file_signed(&d_same, 20), Err(DeclarationRefusal::RollbackVersion));

        let d_lower = SignedManifest::sign(
            make_declaration(&key, "main", "host.mono", epoch1, v1 - 1, TtlClass::Session, 10, Some(1_000)),
            &key,
        );
        prop_assert_eq!(registry.file_signed(&d_lower, 20), Err(DeclarationRefusal::RollbackVersion));

        // Lower epoch must refuse with RollbackEpoch.
        let d_old_epoch = SignedManifest::sign(
            make_declaration(&key, "main", "host.mono", epoch1 - 1, v1 + v_delta, TtlClass::Session, 10, Some(1_000)),
            &key,
        );
        prop_assert_eq!(registry.file_signed(&d_old_epoch, 20), Err(DeclarationRefusal::RollbackEpoch));

        // Strictly higher version in the same epoch succeeds and preserves d1 immutably.
        let d2 = SignedManifest::sign(
            make_declaration(&key, "main", "host.mono", epoch1, v1 + v_delta, TtlClass::Session, 10, Some(1_000)),
            &key,
        );
        let Ok(digest2) = registry.file_signed(&d2, 20) else {
            return Err(TestCaseError::fail("higher version filing must succeed"));
        };
        prop_assert_ne!(&digest1, &digest2);

        // Strictly higher epoch resets version floor and succeeds.
        let d3 = SignedManifest::sign(
            make_declaration(&key, "main", "host.mono", epoch1 + e_delta, 1, TtlClass::Session, 10, Some(1_000)),
            &key,
        );
        let Ok(digest3) = registry.file_signed(&d3, 20) else {
            return Err(TestCaseError::fail("higher epoch filing must succeed"));
        };
        prop_assert!(registry.fetch_by_digest(&digest1).is_some());
        prop_assert!(registry.fetch_by_digest(&digest2).is_some());
        prop_assert!(registry.fetch_by_digest(&digest3).is_some());
    }

    #[test]
    fn declaration_registry_name_collision_and_federation_policy_enforced(
        seed_a in any::<u8>(),
        seed_b in any::<u8>(),
        intent_suffix in 1u32..=10_000,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = signing_key(seed_a);
        let key_b = signing_key(seed_b);
        let mut registry = DeclarationRegistry::new();

        let intent = format!("fed.intent.{intent_suffix}");
        let mut decl_a = make_declaration(
            &key_a,
            "inst-1",
            "host.shared.name",
            1,
            1,
            TtlClass::Session,
            10,
            Some(1_000),
        );
        decl_a.scope = DeclarationScope::Federation(intent.clone());
        let signed_a = SignedManifest::sign(decl_a, &key_a);
        let Ok(digest_a) = registry.file_signed(&signed_a, 20) else {
            return Err(TestCaseError::fail("provider A filing must succeed"));
        };

        // Different provider key claiming the same registry name must be refused.
        let decl_b = make_declaration(
            &key_b,
            "inst-1",
            "host.shared.name",
            1,
            1,
            TtlClass::Session,
            10,
            Some(1_000),
        );
        let signed_b = SignedManifest::sign(decl_b, &key_b);
        prop_assert_eq!(registry.file_signed(&signed_b, 20), Err(DeclarationRefusal::NameCollision));

        // Federation-scoped manifest cannot be admitted until scope is locally allowed.
        prop_assert_eq!(
            registry.admit(&digest_a, "reg-admin", 30),
            Err(DeclarationRefusal::FederationScopeNotConfigured)
        );
        prop_assert_eq!(registry.allow_federation_scope(&intent), Ok(()));
        let Ok(admission) = registry.admit(&digest_a, "reg-admin", 30) else {
            return Err(TestCaseError::fail("admission after allow_federation_scope must succeed"));
        };
        prop_assert_eq!(admission.ceiling, DefaultCeiling::Excluded);

        // Client-side manifest outside client namespace must be refused.
        let mut bad_client = make_declaration(
            &key_b,
            "inst-2",
            "host.wrong.ns",
            1,
            1,
            TtlClass::Session,
            10,
            Some(1_000),
        );
        bad_client.side = ProviderSide::Client;
        let signed_bad_client = SignedManifest::sign(bad_client, &key_b);
        prop_assert_eq!(
            registry.file_signed(&signed_bad_client, 20),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // Client-side manifest inside client namespace with Included ceiling must be refused.
        let mut bad_ceiling = make_declaration(
            &key_b,
            "inst-3",
            &format!("{CLIENT_PROVIDER_NAMESPACE}prop.cap"),
            1,
            1,
            TtlClass::Session,
            10,
            Some(1_000),
        );
        bad_ceiling.side = ProviderSide::Client;
        if let Some(cap) = bad_ceiling.capabilities.first_mut() {
            cap.default_ceiling = DefaultCeiling::Included;
        }
        let signed_bad_ceiling = SignedManifest::sign(bad_ceiling, &key_b);
        prop_assert_eq!(
            registry.file_signed(&signed_bad_ceiling, 20),
            Err(DeclarationRefusal::ProhibitedContent)
        );
    }

    #[test]
    fn declaration_lifecycle_supersession_suspend_resume_and_signed_withdrawal(
        seed in any::<u8>(),
        wrong_seed in any::<u8>(),
        v1 in 1u64..=100,
        v_step in 1u64..=50,
    ) {
        prop_assume!(seed != wrong_seed);
        let key = signing_key(seed);
        let wrong_key = signing_key(wrong_seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let mut registry = DeclarationRegistry::new();

        let s1 = SignedManifest::sign(
            make_declaration(&key, "node-1", "host.life", 1, v1, TtlClass::Session, 10, Some(5_000)),
            &key,
        );
        let s2 = SignedManifest::sign(
            make_declaration(&key, "node-1", "host.life", 1, v1 + v_step, TtlClass::Session, 10, Some(5_000)),
            &key,
        );
        let Ok(d1) = registry.file_signed(&s1, 20) else {
            return Err(TestCaseError::fail("v1 filing must succeed"));
        };
        let Ok(d2) = registry.file_signed(&s2, 20) else {
            return Err(TestCaseError::fail("v2 filing must succeed"));
        };

        prop_assert!(registry.admit(&d1, "reg", 25).is_ok());
        prop_assert_eq!(registry.mark_live(&d1), Ok(()));
        prop_assert_eq!(registry.declaration_view().len(), 1);

        // Suspend hides from discovery view while keeping grant-binding resolution intact.
        prop_assert_eq!(registry.suspend(&d1), Ok(()));
        prop_assert!(registry.declaration_view().is_empty());
        let resolved_suspended = registry.resolve_tuple(&identity, "cap.echo", v1);
        prop_assert_eq!(resolved_suspended.as_deref(), Some(d1.as_str()));

        // Resume restores discovery visibility.
        prop_assert_eq!(registry.resume(&d1), Ok(()));
        prop_assert_eq!(registry.declaration_view().len(), 1);

        // Going live on v2 supersedes v1; v1 remains fetchable and grant-resolvable.
        prop_assert!(registry.admit(&d2, "reg", 30).is_ok());
        prop_assert_eq!(registry.mark_live(&d2), Ok(()));
        let Some(rec1) = registry.fetch_by_digest(&d1) else {
            return Err(TestCaseError::fail("v1 record must remain fetchable"));
        };
        prop_assert_eq!(rec1.state, LifecycleState::Superseded);
        let resolved_v1 = registry.resolve_tuple(&identity, "cap.echo", v1);
        prop_assert_eq!(resolved_v1.as_deref(), Some(d1.as_str()));
        prop_assert_eq!(registry.declaration_view().len(), 1);
        let view_after_live = registry.declaration_view();
        prop_assert_eq!(view_after_live[0].digest.as_str(), d2.as_str());

        // Forged withdrawal under wrong key must be refused.
        let forged = SignedWithdrawal::sign(identity, "node-1".to_owned(), 1, v1 + v_step, &wrong_key);
        prop_assert_eq!(registry.withdraw(&forged), Err(DeclarationRefusal::BadSignature));

        // Genuine withdrawal tombstones v2 and clears it from discovery and resolution.
        let genuine = SignedWithdrawal::sign(identity, "node-1".to_owned(), 1, v1 + v_step, &key);
        prop_assert_eq!(registry.withdraw(&genuine), Ok(()));
        let Some(rec2) = registry.fetch_by_digest(&d2) else {
            return Err(TestCaseError::fail("v2 record must remain fetchable after tombstone"));
        };
        prop_assert_eq!(rec2.state, LifecycleState::Tombstoned);
        prop_assert!(registry.declaration_view().is_empty());
        prop_assert!(registry.resolve_tuple(&identity, "cap.echo", v1 + v_step).is_none());
    }

    #[test]
    fn declaration_heartbeat_and_session_liveness_expiry_invariants(
        seed in any::<u8>(),
        interval in 4u64..=1_000,
        session_num in 1u32..=10_000,
    ) {
        let key = signing_key(seed);
        let mut registry = DeclarationRegistry::new();

        // Production contract: signed expiry is exclusive — a declaration
        // is Expired at or after `expires_at` (`expiry <= now` in
        // `file_signed`, `mark_live_with_heartbeat_at`,
        // `refresh_verified_heartbeat`, and `tick`; cf. the unit tests
        // `heartbeat_never_extends_the_signed_expiry` and
        // `expiry_is_absolute_and_terminal`, which hit the exact instant).
        // The signed expiry must therefore lie strictly after every
        // timestamp used below, so the heartbeat assertions isolate the
        // heartbeat deadline instead of the absolute expiry. The old
        // `100 + interval * 5` violated that for `interval == 4`: expiry
        // was exactly 120, so `mark_live_with_heartbeat_at(.., 120)`
        // correctly returned `Err(Expired)`, not `Ok(())`. Anchoring the
        // five intervals at the go-live time (120) also keeps the later
        // steps (`t_ok + interval == 120 + interval / 2 + interval`)
        // strictly before expiry for every `interval >= 4`.
        let hb_decl = SignedManifest::sign(
            make_declaration(
                &key,
                "hb-inst",
                "host.hb",
                1,
                1,
                TtlClass::Heartbeat(interval),
                100,
                Some(120 + interval * 5),
            ),
            &key,
        );
        let Ok(hb_digest) = registry.file_signed(&hb_decl, 100) else {
            return Err(TestCaseError::fail("heartbeat filing must succeed"));
        };
        prop_assert!(registry.admit(&hb_digest, "reg", 120).is_ok());

        // Clock regression before admission time must refuse.
        prop_assert_eq!(
            registry.mark_live_with_heartbeat_at(&hb_digest, 119),
            Err(HeartbeatRefusal::ClockRegressed)
        );
        prop_assert_eq!(registry.mark_live_with_heartbeat_at(&hb_digest, 120), Ok(()));

        // Backward clock on refresh must refuse.
        prop_assert_eq!(
            registry.refresh_verified_heartbeat(&hb_digest, 119),
            Err(HeartbeatRefusal::ClockRegressed)
        );
        // Refresh strictly before deadline succeeds.
        let t_ok = 120 + (interval / 2);
        prop_assert_eq!(registry.refresh_verified_heartbeat(&hb_digest, t_ok), Ok(()));
        // Refresh at or beyond interval from t_ok refuses with Expired.
        prop_assert_eq!(
            registry.refresh_verified_heartbeat(&hb_digest, t_ok + interval),
            Err(HeartbeatRefusal::Expired)
        );

        // Tick at deadline marks Stale, and sweep_tombstones transitions Stale -> Tombstoned.
        registry.tick(t_ok + interval);
        let Some(stale_rec) = registry.fetch_by_digest(&hb_digest) else {
            return Err(TestCaseError::fail("hb record missing after tick"));
        };
        prop_assert_eq!(stale_rec.state, LifecycleState::Stale);
        registry.sweep_tombstones();
        let Some(tomb_rec) = registry.fetch_by_digest(&hb_digest) else {
            return Err(TestCaseError::fail("hb record missing after sweep"));
        };
        prop_assert_eq!(tomb_rec.state, LifecycleState::Tombstoned);

        // Session-bound declaration lifecycle and closed-session non-reuse.
        let sess_id = format!("sess-{session_num}");
        let sess_decl = SignedManifest::sign(
            make_declaration(&key, "sess-inst", "host.hb", 1, 2, TtlClass::Session, 100, None),
            &key,
        );
        let Ok(sess_digest) = registry.file_signed(&sess_decl, 110) else {
            return Err(TestCaseError::fail("session filing must succeed"));
        };
        prop_assert!(registry.admit(&sess_digest, "reg", 120).is_ok());
        prop_assert_eq!(registry.mark_live_for_session(&sess_digest, &sess_id), Ok(()));
        prop_assert_eq!(registry.end_session(&sess_id), 1);
        prop_assert_eq!(registry.end_session(&sess_id), 0);

        let sess_decl2 = SignedManifest::sign(
            make_declaration(&key, "sess-inst", "host.hb", 1, 3, TtlClass::Session, 100, None),
            &key,
        );
        let Ok(sess_digest2) = registry.file_signed(&sess_decl2, 110) else {
            return Err(TestCaseError::fail("second session filing must succeed"));
        };
        prop_assert!(registry.admit(&sess_digest2, "reg", 120).is_ok());
        prop_assert_eq!(
            registry.mark_live_for_session(&sess_digest2, &sess_id),
            Err(DeclarationRefusal::ProhibitedContent)
        );
    }

    #[test]
    fn declaration_static_projection_and_host_attested_identity_invariants(
        label in "[a-z][a-z0-9._-]{1,24}",
    ) {
        let id_a = host_attested_identity(&label);
        let id_b = host_attested_identity(&label);
        prop_assert_eq!(id_a, id_b);
        let hex = id_a.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let mut registry = DeclarationRegistry::new();
        let digests = registry.load_static_catalog(&PROVIDER_REGISTRY);
        prop_assert_eq!(digests.len(), PROVIDER_REGISTRY.entries().len());
        prop_assert_eq!(registry.default_ceiling_names(), PROVIDER_REGISTRY.default_ceiling_names());

        let view_names: BTreeSet<String> = registry
            .declaration_view()
            .into_iter()
            .map(|card| card.name)
            .collect();
        prop_assert_eq!(view_names, PROVIDER_REGISTRY.catalog_names());

        for (entry, digest) in PROVIDER_REGISTRY.entries().iter().zip(digests.iter()) {
            let projected = project_static(entry);
            prop_assert_eq!(projected.digest(), digest.clone());
            let Some(rec) = registry.fetch_by_digest(digest) else {
                return Err(TestCaseError::fail("projected static record missing"));
            };
            prop_assert_eq!(rec.provenance, Provenance::HostAttested);
            prop_assert_eq!(rec.state, LifecycleState::Live);
            prop_assert_eq!(rec.declaration.ttl_class, TtlClass::Static);
        }
    }

    #[test]
    fn resource_vector_array_roundtrip_and_zero_predicates(
        vec in arb_resource_vector(),
    ) {
        let arr = vec.as_array();
        prop_assert_eq!(arr.len(), RESOURCE_VECTOR_DIMS);
        prop_assert_eq!(ResourceVector::from_array(arr), vec);

        for (idx, dim) in ResourceDimension::ALL.iter().enumerate() {
            prop_assert_eq!(vec.get(*dim), arr[idx]);
        }

        let all_zero = arr.iter().all(|&x| x == 0);
        let any_zero = arr.iter().any(|&x| x == 0);
        prop_assert_eq!(vec.is_zero(), all_zero);
        prop_assert_eq!(vec.has_zero_dimension(), any_zero);
        prop_assert_eq!(vec.all_nonzero(), !any_zero);

        match vec.first_zero_dimension() {
            None => prop_assert!(!any_zero),
            Some(first_dim) => {
                prop_assert_eq!(vec.get(first_dim), 0);
                for dim in ResourceDimension::ALL {
                    if dim == first_dim {
                        break;
                    }
                    prop_assert!(vec.get(dim) > 0);
                }
            }
        }
    }

    #[test]
    fn resource_vector_checked_and_saturating_arithmetic_laws(
        a in arb_resource_vector(),
        b in arb_resource_vector(),
    ) {
        // Commutativity and zero identity of checked_add.
        prop_assert_eq!(a.checked_add(b), b.checked_add(a));
        prop_assert_eq!(a.checked_add(ResourceVector::ZERO), Some(a));

        // Exact inverse between checked_add and checked_sub.
        if let Some(sum) = a.checked_add(b) {
            prop_assert_eq!(sum.checked_sub(b), Some(a));
            prop_assert_eq!(sum.checked_sub(a), Some(b));
            prop_assert!(a.is_dominated_by(&sum));
            prop_assert!(b.is_dominated_by(&sum));
        }

        // checked_sub succeeds iff b <= a.
        prop_assert_eq!(a.checked_sub(b).is_some(), b.is_dominated_by(&a));

        // saturating_sub properties.
        let sat = a.saturating_sub(b);
        prop_assert!(sat.is_dominated_by(&a));
        if let Some(exact) = a.checked_sub(b) {
            prop_assert_eq!(sat, exact);
        }
        if a.is_dominated_by(&b) {
            prop_assert_eq!(sat, ResourceVector::ZERO);
        }

        // Scalar multiplication identities.
        prop_assert_eq!(a.checked_mul_scalar(0), Some(ResourceVector::ZERO));
        prop_assert_eq!(a.checked_mul_scalar(1), Some(a));
    }

    #[test]
    fn resource_vector_dominance_and_component_min_lattice(
        a in arb_resource_vector(),
        b in arb_resource_vector(),
        c in arb_resource_vector(),
    ) {
        // Partial order reflexivity and antisymmetry.
        prop_assert!(a.is_dominated_by(&a));
        if a.is_dominated_by(&b) && b.is_dominated_by(&a) {
            prop_assert_eq!(a, b);
        }
        if a.is_dominated_by(&b) && b.is_dominated_by(&c) {
            prop_assert!(a.is_dominated_by(&c));
        }

        // Meet-semilattice laws for component_min.
        let m = a.component_min(b);
        prop_assert_eq!(m, b.component_min(a));
        prop_assert_eq!(a.component_min(a), a);
        prop_assert!(m.is_dominated_by(&a));
        prop_assert!(m.is_dominated_by(&b));
        if c.is_dominated_by(&a) && c.is_dominated_by(&b) {
            prop_assert!(c.is_dominated_by(&m));
        }

        // first_exceeding_dimension consistency.
        match a.first_exceeding_dimension(&b) {
            None => prop_assert!(a.is_dominated_by(&b)),
            Some((dim, self_val, ceil_val)) => {
                prop_assert!(!a.is_dominated_by(&b));
                prop_assert_eq!(self_val, a.get(dim));
                prop_assert_eq!(ceil_val, b.get(dim));
                prop_assert!(self_val > ceil_val);
            }
        }
    }

    #[test]
    fn exact_share_canonical_reduction_and_total_order(
        num_a in any::<u64>(),
        den_a in 1u64..=u64::MAX,
        num_b in any::<u64>(),
        den_b in 1u64..=u64::MAX,
        scale in 1u64..=1_000,
    ) {
        prop_assert!(ExactShare::new(num_a, 0).is_none());
        prop_assert_eq!(ExactShare::new(0, den_a), Some(ExactShare::ZERO));

        let Some(sa) = ExactShare::new(num_a, den_a) else {
            return Err(TestCaseError::fail("positive denominator must construct ExactShare"));
        };
        let Some(sb) = ExactShare::new(num_b, den_b) else {
            return Err(TestCaseError::fail("positive denominator must construct ExactShare"));
        };

        // Lowest-terms canonicalization and exact rational equality.
        prop_assert!(sa.denominator() >= 1);
        if sa.is_zero() {
            prop_assert_eq!(sa.numerator(), 0);
            prop_assert_eq!(sa.denominator(), 1);
        } else {
            prop_assert_eq!(gcd_u64(sa.numerator(), sa.denominator()), 1);
        }
        prop_assert_eq!(
            u128::from(sa.numerator()) * u128::from(den_a),
            u128::from(num_a) * u128::from(sa.denominator())
        );

        // Scaling invariance without overflow.
        if let (Some(sn), Some(sd)) = (num_a.checked_mul(scale), den_a.checked_mul(scale)) {
            prop_assert_eq!(ExactShare::new(sn, sd), Some(sa));
        }

        // Ordering matches exact u128 cross-multiplication and exceeds_one matches > ONE.
        let lhs = u128::from(num_a) * u128::from(den_b);
        let rhs = u128::from(num_b) * u128::from(den_a);
        prop_assert_eq!(sa.cmp(&sb), lhs.cmp(&rhs));
        prop_assert_eq!(sa == sb, lhs == rhs);
        prop_assert_eq!(sa.exceeds_one(), sa > ExactShare::ONE);
    }

    #[test]
    fn resource_vector_dominant_dimension_and_share_invariants(
        demand in arb_resource_vector(),
        pool in arb_resource_vector(),
    ) {
        match pool.first_zero_dimension() {
            Some(zero_dim) => {
                prop_assert_eq!(
                    demand.dominant_dimension(&pool),
                    Err(QuotaCapError::ZeroPoolDimension { dimension: zero_dim })
                );
                prop_assert_eq!(
                    demand.dominant_share(&pool),
                    Err(QuotaCapError::ZeroPoolDimension { dimension: zero_dim })
                );
            }
            None => {
                let Ok((best_dim, best_share)) = demand.dominant_dimension(&pool) else {
                    return Err(TestCaseError::fail("all-nonzero pool must compute dominant_dimension"));
                };
                prop_assert_eq!(demand.dominant_share(&pool), Ok(best_share));

                let Some(expected_best) = ExactShare::new(demand.get(best_dim), pool.get(best_dim)) else {
                    return Err(TestCaseError::fail("positive pool dim must yield ExactShare"));
                };
                prop_assert_eq!(best_share, expected_best);

                let mut seen_best = false;
                for dim in ResourceDimension::ALL {
                    let Some(share) = ExactShare::new(demand.get(dim), pool.get(dim)) else {
                        return Err(TestCaseError::fail("positive pool dim must yield ExactShare"));
                    };
                    prop_assert!(share <= best_share);
                    if dim == best_dim {
                        seen_best = true;
                    } else if !seen_best {
                        // Ties break deterministically by earliest ResourceDimension::ALL index.
                        prop_assert!(share < best_share);
                    }
                }
                prop_assert_eq!(demand.is_dominated_by(&pool), !best_share.exceeds_one());
            }
        }
    }

    #[test]
    fn resource_vector_max_tasks_fitting_exactness(
        pool in arb_positive_vector(),
        demand in arb_resource_vector(),
    ) {
        prop_assert_eq!(pool.max_tasks_fitting(&ResourceVector::ZERO), None);

        if demand.is_zero() {
            prop_assert_eq!(pool.max_tasks_fitting(&demand), None);
        } else {
            let Some(k) = pool.max_tasks_fitting(&demand) else {
                return Err(TestCaseError::fail("non-zero demand must yield Some(k)"));
            };
            let Some(used) = demand.checked_mul_scalar(k) else {
                return Err(TestCaseError::fail("k * demand must not overflow when fitting in pool"));
            };
            prop_assert!(used.is_dominated_by(&pool));

            if let Some(k_plus_one) = k.checked_add(1) {
                let fits_more = demand
                    .checked_mul_scalar(k_plus_one)
                    .is_some_and(|next_used| next_used.is_dominated_by(&pool));
                prop_assert!(!fits_more);
            }
        }
    }
}
