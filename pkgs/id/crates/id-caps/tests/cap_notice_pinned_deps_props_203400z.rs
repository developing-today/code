//! Property-based tests for `cap_notice` and `pinned_deps` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T20:34:00Z / 2026-12-27T14:34:00-06:00
//! - Seed: Gemini|2026-12-27T20:34:00Z|2026-12-27T14:34:00-06:00
//! - Refs #4403, Refs #25105

use std::collections::{BTreeMap, BTreeSet, HashMap};

use id_caps::cap_baseline::{BaselineHistoryKind, CapBaseline};
use id_caps::cap_class::CAP_CLASS_TABLE_VERSION;
use id_caps::cap_diff::message_set;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

fn content_id(bytes: &[u8]) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)
        .map_err(|e| TestCaseError::fail(format!("ContentId::of_bytes failed: {e}")))
}

fn cap_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let pool: Vec<String> = vec![
        "chat.history".to_owned(),
        "chat.say".to_owned(),
        "http.fetch".to_owned(),
        "client.file.read".to_owned(),
        "kv.get".to_owned(),
        "layout.self".to_owned(),
    ];
    proptest::collection::btree_set(proptest::sample::select(pool), 0..=4)
}

fn policy_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("grant-on-use".to_owned()),
        Just("deny".to_owned()),
        Just("allow".to_owned()),
        "[a-z-]{1,12}",
    ]
}

fn dep_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,18}"
}

proptest! {
    #[test]
    fn honesty_line_and_uncomputable_notice_are_fail_closed(
        world_name in "[a-z0-9-]{1,20}",
        policy in policy_strategy(),
    ) {
        let is_gou = policy == "grant-on-use";
        let expected = if is_gou {
            Some(GRANT_ON_USE_HONESTY_LINE)
        } else {
            None
        };
        prop_assert_eq!(honesty_line_for_policy(&policy), expected);

        let notice = uncomputable_notice(&world_name, &policy);
        prop_assert!(notice.should_prompt());
        prop_assert!(notice.uncomputable);
        prop_assert_eq!(notice.grant_on_use, is_gou);
        prop_assert!(notice.server_side.is_empty());
        prop_assert!(notice.fetch_sources.is_empty());
        prop_assert_eq!(notice.client_side.len(), 1);
        prop_assert!(notice.client_side[0].deniable);
        prop_assert!(notice.client_side[0].load_bearing);

        let denied: BTreeSet<&str> = notice
            .client_side
            .iter()
            .map(|l| l.class.as_str())
            .collect();
        let new_set: BTreeSet<String> = notice
            .client_side
            .iter()
            .map(|l| l.class.clone())
            .collect();
        let refused = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_set, &denied);
        prop_assert!(!refused.connects);
        prop_assert!(refused.load_bearing_refusal);
        prop_assert!(refused.remembered.is_none());
    }

    #[test]
    fn notice_choices_obey_connect_and_remember_semantics(
        base_caps in cap_subset_strategy(),
        next_caps in cap_subset_strategy(),
        policy in policy_strategy(),
    ) {
        let empty = BTreeSet::new();
        let base_classes = message_set(&PROVIDER_REGISTRY, &base_caps, &empty);
        let next_classes = message_set(&PROVIDER_REGISTRY, &next_caps, &empty);
        let base_classes_owned: BTreeSet<String> =
            base_classes.iter().map(|s| (*s).to_owned()).collect();
        let next_classes_owned: BTreeSet<String> =
            next_classes.iter().map(|s| (*s).to_owned()).collect();
        let baseline = CapBaseline::establish(
            "world-prop",
            "rel-1",
            base_classes_owned,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-27T20:34:00Z",
        );
        let diff = baseline.evaluate(&next_classes);
        let notice = notice_for_diff(
            "world-prop",
            &PROVIDER_REGISTRY,
            &next_caps,
            &empty,
            &BTreeSet::new(),
            &diff,
            &[],
            &policy,
        );

        prop_assert_eq!(notice.grant_on_use, policy == "grant-on-use");
        prop_assert!(!notice.uncomputable);
        for line in &notice.server_side {
            prop_assert!(!line.deniable);
        }

        let no_denied: BTreeSet<&str> = BTreeSet::new();
        let dc = apply_choice(NoticeChoice::DontConnect, &notice, &next_classes_owned, &no_denied);
        prop_assert!(!dc.connects);
        prop_assert!(dc.remembered.is_none());
        prop_assert!(!dc.load_bearing_refusal);

        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &next_classes_owned, &no_denied);
        prop_assert!(once.connects);
        prop_assert!(once.remembered.is_none());
        prop_assert!(!once.load_bearing_refusal);

        let rem = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &next_classes_owned, &no_denied);
        prop_assert!(rem.connects);
        prop_assert!(rem.remembered.is_some());
        prop_assert!(!rem.load_bearing_refusal);
    }

    #[test]
    fn pinned_deps_toml_verify_and_closure_key_invariants(
        entries in proptest::collection::btree_map(
            dep_name_strategy(),
            proptest::collection::vec(any::<u8>(), 1..=48),
            1..=5,
        ),
        program_bytes in proptest::collection::vec(any::<u8>(), 1..=32),
        alt_byte in 1u8..=255u8,
    ) {
        let mut toml_buf = String::from("[dependencies.pinned]\n");
        let mut store: HashMap<ContentId, Vec<u8>> = HashMap::new();
        let mut pin_map: BTreeMap<String, ContentId> = BTreeMap::new();

        for (name, bytes) in &entries {
            let cid = content_id(bytes)?;
            toml_buf.push_str(&format!("{name} = \"{cid}\"\n"));
            store.insert(cid, bytes.clone());
            pin_map.insert(name.clone(), cid);
        }

        let parsed = PinnedDeps::from_toml(&toml_buf)
            .map_err(|e| TestCaseError::fail(format!("from_toml failed: {e}")))?;
        prop_assert_eq!(parsed.pins().len(), entries.len());

        let program = content_id(&program_bytes)?;
        let dispatch = ProfileDispatch::default();
        let closure1 = parsed
            .verify(&program, &dispatch, |cid| store.get(cid).cloned())
            .map_err(|e| TestCaseError::fail(format!("verify failed: {e}")))?;
        let closure2 = parsed
            .verify(&program, &dispatch, |cid| store.get(cid).cloned())
            .map_err(|e| TestCaseError::fail(format!("verify2 failed: {e}")))?;
        prop_assert_eq!(closure1.closure_key(), closure2.closure_key());

        let reader = closure1.dep_read();
        for (name, bytes) in &entries {
            prop_assert_eq!(reader.by_name(name), Some(bytes.as_slice()));
            if let Some(cid) = pin_map.get(name) {
                prop_assert_eq!(reader.by_digest(cid), Some(bytes.as_slice()));
            }
        }
        prop_assert!(reader.by_name("__not_in_closure__").is_none());

        let mut alt_program_bytes = program_bytes.clone();
        alt_program_bytes[0] ^= alt_byte;
        let alt_program = content_id(&alt_program_bytes)?;
        let closure_alt = parsed
            .verify(&alt_program, &dispatch, |cid| store.get(cid).cloned())
            .map_err(|e| TestCaseError::fail(format!("verify alt failed: {e}")))?;
        prop_assert_ne!(closure1.closure_key(), closure_alt.closure_key());

        let missing_res = parsed.verify(&program, &dispatch, |_| None);
        prop_assert!(matches!(missing_res, Err(PinnedDepError::Missing { .. })), "expected Err(PinnedDepError::Missing)");

        let mismatch_res = parsed.verify(&program, &dispatch, |cid| {
            store.get(cid).map(|b| {
                let mut tampered = b.clone();
                tampered[0] ^= alt_byte;
                tampered
            })
        });
        prop_assert!(matches!(mismatch_res, Err(PinnedDepError::Mismatch { .. })), "expected Err(PinnedDepError::Mismatch)");
    }

    #[test]
    fn pinned_deps_rejects_bad_names_and_url_import_transitions(
        bad_len in (MAX_DEP_NAME_BYTES + 1)..=(MAX_DEP_NAME_BYTES + 24),
        payload in proptest::collection::vec(any::<u8>(), 1..=32),
        flip in 1u8..=255u8,
    ) {
        let cid = content_id(&payload)?;
        let long_name = "a".repeat(bad_len);
        prop_assert_eq!(PinnedDeps::new([(long_name, cid)]), Err(PinnedDepError::BadName));
        prop_assert_eq!(PinnedDeps::new([(String::new(), cid)]), Err(PinnedDepError::BadName));

        let cid_str = cid.to_string();
        let mut import = UrlImport::new("https://example.invalid/mod.wasm", &cid_str)
            .map_err(|e| TestCaseError::fail(format!("UrlImport::new failed: {e}")))?;
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);
        prop_assert_eq!(import.url(), "https://example.invalid/mod.wasm");

        let dispatch = ProfileDispatch::default();
        let mut bad_payload = payload.clone();
        bad_payload[0] ^= flip;
        prop_assert!(matches!(
            import.verify(&dispatch, &bad_payload),
            Err(PinnedDepError::Mismatch { .. })
        ), "expected Err(PinnedDepError::Mismatch)");
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

        let ok = import.verify(&dispatch, &payload);
        prop_assert!(ok.is_ok());
        prop_assert_eq!(import.status(), RequirementStatus::Verified);
    }

    #[test]
    fn closure_key_anchors_deterministic_cap_notice(
        dep_bytes in proptest::collection::vec(any::<u8>(), 1..=32),
        prog_bytes in proptest::collection::vec(any::<u8>(), 1..=32),
        caps in cap_subset_strategy(),
    ) {
        let dep_cid = content_id(&dep_bytes)?;
        let prog_cid = content_id(&prog_bytes)?;
        let deps = PinnedDeps::new([("core".to_owned(), dep_cid)])
            .map_err(|e| TestCaseError::fail(format!("PinnedDeps::new failed: {e}")))?;
        let closure = deps
            .verify(&prog_cid, &ProfileDispatch::default(), |c| {
                if *c == dep_cid { Some(dep_bytes.clone()) } else { None }
            })
            .map_err(|e| TestCaseError::fail(format!("verify failed: {e}")))?;

        let release_id = format!("closure-{:02x}{:02x}", closure.closure_key()[0], closure.closure_key()[1]);
        let empty = BTreeSet::new();
        let classes = message_set(&PROVIDER_REGISTRY, &caps, &empty);
        let b1 = CapBaseline::establish(
            "world-pinned",
            &release_id,
            BTreeSet::new(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-27T20:34:00Z",
        );
        let n1 = notice_for_diff(
            "world-pinned",
            &PROVIDER_REGISTRY,
            &caps,
            &empty,
            &BTreeSet::new(),
            &b1.evaluate(&classes),
            &[],
            "deny",
        );
        let n2 = notice_for_diff(
            "world-pinned",
            &PROVIDER_REGISTRY,
            &caps,
            &empty,
            &BTreeSet::new(),
            &b1.evaluate(&classes),
            &[],
            "deny",
        );
        prop_assert_eq!(n1, n2);
    }
}
