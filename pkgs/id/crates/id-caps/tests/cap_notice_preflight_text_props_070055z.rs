//! Property-based tests for `id_caps::cap_notice` and `id_caps::preflight_text`.
//!
//! Covers `CapNotice` prompt/deniable/fetch-source/honesty-line invariants,
//! `apply_choice` per-class denial and load-bearing refusal semantics,
//! `uncomputable_notice` fail-closed behavior, and `preflight_text`
//! `render_compatibility` / `render_refusal` bounded line/depth budgets and
//! control-character escaping.

use std::collections::BTreeSet;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_class::{CLASS_CHAT_READ, CLASS_FS_READ_SELECTED, CLASS_NET_OUT, CLASS_UNKNOWN};
use id_caps::cap_diff::compare;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::world_caps::{HttpFetchSource, PROVIDER_REGISTRY};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_cap_notice_policy_fetch_sources_and_choice_invariants(
        world_name in "[a-z][a-z0-9-]{1,12}",
        grant_on_use in any::<bool>(),
        deny_client in any::<bool>(),
        deny_server in any::<bool>(),
        load_bearing_client in any::<bool>(),
        lifetime_opt in prop::option::of(1u64..100_000),
    ) {
        let policy = if grant_on_use { "grant-on-use" } else { "deny" };
        prop_assert_eq!(
            honesty_line_for_policy(policy),
            if grant_on_use { Some(GRANT_ON_USE_HONESTY_LINE) } else { None }
        );

        let declared = BTreeSet::from([
            "http.fetch".to_owned(),
            "client.file.read".to_owned(),
        ]);
        let optional = BTreeSet::new();
        let mut lb = BTreeSet::new();
        if load_bearing_client {
            lb.insert(CLASS_FS_READ_SELECTED);
        }

        let baseline = BTreeSet::from([CLASS_CHAT_READ]);
        let new_refs = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT, CLASS_FS_READ_SELECTED]);
        let diff = compare(&baseline, &new_refs);
        let sources = vec![HttpFetchSource {
            entry: "api.example.com".to_owned(),
            capture_lifetime_ms: lifetime_opt,
        }];

        let notice = notice_for_diff(
            &world_name,
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &lb,
            &diff,
            &sources,
            policy,
        );
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(notice.grant_on_use, grant_on_use);
        prop_assert!(!notice.uncomputable);
        prop_assert_eq!(notice.fetch_source_lines().len(), 1);
        if let Some(ms) = lifetime_opt {
            let expected_ms = format!("{ms} ms");
            let has_ms = notice.fetch_source_lines()[0].contains(&expected_ms);
            prop_assert!(has_ms);
        }

        // Only client-side classes are deniable; server-side classes carry no controls.
        let deniable = notice.deniable_classes();
        prop_assert!(deniable.contains(CLASS_FS_READ_SELECTED));
        prop_assert!(!deniable.contains(CLASS_NET_OUT));

        let new_owned: BTreeSet<String> = new_refs.iter().map(|s| (*s).to_owned()).collect();
        let mut denied = BTreeSet::new();
        if deny_client {
            denied.insert(CLASS_FS_READ_SELECTED);
        }
        if deny_server {
            denied.insert(CLASS_NET_OUT);
        }

        // DontConnect never connects and never re-baselines.
        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_owned, &denied);
        prop_assert!(!dont.connects);
        prop_assert_eq!(dont.remembered, None);
        prop_assert!(!dont.load_bearing_refusal);

        // ConnectAndRemember either refuses on load-bearing denial or remembers N \ denied_client.
        let rem = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_owned, &denied);
        if deny_client && load_bearing_client {
            prop_assert!(!rem.connects);
            prop_assert_eq!(rem.remembered, None);
            prop_assert!(rem.load_bearing_refusal);
        } else {
            prop_assert!(rem.connects);
            prop_assert!(!rem.load_bearing_refusal);
            let Some(saved) = rem.remembered else {
                return Err(TestCaseError::fail("expected remembered set"));
            };
            prop_assert_eq!(saved.contains(CLASS_FS_READ_SELECTED), !deny_client);
            // Server-side denial is ignored because server lines are disclosure-only.
            prop_assert!(saved.contains(CLASS_NET_OUT));
        }

        // ConnectOnce never re-baselines.
        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_owned, &denied);
        prop_assert_eq!(once.remembered, None);
        prop_assert_eq!(once.load_bearing_refusal, deny_client && load_bearing_client);
        prop_assert_eq!(once.connects, !(deny_client && load_bearing_client));
    }

    #[test]
    fn prop_preflight_text_bounds_lines_and_escapes_newlines(
        cap_count in 0usize..20,
        inject_newline in any::<bool>(),
        certified in any::<bool>(),
        depth in 0usize..16,
    ) {
        let mut declared_caps = BTreeSet::new();
        for i in 0..cap_count {
            let name = if inject_newline {
                format!("cap.{i}\n- injected")
            } else {
                format!("cap.{i}")
            };
            declared_caps.insert(name);
        }

        let report = preflight(
            &DeclaredSide {
                capabilities: declared_caps,
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: BTreeSet::new(),
                certified,
            },
            &OfferedSide::default(),
        );
        let rendered = render_compatibility(&report);
        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed.\n"));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));
        }
        // Injected raw newlines must be escaped so no forged bullet line appears.
        prop_assert!(!rendered.contains("\n- injected"));
        prop_assert!(rendered.lines().count() <= 130);

        // Deep shortfall tree must terminate and stay bounded.
        let mut tree = ShortfallNode::Atom {
            cap: "fs.read".to_owned(),
            param: None,
            reason: ShortfallReason::NotOfferedByHost,
            detail: "detail".to_owned(),
        };
        for _ in 0..depth {
            tree = ShortfallNode::AllOfFailed {
                children: vec![tree],
            };
        }
        let refusal = PreflightRefusal {
            world_id: "w".to_owned(),
            release_digest: "d".to_owned(),
            client_platform: "p".to_owned(),
            shortfall: Some(tree),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: !certified,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };
        let refusal_text = render_refusal(&refusal);
        prop_assert!(refusal_text.starts_with("Capability preflight blocked.\n"));
        prop_assert!(refusal_text.lines().count() <= 130);
        if depth >= 12 {
            prop_assert!(refusal_text.contains("- Additional details omitted.\n"));
        }
    }
}

#[test]
fn uncomputable_notice_is_fail_closed_and_load_bearing() {
    let notice = uncomputable_notice("broken-world", "grant-on-use");
    assert!(notice.should_prompt());
    assert!(notice.uncomputable);
    assert!(notice.grant_on_use);
    assert!(notice.server_side.is_empty());
    assert!(notice.fetch_sources.is_empty());
    assert_eq!(notice.client_side.len(), 1);
    assert_eq!(notice.client_side[0].class, CLASS_UNKNOWN);
    assert!(notice.client_side[0].deniable);
    assert!(notice.client_side[0].load_bearing);

    let denied = BTreeSet::from([CLASS_UNKNOWN]);
    let new_set = BTreeSet::from([CLASS_UNKNOWN.to_owned()]);
    let applied = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_set, &denied);
    assert!(!applied.connects);
    assert!(applied.load_bearing_refusal);
    assert_eq!(applied.remembered, None);
}
