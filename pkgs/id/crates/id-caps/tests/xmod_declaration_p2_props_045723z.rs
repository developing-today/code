//! Pass-2 property-based tests for `declaration` invariants (`2027-01-01T06:08:50Z`,
//! resuming `045723z` claim; Refs #5898, Refs #8362).
//!
//! Covers:
//! - Canonical encoding determinism, 64-char hex digest, and Ed25519 signature
//!   tamper-evidence.
//! - Filing refusal order (`UnknownFormatVersion`, `BadSignature`,
//!   `NameCollision`, `RollbackEpoch`, `RollbackVersion`, `ExpiredManifest`).
//! - F13.7 side-contract rules (`ProviderSide::Client` vs `ProviderSide::Host`)
//!   and prohibited/required extension namespace validation.
//! - Local federation-scope gating and runtime `DefaultCeiling::Excluded`
//!   admission posture.
//! - Heartbeat activation, clock-regression rejection, refresh boundaries, and
//!   `tick` -> `Stale` -> `sweep_tombstones` -> `Tombstoned` transitions.
//! - Session binding, `end_session` isolation/idempotence, and closed-session
//!   reuse rejection.
//! - Version supersession, `resolve_tuple` retention (I4), and authenticated
//!   `SignedWithdrawal` tombstoning.

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, DeclaredBound, EffectClass, HeartbeatRefusal,
    LifecycleState, ManifestExtension, ProviderDeclaration, ProviderIdentity, SensitivityClass,
    SignedManifest, SignedWithdrawal, TtlClass,
};
use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, ProviderKind, ProviderSide, RequiredScope,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> (SigningKey, ProviderIdentity) {
    let key = SigningKey::from_bytes(&seed);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    (key, identity)
}

fn base_capability(cap_id: String, ceiling: DefaultCeiling) -> CapabilityEntry {
    CapabilityEntry {
        capability_id: cap_id,
        contract_version: ContractVersion { major: 1, minor: 0 },
        argument_schema: "record { value: string }".to_owned(),
        bounds: vec![DeclaredBound::ArgsBytes(1024), DeclaredBound::Items(16)],
        required_scope: RequiredScope::Join,
        sensitivity_class: SensitivityClass::S1,
        effect_class: EffectClass::Observation,
        default_ceiling: ceiling,
        store_and_forward: false,
        deprecated: false,
    }
}

fn base_host_declaration(
    provider: ProviderIdentity,
    instance: String,
    name: String,
    epoch: u64,
    manifest_version: u64,
    ttl_class: TtlClass,
    issued_at: u64,
    expires_at: Option<u64>,
) -> ProviderDeclaration {
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider,
        instance,
        name,
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World("world-alpha".to_owned()),
        ttl_class,
        issued_at,
        expires_at,
        capabilities: vec![base_capability(
            "cap.alpha".to_owned(),
            DefaultCeiling::Excluded,
        )],
        extensions: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_canonical_bytes_and_digest_deterministic_and_tamper_evident(
        seed in any::<[u8; 32]>(),
        instance in "[a-z0-9-]{1,12}",
        name_suffix in "[a-z0-9]{1,12}",
        epoch in 1u64..1000,
        version in 1u64..1000,
        issued_at in 1u64..10_000,
        sig_byte_idx in 0usize..64,
        sig_bit_mask in 1u8..=u8::MAX,
    ) {
        let (key, identity) = make_key(seed);
        let decl = base_host_declaration(
            identity,
            instance,
            format!("host.{name_suffix}"),
            epoch,
            version,
            TtlClass::Static,
            issued_at,
            Some(issued_at.saturating_add(3600)),
        );

        let bytes_a = decl.canonical_bytes();
        let bytes_b = decl.canonical_bytes();
        prop_assert_eq!(&bytes_a, &bytes_b);

        let digest = decl.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(digest, decl.digest());

        let signed = SignedManifest::sign(decl.clone(), &key);
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        // Tampering with signature bytes must fail verification.
        let mut tampered_sig = signed.clone();
        tampered_sig.signature[sig_byte_idx] ^= sig_bit_mask;
        let sig_res = tampered_sig.verify_signature();
        prop_assert_eq!(sig_res, Err(DeclarationRefusal::BadSignature));
        if let Err(err) = sig_res {
            prop_assert_eq!(err.code(), "declaration.bad_signature");
        }

        // Tampering with a signed field must also fail verification.
        let mut tampered_field = signed;
        tampered_field.declaration.manifest_version = version.wrapping_add(1);
        prop_assert_ne!(decl.digest(), tampered_field.declaration.digest());
        prop_assert_eq!(
            tampered_field.verify_signature(),
            Err(DeclarationRefusal::BadSignature)
        );
    }

    #[test]
    fn prop_file_signed_refusal_order_and_forward_only_version_epoch(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        bad_format in 2u32..100,
        epoch in 2u64..100,
        v1 in 2u64..100,
        v_rollback_delta in 0u64..2,
        v_advance_delta in 1u64..20,
    ) {
        prop_assume!(seed_a != seed_b);
        let (key_a, id_a) = make_key(seed_a);
        let (key_b, id_b) = make_key(seed_b);
        let mut reg = DeclarationRegistry::new();

        // Unknown format version is rejected before signature checks.
        let mut bad_fmt_decl = base_host_declaration(
            id_a,
            "inst-1".to_owned(),
            "host.service".to_owned(),
            epoch,
            v1,
            TtlClass::Static,
            100,
            None,
        );
        bad_fmt_decl.format_version = bad_format;
        let bad_fmt_signed = SignedManifest {
            declaration: bad_fmt_decl,
            signature: [0u8; 64],
        };
        prop_assert_eq!(
            reg.file_signed(&bad_fmt_signed, 100),
            Err(DeclarationRefusal::UnknownFormatVersion)
        );

        // Valid baseline filing.
        let d1 = base_host_declaration(
            id_a,
            "inst-1".to_owned(),
            "host.service".to_owned(),
            epoch,
            v1,
            TtlClass::Static,
            100,
            Some(500),
        );
        let s1 = SignedManifest::sign(d1, &key_a);
        let d1_res = reg.file_signed(&s1, 100);
        prop_assert!(d1_res.is_ok());

        // Different provider reusing the same name -> NameCollision.
        let d_collide = base_host_declaration(
            id_b,
            "inst-1".to_owned(),
            "host.service".to_owned(),
            epoch,
            v1.saturating_add(1),
            TtlClass::Static,
            100,
            None,
        );
        let s_collide = SignedManifest::sign(d_collide, &key_b);
        prop_assert_eq!(
            reg.file_signed(&s_collide, 100),
            Err(DeclarationRefusal::NameCollision)
        );

        // Same epoch, manifest_version <= v1 -> RollbackVersion.
        let d_rb_ver = base_host_declaration(
            id_a,
            "inst-1".to_owned(),
            "host.service".to_owned(),
            epoch,
            v1.saturating_sub(v_rollback_delta),
            TtlClass::Static,
            100,
            None,
        );
        let s_rb_ver = SignedManifest::sign(d_rb_ver, &key_a);
        prop_assert_eq!(
            reg.file_signed(&s_rb_ver, 100),
            Err(DeclarationRefusal::RollbackVersion)
        );

        // Lower epoch -> RollbackEpoch.
        let d_rb_epoch = base_host_declaration(
            id_a,
            "inst-1".to_owned(),
            "host.service".to_owned(),
            epoch - 1,
            v1.saturating_add(v_advance_delta),
            TtlClass::Static,
            100,
            None,
        );
        let s_rb_epoch = SignedManifest::sign(d_rb_epoch, &key_a);
        prop_assert_eq!(
            reg.file_signed(&s_rb_epoch, 100),
            Err(DeclarationRefusal::RollbackEpoch)
        );

        // Higher epoch succeeds even with version reset to 1.
        let d_next_epoch = base_host_declaration(
            id_a,
            "inst-1".to_owned(),
            "host.service".to_owned(),
            epoch.saturating_add(1),
            1,
            TtlClass::Static,
            100,
            None,
        );
        let s_next_epoch = SignedManifest::sign(d_next_epoch, &key_a);
        prop_assert!(reg.file_signed(&s_next_epoch, 100).is_ok());
    }

    #[test]
    fn prop_side_contract_and_extension_prohibition_invariants(
        seed in any::<[u8; 32]>(),
        suffix in "[a-z0-9]{1,10}",
        prohibited_idx in 0usize..9,
        ext_sub in "[a-z0-9]{1,8}",
    ) {
        const PROHIBITED: [&str; 9] = [
            "credential",
            "credentials",
            "secret",
            "secrets",
            "grant",
            "grants",
            "code",
            "endpoint",
            "endpoints",
        ];
        let (key, id) = make_key(seed);
        let mut reg = DeclarationRegistry::new();

        // Client provider outside client namespace -> ProhibitedContent.
        let mut bad_client_ns = base_host_declaration(
            id,
            "inst-c1".to_owned(),
            format!("host.{suffix}"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        bad_client_ns.side = ProviderSide::Client;
        let signed = SignedManifest::sign(bad_client_ns, &key);
        prop_assert_eq!(
            reg.file_signed(&signed, 10),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // Client provider with DefaultCeiling::Included -> ProhibitedContent.
        let mut bad_client_ceil = base_host_declaration(
            id,
            "inst-c2".to_owned(),
            format!("{CLIENT_PROVIDER_NAMESPACE}{suffix}"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        bad_client_ceil.side = ProviderSide::Client;
        bad_client_ceil.capabilities = vec![base_capability(
            "cap.c".to_owned(),
            DefaultCeiling::Included,
        )];
        let signed_ceil = SignedManifest::sign(bad_client_ceil, &key);
        prop_assert_eq!(
            reg.file_signed(&signed_ceil, 10),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // Host provider inside client namespace -> ProhibitedContent.
        let bad_host_ns = base_host_declaration(
            id,
            "inst-h1".to_owned(),
            format!("{CLIENT_PROVIDER_NAMESPACE}{suffix}"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        let signed_host = SignedManifest::sign(bad_host_ns, &key);
        prop_assert_eq!(
            reg.file_signed(&signed_host, 10),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // Prohibited extension root -> ProhibitedContent.
        let mut prohib_ext = base_host_declaration(
            id,
            "inst-ext".to_owned(),
            format!("host.ext.{suffix}"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        prohib_ext.extensions.push(ManifestExtension {
            namespace: format!("{}.{ext_sub}", PROHIBITED[prohibited_idx]),
            required: false,
            value: "payload".to_owned(),
        });
        let signed_prohib = SignedManifest::sign(prohib_ext, &key);
        prop_assert_eq!(
            reg.file_signed(&signed_prohib, 10),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // Unknown required extension -> UnknownRequiredExtension.
        let mut req_ext = base_host_declaration(
            id,
            "inst-ext".to_owned(),
            format!("host.ext.{suffix}"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        req_ext.extensions.push(ManifestExtension {
            namespace: format!("vendor.{ext_sub}"),
            required: true,
            value: "v1".to_owned(),
        });
        let signed_req_ext = SignedManifest::sign(req_ext, &key);
        prop_assert_eq!(
            reg.file_signed(&signed_req_ext, 10),
            Err(DeclarationRefusal::UnknownRequiredExtension)
        );

        // Unknown optional (non-prohibited) extension -> accepted.
        let mut opt_ext = base_host_declaration(
            id,
            "inst-ext".to_owned(),
            format!("host.ext.{suffix}"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        opt_ext.extensions.push(ManifestExtension {
            namespace: format!("vendor.{ext_sub}"),
            required: false,
            value: "v1".to_owned(),
        });
        let signed_opt_ext = SignedManifest::sign(opt_ext, &key);
        prop_assert!(reg.file_signed(&signed_opt_ext, 10).is_ok());
    }

    #[test]
    fn prop_federation_scope_requires_local_policy_and_admit_always_excludes_ceiling(
        seed in any::<[u8; 32]>(),
        intent in "[a-z0-9.-]{1,16}",
        admit_at in 10u64..10_000,
    ) {
        let (key, id) = make_key(seed);
        let mut reg = DeclarationRegistry::new();

        prop_assert_eq!(
            reg.allow_federation_scope("   "),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        let mut decl = base_host_declaration(
            id,
            "fed-1".to_owned(),
            "host.fed".to_owned(),
            1,
            1,
            TtlClass::Static,
            admit_at,
            None,
        );
        decl.scope = DeclarationScope::Federation(intent.clone());
        decl.capabilities = vec![base_capability(
            "cap.fed".to_owned(),
            DefaultCeiling::Included,
        )];
        let signed = SignedManifest::sign(decl, &key);
        let digest_res = reg.file_signed(&signed, admit_at);
        prop_assert!(digest_res.is_ok());
        if let Ok(digest) = digest_res {
            prop_assert_eq!(
                reg.admit(&digest, "admin", admit_at),
                Err(DeclarationRefusal::FederationScopeNotConfigured)
            );
            prop_assert_eq!(reg.allow_federation_scope(intent), Ok(()));
            let admit_res = reg.admit(&digest, "admin", admit_at);
            prop_assert!(admit_res.is_ok());
            if let Ok(admission) = admit_res {
                prop_assert_eq!(admission.ceiling, DefaultCeiling::Excluded);
                prop_assert_eq!(admission.admitted_at, admit_at);
                prop_assert_eq!(admission.manifest_digest, digest);
            }
        }
    }

    #[test]
    fn prop_heartbeat_liveness_clock_regression_refresh_and_tick_expiry(
        seed in any::<[u8; 32]>(),
        admitted_at in 100u64..10_000,
        interval in 2u64..1000,
        ok_offset_pct in 0u64..100,
        late_extra in 0u64..500,
    ) {
        let (key, id) = make_key(seed);
        let mut reg = DeclarationRegistry::new();

        // Zero-interval heartbeat is never tracked.
        let zero_decl = base_host_declaration(
            id,
            "hb-zero".to_owned(),
            "host.hb.zero".to_owned(),
            1,
            1,
            TtlClass::Heartbeat(0),
            admitted_at,
            None,
        );
        let zero_signed = SignedManifest::sign(zero_decl, &key);
        if let Ok(z_digest) = reg.file_signed(&zero_signed, admitted_at) {
            prop_assert!(reg.admit(&z_digest, "admin", admitted_at).is_ok());
            prop_assert_eq!(
                reg.mark_live_with_heartbeat_at(&z_digest, admitted_at),
                Err(HeartbeatRefusal::NotTracked)
            );
        }

        // Valid heartbeat declaration.
        let decl = base_host_declaration(
            id,
            "hb-1".to_owned(),
            "host.hb.one".to_owned(),
            1,
            1,
            TtlClass::Heartbeat(interval),
            admitted_at,
            None,
        );
        let signed = SignedManifest::sign(decl, &key);
        let digest_res = reg.file_signed(&signed, admitted_at);
        prop_assert!(digest_res.is_ok());
        if let Ok(digest) = digest_res {
            prop_assert!(reg.admit(&digest, "admin", admitted_at).is_ok());
            prop_assert_eq!(
                reg.mark_live_with_heartbeat_at(&digest, admitted_at - 1),
                Err(HeartbeatRefusal::ClockRegressed)
            );
            prop_assert_eq!(reg.mark_live_with_heartbeat_at(&digest, admitted_at), Ok(()));

            let ok_delta = (ok_offset_pct * (interval - 1)) / 100;
            let t1 = admitted_at + ok_delta;
            prop_assert_eq!(
                reg.refresh_verified_heartbeat(&digest, admitted_at - 1),
                Err(HeartbeatRefusal::ClockRegressed)
            );
            prop_assert_eq!(reg.refresh_verified_heartbeat(&digest, t1), Ok(()));

            let t_late = t1 + interval + late_extra;
            prop_assert_eq!(
                reg.refresh_verified_heartbeat(&digest, t_late),
                Err(HeartbeatRefusal::Expired)
            );

            reg.tick(t_late);
            if let Some(rec) = reg.fetch_by_digest(&digest) {
                prop_assert_eq!(rec.state, LifecycleState::Stale);
            } else {
                prop_assert!(false, "record must remain fetchable by digest");
            }
            reg.sweep_tombstones();
            if let Some(rec) = reg.fetch_by_digest(&digest) {
                prop_assert_eq!(rec.state, LifecycleState::Tombstoned);
            }
            prop_assert!(reg.declaration_view().iter().all(|c| c.digest != digest));
        }
    }

    #[test]
    fn prop_session_binding_end_session_idempotence_and_closed_session_rejection(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        s1 in "[a-z0-9]{1,12}",
        s2 in "[a-z0-9]{1,12}",
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(s1 != s2);
        let (key_a, id_a) = make_key(seed_a);
        let (key_b, id_b) = make_key(seed_b);
        let mut reg = DeclarationRegistry::new();

        let d_a = base_host_declaration(
            id_a,
            "sess-a".to_owned(),
            "host.sess.a".to_owned(),
            1,
            1,
            TtlClass::Session,
            10,
            None,
        );
        let d_b = base_host_declaration(
            id_b,
            "sess-b".to_owned(),
            "host.sess.b".to_owned(),
            1,
            1,
            TtlClass::Session,
            10,
            None,
        );
        let dig_a_res = reg.file_signed(&SignedManifest::sign(d_a, &key_a), 10);
        let dig_b_res = reg.file_signed(&SignedManifest::sign(d_b, &key_b), 10);
        prop_assert!(dig_a_res.is_ok());
        prop_assert!(dig_b_res.is_ok());

        if let (Ok(dig_a), Ok(dig_b)) = (dig_a_res, dig_b_res) {
            prop_assert!(reg.admit(&dig_a, "admin", 10).is_ok());
            prop_assert!(reg.admit(&dig_b, "admin", 10).is_ok());

            prop_assert_eq!(
                reg.mark_live_for_session(&dig_a, "   "),
                Err(DeclarationRefusal::ProhibitedContent)
            );
            prop_assert_eq!(reg.mark_live_for_session(&dig_a, &s1), Ok(()));
            prop_assert_eq!(reg.mark_live_for_session(&dig_b, &s2), Ok(()));

            prop_assert_eq!(reg.end_session(&s1), 1);
            prop_assert_eq!(reg.end_session(&s1), 0);

            if let Some(rec_a) = reg.fetch_by_digest(&dig_a) {
                prop_assert_eq!(rec_a.state, LifecycleState::Stale);
            }
            if let Some(rec_b) = reg.fetch_by_digest(&dig_b) {
                prop_assert_eq!(rec_b.state, LifecycleState::Live);
            }

            // Reusing closed session s1 for a new version must be refused.
            let d_a2 = base_host_declaration(
                id_a,
                "sess-a".to_owned(),
                "host.sess.a".to_owned(),
                1,
                2,
                TtlClass::Session,
                11,
                None,
            );
            if let Ok(dig_a2) = reg.file_signed(&SignedManifest::sign(d_a2, &key_a), 11) {
                prop_assert!(reg.admit(&dig_a2, "admin", 11).is_ok());
                prop_assert_eq!(
                    reg.mark_live_for_session(&dig_a2, &s1),
                    Err(DeclarationRefusal::ProhibitedContent)
                );
            }
        }
    }

    #[test]
    fn prop_supersession_resolve_tuple_and_signed_withdrawal_lifecycle(
        seed_owner in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        epoch in 1u64..100,
        v1 in 1u64..100,
        delta in 1u64..50,
    ) {
        prop_assume!(seed_owner != seed_other);
        let (key_owner, id_owner) = make_key(seed_owner);
        let (key_other, _id_other) = make_key(seed_other);
        let mut reg = DeclarationRegistry::new();

        let v2 = v1 + delta;
        let d1 = base_host_declaration(
            id_owner,
            "inst-sup".to_owned(),
            "host.sup".to_owned(),
            epoch,
            v1,
            TtlClass::Static,
            10,
            None,
        );
        let d2 = base_host_declaration(
            id_owner,
            "inst-sup".to_owned(),
            "host.sup".to_owned(),
            epoch,
            v2,
            TtlClass::Static,
            20,
            None,
        );

        let dig1_res = reg.file_signed(&SignedManifest::sign(d1, &key_owner), 10);
        prop_assert!(dig1_res.is_ok());
        if let Ok(dig1) = dig1_res {
            // Filed records are neither discoverable nor resolvable.
            prop_assert_eq!(reg.resolve_tuple(&id_owner, "cap.alpha", v1), None);
            prop_assert!(reg.declaration_view().is_empty());

            prop_assert!(reg.admit(&dig1, "admin", 10).is_ok());
            prop_assert_eq!(reg.mark_live(&dig1), Ok(()));
            prop_assert_eq!(
                reg.resolve_tuple(&id_owner, "cap.alpha", v1),
                Some(dig1.clone())
            );

            let dig2_res = reg.file_signed(&SignedManifest::sign(d2, &key_owner), 20);
            prop_assert!(dig2_res.is_ok());
            if let Ok(dig2) = dig2_res {
                prop_assert!(reg.admit(&dig2, "admin", 20).is_ok());
                prop_assert_eq!(reg.mark_live(&dig2), Ok(()));

                // v1 is superseded, v2 is live; v1 still resolves (I4).
                if let Some(rec1) = reg.fetch_by_digest(&dig1) {
                    prop_assert_eq!(rec1.state, LifecycleState::Superseded);
                }
                if let Some(rec2) = reg.fetch_by_digest(&dig2) {
                    prop_assert_eq!(rec2.state, LifecycleState::Live);
                }
                prop_assert_eq!(
                    reg.resolve_tuple(&id_owner, "cap.alpha", v1),
                    Some(dig1)
                );
                prop_assert_eq!(
                    reg.resolve_tuple(&id_owner, "cap.alpha", v2),
                    Some(dig2.clone())
                );
                let live_digests: Vec<String> = reg
                    .declaration_view()
                    .into_iter()
                    .map(|c| c.digest)
                    .collect();
                prop_assert_eq!(live_digests, vec![dig2.clone()]);

                // Forged withdrawal signed by wrong key -> BadSignature.
                let forged = SignedWithdrawal::sign(
                    id_owner,
                    "inst-sup".to_owned(),
                    epoch,
                    v2,
                    &key_other,
                );
                prop_assert_eq!(reg.withdraw(&forged), Err(DeclarationRefusal::BadSignature));

                // Authentic withdrawal tombstones v2 and blocks re-withdrawal.
                let authentic = SignedWithdrawal::sign(
                    id_owner,
                    "inst-sup".to_owned(),
                    epoch,
                    v2,
                    &key_owner,
                );
                prop_assert_eq!(reg.withdraw(&authentic), Ok(()));
                if let Some(rec2) = reg.fetch_by_digest(&dig2) {
                    prop_assert_eq!(rec2.state, LifecycleState::Tombstoned);
                }
                prop_assert_eq!(reg.resolve_tuple(&id_owner, "cap.alpha", v2), None);
                prop_assert!(reg.declaration_view().is_empty());
                prop_assert_eq!(
                    reg.withdraw(&authentic),
                    Err(DeclarationRefusal::UnknownManifest)
                );
            }
        }
    }
}
