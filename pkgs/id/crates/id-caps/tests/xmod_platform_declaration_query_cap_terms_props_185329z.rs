//! Property-based tests for [`id_caps::platform_declaration`] and
//! [`id_caps::query_cap_terms`].
//!
//! Additive cross-module audit suite (Run 178 / `185329z`) covering:
//! - `PlatformDeclaration` canonical encoding determinism, digest stability,
//!   ed25519 signature verification, and tamper detection;
//! - `validate_platform_declaration` precedence (`format_version`, empty
//!   platform, forward-only `epoch`, `expires_at > issued_at`, list
//!   uniqueness, `world_caps::CATALOG` membership, `RESERVED_EXTENSIONS`);
//! - `ReadMode::covers` and `freshness_narrows` partial-order laws;
//! - `QueryCapTerms::attenuate` monotonicity, identity, and refusal cases;
//! - `serve_terms` check precedence (`Expiry` -> `LiveNotGranted` ->
//!   `ViewNamespace` -> `Freshness` -> `Cap`), freshness proof bounds, and
//!   cross-module platform-digest namespace binding.

use ed25519_dalek::SigningKey;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};
use id_caps::query_cap::{QueryCap, ServeError};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadContext, ReadMode, TermsAttenuateError, TermsServeError,
    freshness_narrows, serve_terms,
};
use id_caps::declaration::ProviderIdentity;
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::read_freshness::{FreshnessContract, PolicyView};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn arb_read_mode() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

fn arb_freshness() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0_u64..=600_000_u64).prop_map(|max_age_ms| FreshnessContract::RequireFreshProof {
            max_age_ms,
        }),
    ]
}

fn build_fixture(graph_byte: u8) -> Result<(LogicalGraphId, Snapshot, Query), TestCaseError> {
    let graph_id = LogicalGraphId::new([graph_byte; 32]);
    let other_graph = LogicalGraphId::new([graph_byte.wrapping_add(1); 32]);
    let make_assertion = |g: LogicalGraphId, rec_id: u8| StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [rec_id; 32],
        )),
        index: 0,
        graph: g,
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    let snapshot = Snapshot::new(vec![
        make_assertion(graph_id, 1),
        make_assertion(other_graph, 2),
    ]);
    let subject_var =
        Variable::new("s").map_err(|err| TestCaseError::fail(format!("variable error: {err:?}")))?;
    let query = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph_id),
            subject: Some(TermPattern::Var(subject_var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![subject_var],
        limit: None,
        cursor: None,
    };
    Ok((graph_id, snapshot, query))
}

fn base_platform_decl(
    use_roc_world: bool,
    seed: [u8; 32],
    epoch: u64,
    issued_at: u64,
) -> (SigningKey, PlatformDeclaration) {
    let key = SigningKey::from_bytes(&seed);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let decl = if use_roc_world {
        roc_world_platform_declaration(identity, epoch, issued_at)
    } else {
        gemini_platform_declaration(identity, epoch, issued_at)
    };
    (key, decl)
}

proptest! {
    #[test]
    fn platform_declaration_canonical_digest_and_signature_invariants(
        seed in any::<[u8; 32]>(),
        use_roc_world in any::<bool>(),
        epoch in 1_u64..100_000_u64,
        issued_at in 1_u64..1_900_000_000_u64,
        expiry_delta in prop::option::of(1_u64..10_000_000_u64),
        flip_idx in 0_usize..64_usize,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let (key, mut decl) = base_platform_decl(use_roc_world, seed, epoch, issued_at);
        decl.expires_at = expiry_delta.map(|d| issued_at.saturating_add(d));

        let bytes_a = decl.canonical_bytes();
        let bytes_b = decl.canonical_bytes();
        prop_assert_eq!(&bytes_a, &bytes_b);

        let digest = decl.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert_eq!(signed.digest(), digest);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(None).is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch - 1)).is_ok());

        let mut bad_sig = signed.clone();
        if let Some(slot) = bad_sig.signature.get_mut(flip_idx) {
            *slot ^= flip_mask;
        }
        prop_assert_eq!(bad_sig.verify_signature(), Err(PlatformRefusal::BadSignature));
        prop_assert_eq!(
            bad_sig.verify_and_validate(None),
            Err(PlatformRefusal::BadSignature)
        );

        let mut tampered = signed;
        tampered.declaration.epoch = epoch.wrapping_add(1);
        prop_assert_ne!(tampered.digest(), decl.digest());
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));
    }

    #[test]
    fn platform_declaration_epoch_expiry_and_format_precedence(
        seed in any::<[u8; 32]>(),
        epoch in 0_u64..10_000_u64,
        prev_epoch in 0_u64..10_000_u64,
        issued_at in 1_000_u64..100_000_u64,
        expires_at in 0_u64..200_000_u64,
        now_secs in 0_u64..200_000_u64,
        bad_version in (0_u32..100_u32).prop_filter("must differ from v1", |v| *v != PLATFORM_FORMAT_VERSION),
    ) {
        let (_key, mut decl) = base_platform_decl(false, seed, epoch, issued_at);

        // Wrong format version takes precedence over everything else.
        let mut wrong_ver = decl.clone();
        wrong_ver.format_version = bad_version;
        wrong_ver.platform = "   ".to_owned();
        let ver_err = validate_platform_declaration(&wrong_ver, Some(u64::MAX));
        prop_assert_eq!(ver_err.clone(), Err(PlatformRefusal::UnsupportedFormat(bad_version)));
        if let Err(refusal) = ver_err {
            prop_assert_eq!(refusal.code(), "unsupported_format");
        }

        // Forward-only epoch rule: must be strictly greater than previous_epoch.
        let epoch_res = validate_platform_declaration(&decl, Some(prev_epoch));
        if epoch <= prev_epoch {
            prop_assert_eq!(
                epoch_res.clone(),
                Err(PlatformRefusal::EpochNotForward {
                    previous: prev_epoch,
                    offered: epoch,
                })
            );
            if let Err(refusal) = epoch_res {
                prop_assert_eq!(refusal.code(), "epoch_not_forward");
            }
        } else {
            prop_assert!(epoch_res.is_ok());
        }

        // Expiry validation and is_expired_at boundary (inclusive of expires_at).
        prop_assert!(!decl.is_expired_at(now_secs));
        decl.expires_at = Some(expires_at);
        prop_assert_eq!(decl.is_expired_at(now_secs), now_secs >= expires_at);

        let exp_res = validate_platform_declaration(&decl, None);
        if expires_at <= issued_at {
            prop_assert_eq!(exp_res.clone(), Err(PlatformRefusal::ExpiryNotAfterIssue));
            if let Err(refusal) = exp_res {
                prop_assert_eq!(refusal.code(), "expiry_not_after_issue");
            }
        } else {
            prop_assert!(exp_res.is_ok());
        }
    }

    #[test]
    fn platform_declaration_lists_catalog_and_reserved_extensions(
        seed in any::<[u8; 32]>(),
        use_roc_world in any::<bool>(),
        epoch in 1_u64..1_000_u64,
        issued_at in 1_u64..1_000_000_u64,
        unknown_suffix in "[a-z0-9]{1,8}",
        drop_ext_idx in 0_usize..3_usize,
    ) {
        let (_key, decl) = base_platform_decl(use_roc_world, seed, epoch, issued_at);
        prop_assert!(validate_platform_declaration(&decl, None).is_ok());
        prop_assert_eq!(decl.component_count(), decl.components.len());
        prop_assert_eq!(decl.capability_count(), decl.offered_capabilities.len());
        for comp in &decl.components {
            prop_assert!(decl.provides_component(comp));
        }
        for cap in &decl.offered_capabilities {
            prop_assert!(decl.offers_capability(cap));
        }

        // Whitespace-only platform name is refused.
        let mut blank_platform = decl.clone();
        blank_platform.platform = " \t\n ".to_owned();
        prop_assert_eq!(
            validate_platform_declaration(&blank_platform, None),
            Err(PlatformRefusal::EmptyField("platform"))
        );

        // Empty components list is refused.
        let mut no_components = decl.clone();
        no_components.components.clear();
        prop_assert_eq!(
            validate_platform_declaration(&no_components, None),
            Err(PlatformRefusal::EmptyList("components"))
        );

        // Duplicate component is refused.
        if let Some(first_comp) = decl.components.first().cloned() {
            let mut dup_comp = decl.clone();
            dup_comp.components.push(first_comp.clone());
            prop_assert_eq!(
                validate_platform_declaration(&dup_comp, None),
                Err(PlatformRefusal::DuplicateEntry(first_comp))
            );
        }

        // Unknown capability outside world_caps::CATALOG is refused.
        let bogus_cap = format!("unlisted.cap.{unknown_suffix}");
        let mut bad_cap = decl.clone();
        bad_cap.offered_capabilities.push(bogus_cap.clone());
        prop_assert_eq!(
            validate_platform_declaration(&bad_cap, None),
            Err(PlatformRefusal::UnknownCapability(bogus_cap))
        );

        // Dropping any reserved extension causes ReservedExtensionsMismatch.
        let mut bad_ext = decl;
        if drop_ext_idx < bad_ext.reserved_extensions.len() {
            bad_ext.reserved_extensions.remove(drop_ext_idx);
            prop_assert_eq!(
                validate_platform_declaration(&bad_ext, None),
                Err(PlatformRefusal::ReservedExtensionsMismatch)
            );
        }
        prop_assert_eq!(RESERVED_EXTENSIONS.len(), 3);
    }

    #[test]
    fn read_mode_and_freshness_narrows_partial_order_laws(
        m1 in arb_read_mode(),
        m2 in arb_read_mode(),
        m3 in arb_read_mode(),
        f1 in arb_freshness(),
        f2 in arb_freshness(),
        f3 in arb_freshness(),
    ) {
        // ReadMode::covers partial order + Live is top.
        prop_assert!(m1.covers(m1));
        prop_assert!(ReadMode::Live.covers(m1));
        if m1.covers(m2) && m2.covers(m1) {
            prop_assert_eq!(m1, m2);
        }
        if m1.covers(m2) && m2.covers(m3) {
            prop_assert!(m1.covers(m3));
        }

        // freshness_narrows partial order + ServeAndName is top.
        prop_assert!(freshness_narrows(f1, f1));
        prop_assert!(freshness_narrows(f1, FreshnessContract::ServeAndName));
        if freshness_narrows(f1, f2) && freshness_narrows(f2, f1) {
            prop_assert_eq!(f1, f2);
        }
        if freshness_narrows(f1, f2) && freshness_narrows(f2, f3) {
            prop_assert!(freshness_narrows(f1, f3));
        }
    }

    #[test]
    fn query_cap_terms_attenuate_monotonicity_and_identity(
        graph_byte in 1_u8..250_u8,
        parent_expiry in 100_u64..100_000_u64,
        target_expiry in 0_u64..200_000_u64,
        parent_freshness in arb_freshness(),
        target_freshness in arb_freshness(),
        parent_mode in arb_read_mode(),
        target_mode in arb_read_mode(),
        ns in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let (graph_id, snapshot, query) = build_fixture(graph_byte)?;
        let cap = QueryCap::issue_for_snapshot(graph_id, &query, &snapshot, parent_expiry);
        let parent = QueryCapTerms::new(cap, ns.clone(), parent_freshness, parent_mode);

        // Identity narrowing is a no-op.
        let same = parent
            .attenuate(Narrowing::default())
            .map_err(|e| TestCaseError::fail(format!("default narrowing failed: {e}")))?;
        prop_assert_eq!(&same, &parent);

        // General narrowing follows exact precedence: expiry -> freshness -> mode.
        let res = parent.attenuate(Narrowing {
            expires_at: Some(target_expiry),
            freshness: Some(target_freshness),
            mode: Some(target_mode),
        });

        if target_expiry > parent_expiry {
            prop_assert!(matches!(res, Err(TermsAttenuateError::Expiry(_))));
        } else if !freshness_narrows(target_freshness, parent_freshness) {
            prop_assert_eq!(
                res,
                Err(TermsAttenuateError::LooserFreshness {
                    parent: parent_freshness,
                    requested: target_freshness,
                })
            );
        } else if !parent_mode.covers(target_mode) {
            prop_assert_eq!(res, Err(TermsAttenuateError::WiderMode));
        } else {
            let child = res.map_err(|e| TestCaseError::fail(format!("valid narrowing failed: {e}")))?;
            prop_assert_eq!(child.namespace, ns);
            prop_assert_eq!(child.freshness, target_freshness);
            prop_assert_eq!(child.mode, target_mode);
            prop_assert!(freshness_narrows(child.freshness, parent.freshness));
            prop_assert!(parent.mode.covers(child.mode));
        }
    }

    #[test]
    fn query_cap_terms_serve_precedence_expiry_mode_namespace(
        graph_byte in 1_u8..250_u8,
        expires_at in 10_u64..10_000_u64,
        extra_secs in 0_u64..1_000_u64,
        before_secs in 1_u64..10_u64,
    ) {
        let (graph_id, snapshot, query) = build_fixture(graph_byte)?;
        let cap = QueryCap::issue_for_snapshot(graph_id, &query, &snapshot, expires_at);
        let terms = QueryCapTerms::new(
            cap,
            "ns-expected",
            FreshnessContract::ServeAndName,
            ReadMode::OneShot,
        );
        let wrong_view = PolicyView {
            namespace: "ns-other".to_owned(),
            policy_revision: 1,
            journal_seq: 1,
            confirmed_at_ms: Some(1_000),
        };

        // 1. Expiry beats LiveNotGranted and ViewNamespace.
        let expired_ctx = ReadContext {
            view: &wrong_view,
            presented: None,
            requested: ReadMode::Live,
            now_secs: expires_at.saturating_add(extra_secs),
            now_ms: 2_000,
        };
        let expired_err = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, expired_ctx);
        prop_assert_eq!(
            expired_err.err(),
            Some(TermsServeError::Cap(ServeError::Expired))
        );

        // 2. LiveNotGranted beats ViewNamespace when not expired.
        let valid_now = expires_at.saturating_sub(before_secs);
        let live_ctx = ReadContext {
            view: &wrong_view,
            presented: None,
            requested: ReadMode::Live,
            now_secs: valid_now,
            now_ms: 2_000,
        };
        let live_err = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, live_ctx);
        prop_assert_eq!(live_err.err(), Some(TermsServeError::LiveNotGranted));

        // 3. ViewNamespace fires when expiry and mode pass.
        let ns_ctx = ReadContext {
            view: &wrong_view,
            presented: None,
            requested: ReadMode::OneShot,
            now_secs: valid_now,
            now_ms: 2_000,
        };
        let ns_err = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, ns_ctx);
        prop_assert_eq!(
            ns_err.err(),
            Some(TermsServeError::ViewNamespace {
                cap: "ns-expected".to_owned(),
                view: "ns-other".to_owned(),
            })
        );
    }

    #[test]
    fn query_cap_terms_serve_freshness_and_position_token_invariants(
        graph_byte in 1_u8..250_u8,
        revision in 1_u64..1_000_u64,
        seq in 1_u64..10_000_u64,
        confirmed_at_ms in 1_000_u64..100_000_u64,
        max_age_ms in 0_u64..50_000_u64,
        age_ms in 0_u64..100_000_u64,
    ) {
        let (graph_id, snapshot, query) = build_fixture(graph_byte)?;
        let cap = QueryCap::issue_for_snapshot(graph_id, &query, &snapshot, 10_000);
        let terms_proof = QueryCapTerms::new(
            cap,
            "notes",
            FreshnessContract::RequireFreshProof { max_age_ms },
            ReadMode::Live,
        );

        let now_ms = confirmed_at_ms.saturating_add(age_ms);
        let view = PolicyView {
            namespace: "notes".to_owned(),
            policy_revision: revision,
            journal_seq: seq,
            confirmed_at_ms: Some(confirmed_at_ms),
        };
        let ctx = ReadContext {
            view: &view,
            presented: None,
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms,
        };
        let res = serve_terms(&terms_proof, &query, &snapshot, &Profile::INITIAL, ctx);
        if age_ms <= max_age_ms {
            let served = res.map_err(|e| TestCaseError::fail(format!("fresh read failed: {e}")))?;
            prop_assert_eq!(served.position, view.position());
            prop_assert_eq!(served.complete, served.page.complete);
        } else {
            prop_assert!(matches!(res, Err(TermsServeError::Freshness(_))));
        }

        // Unconfirmed view under RequireFreshProof is refused.
        let unconfirmed = PolicyView {
            namespace: "notes".to_owned(),
            policy_revision: revision,
            journal_seq: seq,
            confirmed_at_ms: None,
        };
        let unconfirmed_ctx = ReadContext {
            view: &unconfirmed,
            presented: None,
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms,
        };
        prop_assert!(matches!(
            serve_terms(&terms_proof, &query, &snapshot, &Profile::INITIAL, unconfirmed_ctx),
            Err(TermsServeError::Freshness(_))
        ));

        // Presenting a token from a strictly newer policy_revision is refused.
        let newer_view = PolicyView {
            namespace: "notes".to_owned(),
            policy_revision: revision.saturating_add(1),
            journal_seq: seq.saturating_add(1),
            confirmed_at_ms: Some(confirmed_at_ms),
        };
        let newer_token = newer_view.position();
        let terms_serve_and_name = QueryCapTerms::new(
            cap,
            "notes",
            FreshnessContract::ServeAndName,
            ReadMode::OneShot,
        );
        let stale_ctx = ReadContext {
            view: &view,
            presented: Some(&newer_token),
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms,
        };
        prop_assert!(matches!(
            serve_terms(&terms_serve_and_name, &query, &snapshot, &Profile::INITIAL, stale_ctx),
            Err(TermsServeError::Freshness(_))
        ));
    }

    #[test]
    fn cross_module_platform_declaration_digest_and_terms_isolation(
        seed in any::<[u8; 32]>(),
        graph_byte in 1_u8..250_u8,
        epoch in 1_u64..10_000_u64,
        issued_at in 1_000_u64..1_000_000_u64,
        max_age_ms in 100_u64..50_000_u64,
    ) {
        let (key, decl_v1) = base_platform_decl(true, seed, epoch, issued_at);
        let signed_v1 = SignedPlatformDeclaration::sign(decl_v1, &key);
        prop_assert!(signed_v1.verify_and_validate(None).is_ok());

        let (_, decl_v2) = base_platform_decl(true, seed, epoch.saturating_add(1), issued_at);
        let signed_v2 = SignedPlatformDeclaration::sign(decl_v2, &key);
        prop_assert!(signed_v2.verify_and_validate(Some(epoch)).is_ok());

        let ns_v1 = signed_v1.digest();
        let ns_v2 = signed_v2.digest();
        prop_assert_ne!(&ns_v1, &ns_v2);

        let (graph_id, snapshot, query) = build_fixture(graph_byte)?;
        let cap = QueryCap::issue_for_snapshot(graph_id, &query, &snapshot, 20_000);
        let terms_v2 = QueryCapTerms::new(
            cap,
            ns_v2.clone(),
            FreshnessContract::RequireFreshProof { max_age_ms },
            ReadMode::Live,
        );
        let attenuated = terms_v2
            .attenuate(Narrowing {
                expires_at: Some(15_000),
                freshness: Some(FreshnessContract::RequireFreshProof {
                    max_age_ms: max_age_ms / 2,
                }),
                mode: Some(ReadMode::OneShot),
            })
            .map_err(|e| TestCaseError::fail(format!("attenuation failed: {e}")))?;

        // PolicyView keyed to v1 digest is rejected by v2-scoped terms.
        let view_v1 = PolicyView {
            namespace: ns_v1.clone(),
            policy_revision: 1,
            journal_seq: 1,
            confirmed_at_ms: Some(5_000),
        };
        let ctx_v1 = ReadContext {
            view: &view_v1,
            presented: None,
            requested: ReadMode::OneShot,
            now_secs: 1_000,
            now_ms: 5_000,
        };
        prop_assert_eq!(
            serve_terms(&attenuated, &query, &snapshot, &Profile::INITIAL, ctx_v1).err(),
            Some(TermsServeError::ViewNamespace {
                cap: ns_v2.clone(),
                view: ns_v1,
            })
        );

        // PolicyView keyed to v2 digest serves cleanly.
        let view_v2 = PolicyView {
            namespace: ns_v2,
            policy_revision: 2,
            journal_seq: 5,
            confirmed_at_ms: Some(5_000),
        };
        let ctx_v2 = ReadContext {
            view: &view_v2,
            presented: None,
            requested: ReadMode::OneShot,
            now_secs: 1_000,
            now_ms: 5_000,
        };
        let served = serve_terms(&attenuated, &query, &snapshot, &Profile::INITIAL, ctx_v2)
            .map_err(|e| TestCaseError::fail(format!("v2 serve failed: {e}")))?;
        prop_assert_eq!(served.position, view_v2.position());
        prop_assert!(served.complete);
    }
}
