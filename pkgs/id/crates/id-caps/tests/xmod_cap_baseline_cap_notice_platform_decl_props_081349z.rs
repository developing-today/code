//! Cross-module property-based tests for `cap_baseline`, `cap_notice`, and `platform_declaration`.
//!
//! Producer run: Gemini 22:49:41 id-caps audit (Run 97 — 2026-12-26T08:13:49Z)
//! Refs #20785, Refs #4403

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION,
    CLASS_DEVICE_SCREEN, CLASS_NET_OUT, CLASS_WORLD_PRESENCE, CLASS_WORLD_RECORDS,
    CLASS_WORLD_SCHEDULE,
};
use id_caps::cap_diff::{compare, message_set};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, grant_page_listing,
    honesty_line_for_policy, notice_for_diff, uncomputable_notice,
};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::http_fetch_url::HttpFetchSource;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY};
use proptest::prelude::*;

const SAMPLE_CLASSES: &[&str] = &[
    CLASS_WORLD_PRESENCE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_WORLD_RECORDS,
    CLASS_WORLD_SCHEDULE,
    CLASS_DEVICE_SCREEN,
    CLASS_DEVICE_LOCATION,
    CLASS_NET_OUT,
];

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn arb_history_kind() -> impl Strategy<Value = BaselineHistoryKind> {
    prop_oneof![
        Just(BaselineHistoryKind::Accept),
        Just(BaselineHistoryKind::Narrow),
        Just(BaselineHistoryKind::Pin),
        Just(BaselineHistoryKind::GrantPageEdit),
        Just(BaselineHistoryKind::YoloAutoAccept),
    ]
}

fn arb_class_subset() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::vec(0usize..SAMPLE_CLASSES.len(), 0..=SAMPLE_CLASSES.len()).prop_map(
        |idxs| {
            idxs.into_iter()
                .map(|i| SAMPLE_CLASSES[i].to_owned())
                .collect()
        },
    )
}

fn arb_nonempty_class_subset() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::vec(0usize..SAMPLE_CLASSES.len(), 1..=SAMPLE_CLASSES.len()).prop_map(
        |idxs| {
            idxs.into_iter()
                .map(|i| SAMPLE_CLASSES[i].to_owned())
                .collect()
        },
    )
}

fn arb_signing_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn build_valid_declaration(
    key: &SigningKey,
    platform: String,
    epoch: u64,
    issued_at: u64,
    expires_at: Option<u64>,
    components: Vec<String>,
    offered_capabilities: Vec<String>,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform,
        identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at,
        components,
        offered_capabilities,
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|ext| (*ext).to_owned())
            .collect(),
    }
}

proptest! {
    /// 1. `CapBaseline::establish` produces deterministic 64-hex-char keys, passes
    /// `key_is_current()`, and detects tampering to any keyed field.
    #[test]
    fn prop_cap_baseline_key_determinism_and_tamper_detection(
        world_id in arb_id(),
        release_id in arb_id(),
        classes in arb_class_subset(),
        table_version in 1u32..100u32,
        kind in arb_history_kind(),
    ) {
        let b1 = CapBaseline::establish(
            &world_id,
            &release_id,
            classes.clone(),
            table_version,
            kind,
            "2026-12-26T08:13:49Z",
        );
        let b2 = CapBaseline::establish(
            &world_id,
            &release_id,
            classes,
            table_version,
            kind,
            "2026-12-26T08:13:49Z",
        );

        prop_assert_eq!(&b1.baseline_key, &b2.baseline_key);
        prop_assert_eq!(b1.baseline_key.len(), 64);
        prop_assert!(b1.baseline_key.bytes().all(|b| b.is_ascii_hexdigit()));
        prop_assert!(b1.key_is_current());
        prop_assert_eq!(b1.history.len(), 1);
        prop_assert_eq!(b1.history[0].kind, kind);

        // Mutating any keyed field invalidates `key_is_current()`.
        let mut tampered_world = b1.clone();
        tampered_world.world_id.push_str("-x");
        prop_assert!(!tampered_world.key_is_current());

        let mut tampered_rel = b1.clone();
        tampered_rel.release_identity.push_str("-y");
        prop_assert!(!tampered_rel.key_is_current());

        let mut tampered_ver = b1.clone();
        tampered_ver.table_version = table_version.wrapping_add(1);
        prop_assert!(!tampered_ver.key_is_current());

        let mut tampered_key = b1;
        tampered_key.baseline_key.push('0');
        prop_assert!(!tampered_key.key_is_current());
    }

    /// 2. `CapBaseline::narrow` only records strictly smaller covered sets, and
    /// `CapBaseline::revoke_class` removes a class, refreshes the key, and causes re-prompting.
    #[test]
    fn prop_cap_baseline_narrow_revoke_and_history_transitions(
        world_id in arb_id(),
        classes in arb_nonempty_class_subset(),
    ) {
        let mut baseline = CapBaseline::establish(
            &world_id,
            "rel-1",
            classes.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-26T08:00:00Z",
        );

        // Equal set does not narrow.
        prop_assert!(!baseline.narrow(
            "rel-2",
            classes.clone(),
            CAP_CLASS_TABLE_VERSION,
            "2026-12-26T08:01:00Z",
        ));
        prop_assert_eq!(baseline.history.len(), 1);

        // Strictly smaller subset narrows and refreshes key.
        let mut smaller = classes.clone();
        let removed = smaller.pop_first();
        if let Some(removed_class) = removed {
            let narrowed = baseline.narrow(
                "rel-2",
                smaller.clone(),
                CAP_CLASS_TABLE_VERSION,
                "2026-12-26T08:02:00Z",
            );
            prop_assert!(narrowed);
            prop_assert!(baseline.key_is_current());
            prop_assert_eq!(baseline.history.len(), 2);
            prop_assert_eq!(baseline.history[1].kind, BaselineHistoryKind::Narrow);

            // Re-introducing the narrowed-away class triggers a diff (if not subsumed).
            let orig_refs: BTreeSet<&str> = classes.iter().map(String::as_str).collect();
            let diff = baseline.evaluate(&orig_refs);
            if !smaller.contains(&removed_class) {
                let re_eval = compare(&baseline.message_set(), &orig_refs);
                prop_assert_eq!(diff, re_eval);
            }
        }

        // Revoking an absent class returns false and leaves history untouched.
        let hist_before = baseline.history.len();
        prop_assert!(!baseline.revoke_class("nonexistent.class", "2026-12-26T08:03:00Z"));
        prop_assert_eq!(baseline.history.len(), hist_before);

        // Revoking a present class removes it, appends GrantPageEdit, and keeps key current.
        if let Some(target) = baseline.message_set.first().cloned() {
            prop_assert!(baseline.revoke_class(&target, "2026-12-26T08:04:00Z"));
            prop_assert!(!baseline.message_set().contains(target.as_str()));
            prop_assert!(baseline.key_is_current());
            prop_assert_eq!(baseline.history.len(), hist_before + 1);
            prop_assert_eq!(
                baseline.history[hist_before].kind,
                BaselineHistoryKind::GrantPageEdit
            );
        }
    }

    /// 3. `accept_minus_denied` excludes denied classes from `B`, and `yolo_auto_accept`
    /// records `YoloAutoAccept` while keeping `B` synchronized with `N`.
    #[test]
    fn prop_cap_baseline_accept_minus_denied_and_yolo_auto_accept(
        world_id in arb_id(),
        new_classes in arb_nonempty_class_subset(),
    ) {
        let mut baseline = CapBaseline::establish(
            &world_id,
            "rel-0",
            BTreeSet::new(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-26T08:00:00Z",
        );

        let denied_owned = new_classes
            .iter()
            .next()
            .cloned()
            .unwrap_or_default();
        let mut denied: BTreeSet<&str> = BTreeSet::new();
        denied.insert(denied_owned.as_str());

        baseline.accept_minus_denied(
            "rel-1",
            new_classes.clone(),
            &denied,
            CAP_CLASS_TABLE_VERSION,
            "2026-12-26T08:05:00Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert!(!baseline.message_set().contains(denied_owned.as_str()));
        prop_assert_eq!(baseline.history.len(), 2);
        prop_assert_eq!(baseline.history[1].kind, BaselineHistoryKind::Accept);

        // YOLO auto-accept brings baseline up to full `new_classes`.
        baseline.yolo_auto_accept(
            "rel-2",
            new_classes.clone(),
            CAP_CLASS_TABLE_VERSION,
            "2026-12-26T08:06:00Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.history.len(), 3);
        prop_assert_eq!(baseline.history[2].kind, BaselineHistoryKind::YoloAutoAccept);

        let new_refs: BTreeSet<&str> = new_classes.iter().map(String::as_str).collect();
        prop_assert!(!baseline.evaluate(&new_refs).triggers());
    }

    /// 4. `evaluate_connect` routes first-connect, same-release short-circuit, covered
    /// proceed (with `narrowed` flag), expansion hold, and fail-closed uncomputable inputs.
    #[test]
    fn prop_evaluate_connect_first_connect_same_release_proceed_and_uncomputable(
        world_id in arb_id(),
        release_id in arb_id(),
        classes in arb_nonempty_class_subset(),
    ) {
        let refs: BTreeSet<&str> = classes.iter().map(String::as_str).collect();

        // No baseline -> FirstConnect or Hold(uncomputable).
        let first = evaluate_connect(None, &release_id, Some(&refs));
        prop_assert_eq!(
            first,
            ConnectVerdict::FirstConnect {
                message_set: classes.iter().cloned().collect(),
            }
        );
        let uncomp_first = evaluate_connect(None, &release_id, None);
        prop_assert!(matches!(uncomp_first, ConnectVerdict::Hold(ref d) if d.has_unknown()));

        let baseline = CapBaseline::establish(
            &world_id,
            &release_id,
            classes.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-26T08:00:00Z",
        );

        // Same release + current table version short-circuits even with `None` message_set.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &release_id, None),
            ConnectVerdict::SameReleaseAndTable
        );

        // Different release + None fails closed.
        let other_rel = format!("{release_id}-next");
        let uncomp_next = evaluate_connect(Some(&baseline), &other_rel, None);
        prop_assert!(matches!(uncomp_next, ConnectVerdict::Hold(ref d) if d.has_unknown()));

        // Different release + same set -> Proceed { narrowed: false }.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &other_rel, Some(&refs)),
            ConnectVerdict::Proceed {
                message_set: classes.iter().cloned().collect(),
                narrowed: false,
            }
        );

        // Different release + strictly smaller set -> Proceed { narrowed: true }.
        let mut smaller = classes;
        smaller.pop_first();
        let smaller_refs: BTreeSet<&str> = smaller.iter().map(String::as_str).collect();
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &other_rel, Some(&smaller_refs)),
            ConnectVerdict::Proceed {
                message_set: smaller.iter().cloned().collect(),
                narrowed: true,
            }
        );
    }

    /// 5. `honesty_line_for_policy`, `uncomputable_notice`, and `CapNotice::fetch_source_lines`
    /// maintain fail-closed disclosure invariants.
    #[test]
    fn prop_cap_notice_honesty_line_uncomputable_and_fetch_source_lines(
        world_name in arb_id(),
        policy in prop_oneof![Just("grant-on-use"), Just("deny"), Just("custom")],
        sources in prop::collection::vec(
            ("[a-z]{2,8}\\.[a-z]{2,4}", prop::option::of(1_000u64..600_000u64)),
            0..=4
        ),
    ) {
        let expected_honesty = if policy == "grant-on-use" {
            Some(GRANT_ON_USE_HONESTY_LINE)
        } else {
            None
        };
        prop_assert_eq!(honesty_line_for_policy(policy), expected_honesty);

        let uncomp = uncomputable_notice(&world_name, policy);
        prop_assert!(uncomp.uncomputable);
        prop_assert!(uncomp.should_prompt());
        prop_assert_eq!(uncomp.world_name, world_name.clone());
        prop_assert_eq!(uncomp.grant_on_use, policy == "grant-on-use");
        prop_assert_eq!(uncomp.client_side.len(), 1);
        prop_assert!(uncomp.client_side[0].deniable);
        prop_assert!(uncomp.client_side[0].load_bearing);
        prop_assert!(uncomp.server_side.is_empty());
        prop_assert!(uncomp.fetch_sources.is_empty());

        let fetch_sources: Vec<HttpFetchSource> = sources
            .iter()
            .map(|(entry, lifetime)| HttpFetchSource {
                entry: entry.clone(),
                capture_lifetime_ms: *lifetime,
            })
            .collect();
        let empty = BTreeSet::new();
        let diff = compare(&BTreeSet::new(), &BTreeSet::new());
        let notice = notice_for_diff(
            &world_name,
            &PROVIDER_REGISTRY,
            &empty,
            &empty,
            &BTreeSet::new(),
            &diff,
            &fetch_sources,
            policy,
        );
        prop_assert!(!notice.should_prompt());
        let lines = notice.fetch_source_lines();
        prop_assert_eq!(lines.len(), fetch_sources.len());
        for (line, src) in lines.iter().zip(&fetch_sources) {
            prop_assert!(line.starts_with(&src.entry));
            match src.capture_lifetime_ms {
                Some(ms) => prop_assert!(
                    line.contains(&format!("{ms} ms")),
                    "expected lifetime in fetch source line"
                ),
                None => prop_assert_eq!(line, &src.entry),
            }
        }
    }

    /// 6. `apply_choice` enforces the three choices without default, per-class denial
    /// filtering to `deniable_classes()`, and load-bearing refusal semantics.
    #[test]
    fn prop_apply_choice_three_choices_per_class_denial_and_load_bearing_refusal(
        world_name in arb_id(),
        make_load_bearing in any::<bool>(),
    ) {
        // Use an unregistered capability name (maps to client-side `unknown` -> deniable)
        // plus `chat.say` (host-side -> server_side, non-deniable).
        let mut declared = BTreeSet::new();
        declared.insert("unregistered.client.cap".to_owned());
        declared.insert("chat.say".to_owned());
        let optional = BTreeSet::new();
        let new_set = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let diff = compare(&BTreeSet::new(), &new_set);

        let mut lb_classes: BTreeSet<&str> = BTreeSet::new();
        if make_load_bearing {
            lb_classes.insert("unknown");
        }
        let notice = notice_for_diff(
            &world_name,
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &lb_classes,
            &diff,
            &[],
            "deny",
        );
        prop_assert!(notice.should_prompt());
        prop_assert!(notice.deniable_classes().contains("unknown"));
        prop_assert!(!notice.deniable_classes().contains(CLASS_CHAT_WRITE));

        let new_owned: BTreeSet<String> = new_set.iter().map(|s| (*s).to_owned()).collect();
        let empty_denied: BTreeSet<&str> = BTreeSet::new();

        // DontConnect never connects or remembers.
        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_owned, &empty_denied);
        prop_assert!(!dont.connects);
        prop_assert_eq!(dont.remembered, None);
        prop_assert!(!dont.load_bearing_refusal);

        // ConnectOnce without denial connects and does not re-baseline.
        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_owned, &empty_denied);
        prop_assert!(once.connects);
        prop_assert_eq!(once.remembered, None);
        prop_assert!(!once.load_bearing_refusal);

        // Denying a server-side (non-deniable) class is ignored.
        let mut server_deny = BTreeSet::new();
        server_deny.insert(CLASS_CHAT_WRITE);
        let rem_server = apply_choice(
            NoticeChoice::ConnectAndRemember,
            &notice,
            &new_owned,
            &server_deny,
        );
        prop_assert!(rem_server.connects);
        prop_assert_eq!(rem_server.remembered, Some(new_owned.clone()));

        // Denying client-side `unknown` either triggers load_bearing_refusal or excludes it.
        let mut client_deny = BTreeSet::new();
        client_deny.insert("unknown");
        let applied = apply_choice(
            NoticeChoice::ConnectAndRemember,
            &notice,
            &new_owned,
            &client_deny,
        );
        if make_load_bearing {
            prop_assert!(!applied.connects);
            prop_assert_eq!(applied.remembered, None);
            prop_assert!(applied.load_bearing_refusal);
        } else {
            prop_assert!(applied.connects);
            prop_assert!(!applied.load_bearing_refusal);
            let expected: BTreeSet<String> = new_owned
                .iter()
                .filter(|c| c.as_str() != "unknown")
                .cloned()
                .collect();
            prop_assert_eq!(applied.remembered, Some(expected));
        }
    }

    /// 7. `BaselineStore` and `grant_page_listing` list worlds in ascending `world_id` order
    /// with intact keys, histories, and current class counts.
    #[test]
    fn prop_baseline_store_and_grant_page_listing_order_and_fidelity(
        worlds in prop::collection::vec((arb_id(), arb_class_subset()), 1..=5),
    ) {
        let mut store = BaselineStore::new();
        let mut expected_ids = BTreeSet::new();
        for (idx, (world_id, classes)) in worlds.into_iter().enumerate() {
            expected_ids.insert(world_id.clone());
            let baseline = CapBaseline::establish(
                &world_id,
                &format!("rel-{idx}"),
                classes,
                CAP_CLASS_TABLE_VERSION,
                BaselineHistoryKind::Accept,
                "2026-12-26T08:13:49Z",
            );
            store.insert(baseline);
        }

        let listing = grant_page_listing(&store);
        let listed_ids: Vec<&str> = listing.iter().map(|w| w.world_id.as_str()).collect();
        let expected_sorted: Vec<&str> = expected_ids.iter().map(String::as_str).collect();
        prop_assert_eq!(listed_ids, expected_sorted);

        for row in &listing {
            let stored = store
                .get(&row.world_id)
                .ok_or_else(|| TestCaseError::fail("missing world in store"))?;
            prop_assert_eq!(&row.release_identity, &stored.release_identity);
            prop_assert_eq!(row.table_version, stored.table_version);
            prop_assert_eq!(&row.baseline_key, &stored.baseline_key);
            prop_assert_eq!(row.current.len(), stored.message_set.len());
            prop_assert_eq!(&row.history, &stored.history);
        }
    }

    /// 8. `SignedPlatformDeclaration::sign` / `verify_and_validate` accepts valid signed
    /// declarations and rejects tampered fields or flipped signature bytes with `BadSignature`.
    #[test]
    fn prop_platform_declaration_sign_verify_and_tamper_rejection(
        seed in arb_signing_seed(),
        platform in arb_id(),
        epoch in 1u64..10_000u64,
        issued_at in 1_000_000u64..2_000_000_000u64,
        ttl in prop::option::of(1u64..1_000_000u64),
        cap_idxs in prop::collection::vec(0usize..CATALOG.len(), 1..=4),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut seen = BTreeSet::new();
        let offered: Vec<String> = cap_idxs
            .into_iter()
            .filter(|i| seen.insert(*i))
            .map(|i| CATALOG[i].to_owned())
            .collect();
        let expires_at = ttl.map(|delta| issued_at.saturating_add(delta));
        let decl = build_valid_declaration(
            &key,
            platform,
            epoch,
            issued_at,
            expires_at,
            vec!["core-runtime".to_owned(), "gateway".to_owned()],
            offered.clone(),
        );

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert_eq!(signed.verify_signature(), Ok(()));
        prop_assert_eq!(signed.verify_and_validate(Some(epoch - 1)), Ok(()));
        prop_assert_eq!(signed.digest(), decl.digest());
        prop_assert_eq!(signed.digest().len(), 64);
        prop_assert_eq!(decl.component_count(), 2);
        prop_assert_eq!(decl.capability_count(), offered.len());
        prop_assert!(decl.provides_component("core-runtime"));
        for cap in &offered {
            prop_assert!(decl.offers_capability(cap));
        }

        // Tampering epoch breaks signature.
        let mut bad_epoch = signed.clone();
        bad_epoch.declaration.epoch = epoch.wrapping_add(1);
        prop_assert_eq!(bad_epoch.verify_signature(), Err(PlatformRefusal::BadSignature));

        // Flipping a signature bit breaks verification.
        let mut bad_sig = signed;
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(bad_sig.verify_signature(), Err(PlatformRefusal::BadSignature));
    }

    /// 9. `validate_platform_declaration` enforces every refusal branch and `is_expired_at`
    /// boundary condition.
    #[test]
    fn prop_platform_declaration_validation_refusal_rules_and_expiry(
        seed in arb_signing_seed(),
        epoch in 1u64..10_000u64,
        issued_at in 1_000u64..1_000_000u64,
        delta in 1u64..10_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let base = build_valid_declaration(
            &key,
            "test-plat".to_owned(),
            epoch,
            issued_at,
            Some(issued_at + delta),
            vec!["comp-a".to_owned()],
            vec![CATALOG[0].to_owned()],
        );
        prop_assert_eq!(validate_platform_declaration(&base, Some(epoch - 1)), Ok(()));
        prop_assert!(!base.is_expired_at(issued_at + delta - 1));
        prop_assert!(base.is_expired_at(issued_at + delta));

        // Unsupported format.
        let mut bad_fmt = base.clone();
        bad_fmt.format_version = PLATFORM_FORMAT_VERSION + 1;
        let err_fmt = validate_platform_declaration(&bad_fmt, None);
        prop_assert_eq!(
            err_fmt,
            Err(PlatformRefusal::UnsupportedFormat(PLATFORM_FORMAT_VERSION + 1))
        );
        prop_assert_eq!(
            PlatformRefusal::UnsupportedFormat(2).code(),
            "unsupported_format"
        );

        // Non-forward epoch.
        prop_assert_eq!(
            validate_platform_declaration(&base, Some(epoch)),
            Err(PlatformRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Expiry not after issue.
        let mut bad_exp = base.clone();
        bad_exp.expires_at = Some(issued_at);
        prop_assert_eq!(
            validate_platform_declaration(&bad_exp, None),
            Err(PlatformRefusal::ExpiryNotAfterIssue)
        );

        // Empty platform name.
        let mut bad_name = base.clone();
        bad_name.platform = "   ".to_owned();
        prop_assert_eq!(
            validate_platform_declaration(&bad_name, None),
            Err(PlatformRefusal::EmptyField("platform"))
        );

        // Duplicate component.
        let mut dup_comp = base.clone();
        dup_comp.components.push("comp-a".to_owned());
        prop_assert_eq!(
            validate_platform_declaration(&dup_comp, None),
            Err(PlatformRefusal::DuplicateEntry("comp-a".to_owned()))
        );

        // Unknown capability.
        let mut bad_cap = base.clone();
        bad_cap.offered_capabilities = vec!["totally.unknown.cap".to_owned()];
        prop_assert_eq!(
            validate_platform_declaration(&bad_cap, None),
            Err(PlatformRefusal::UnknownCapability("totally.unknown.cap".to_owned()))
        );

        // Reserved extensions mismatch.
        let mut bad_ext = base;
        bad_ext.reserved_extensions.pop();
        prop_assert_eq!(
            validate_platform_declaration(&bad_ext, None),
            Err(PlatformRefusal::ReservedExtensionsMismatch)
        );
    }

    /// 10. Cross-module invariant: built-in `gemini_platform_declaration` and
    /// `roc_world_platform_declaration` sign/validate cleanly, have distinct content digests,
    /// and their offered capabilities feed `cap_diff` + `CapBaseline` + `notice_for_diff` coherently.
    #[test]
    fn prop_xmod_builtin_platform_declarations_validate_and_feed_cap_notice(
        seed in arb_signing_seed(),
        epoch in 1u64..1_000u64,
        issued_at in 1_000_000u64..2_000_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let gemini = gemini_platform_declaration(identity.clone(), epoch, issued_at);
        let roc_world = roc_world_platform_declaration(identity, epoch, issued_at);

        let signed_gemini = SignedPlatformDeclaration::sign(gemini.clone(), &key);
        let signed_roc = SignedPlatformDeclaration::sign(roc_world.clone(), &key);

        prop_assert_eq!(signed_gemini.verify_and_validate(Some(epoch - 1)), Ok(()));
        prop_assert_eq!(signed_roc.verify_and_validate(Some(epoch - 1)), Ok(()));
        prop_assert_ne!(signed_gemini.digest(), signed_roc.digest());
        prop_assert!(!gemini.is_expired_at(u64::MAX));
        prop_assert!(!roc_world.is_expired_at(u64::MAX));

        // Project roc-world's offered capabilities into a capability baseline and notice.
        let declared: BTreeSet<String> = roc_world.offered_capabilities.iter().cloned().collect();
        let optional = BTreeSet::new();
        let classes = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let empty_baseline = CapBaseline::establish(
            "roc-world-instance",
            &signed_roc.digest(),
            BTreeSet::new(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-26T08:13:49Z",
        );
        let diff = empty_baseline.evaluate(&classes);
        let notice = notice_for_diff(
            "roc-world-instance",
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &BTreeSet::new(),
            &diff,
            &[],
            "grant-on-use",
        );
        prop_assert_eq!(notice.should_prompt(), diff.triggers());
        prop_assert!(notice.grant_on_use);
    }
}
