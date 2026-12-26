#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `id_caps::preflight_text` and
//! `id_caps::cap_notice` (Refs #4403, Refs #25105).
//!
//! Verifies order-independent, blocking-first rendering of three-way
//! preflight disagreements, refusal text rendering, grant-on-use honesty
//! lines, fail-closed uncomputable notices, and `apply_choice` semantics.

use std::collections::BTreeSet;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_notice::{
    CapNotice, GRANT_ON_USE_HONESTY_LINE, NoticeChoice, NoticeLine, apply_choice,
    honesty_line_for_policy, uncomputable_notice,
};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::world_caps::HttpFetchSource;
use proptest::prelude::*;

const SAMPLE_CAPS: &[&str] = &[
    "time.now",
    "time.tick",
    "chat.say",
    "records.read",
    "fs.read",
];

fn subset_from_mask(mask: u8) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for (idx, cap) in SAMPLE_CAPS.iter().enumerate() {
        if (mask & (1u8 << idx)) != 0 {
            set.insert((*cap).to_string());
        }
    }
    set
}

fn arb_choice() -> impl Strategy<Value = NoticeChoice> {
    prop_oneof![
        Just(NoticeChoice::ConnectOnce),
        Just(NoticeChoice::ConnectAndRemember),
        Just(NoticeChoice::DontConnect),
    ]
}

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,14}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `render_compatibility` matches `report.passes()` in its headline,
    /// is invariant to disagreement input ordering, and places every blocking
    /// disagreement line before any advisory line.
    #[test]
    fn render_compatibility_headline_order_invariance_and_blocking_first(
        declared_mask in 0u8..(1u8 << 5),
        scanned_mask in 0u8..(1u8 << 5),
        offered_mask in 0u8..(1u8 << 5),
        certified in any::<bool>(),
    ) {
        let mut report = preflight(
            &DeclaredSide {
                capabilities: subset_from_mask(declared_mask),
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: subset_from_mask(scanned_mask),
                certified,
            },
            &OfferedSide {
                capabilities: subset_from_mask(offered_mask),
                components: BTreeSet::new(),
            },
        );

        let rendered = render_compatibility(&report);
        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed."));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked."));
        }

        // Order independence: reversing disagreements produces identical text.
        report.disagreements.reverse();
        prop_assert_eq!(render_compatibility(&report), rendered.clone());

        // Blocking lines always precede advisory lines.
        let mut saw_advisory = false;
        for line in rendered.lines().skip(1) {
            if line.starts_with("- Advisory: ") {
                saw_advisory = true;
            } else if line.starts_with("- ") {
                prop_assert!(
                    !saw_advisory,
                    "blocking line appeared after advisory line: {line}"
                );
            }
        }
    }

    /// `render_refusal` always starts with the refusal headline and includes
    /// the uncertified notice and every scanned-exceeds-declared / not-granted
    /// capability name.
    #[test]
    fn render_refusal_surfaces_uncertified_and_scanned_caps(
        uncertified in any::<bool>(),
        exceeds_mask in 0u8..(1u8 << 5),
        not_granted_mask in 0u8..(1u8 << 5),
    ) {
        let exceeds = subset_from_mask(exceeds_mask);
        let not_granted = subset_from_mask(not_granted_mask);
        let refusal = PreflightRefusal {
            world_id: "audit-world".to_string(),
            release_digest: "digest-185235z".to_string(),
            client_platform: "test-shell".to_string(),
            shortfall: None,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: uncertified,
            scanned_exceeds_declared: exceeds.clone(),
            scanned_not_granted: not_granted.clone(),
        };

        let text = render_refusal(&refusal);
        prop_assert!(text.starts_with("Capability preflight blocked."));
        prop_assert_eq!(
            text.contains("Scan could not certify the app manifest."),
            uncertified
        );
        for cap in &exceeds {
            prop_assert!(text.contains(cap));
        }
        for cap in &not_granted {
            prop_assert!(text.contains(cap));
        }
    }

    /// `honesty_line_for_policy` returns `GRANT_ON_USE_HONESTY_LINE` iff the
    /// policy is `"grant-on-use"`, and `uncomputable_notice` fails closed as
    /// a prompting, load-bearing notice.
    #[test]
    fn honesty_line_and_uncomputable_notice_fail_closed(
        world in arb_world_name(),
        use_grant_on_use in any::<bool>(),
        other_policy in "[a-z-]{3,12}",
    ) {
        prop_assume!(other_policy != "grant-on-use");
        let policy = if use_grant_on_use {
            "grant-on-use"
        } else {
            other_policy.as_str()
        };

        if use_grant_on_use {
            prop_assert_eq!(
                honesty_line_for_policy(policy),
                Some(GRANT_ON_USE_HONESTY_LINE)
            );
        } else {
            prop_assert_eq!(honesty_line_for_policy(policy), None);
        }

        let notice = uncomputable_notice(&world, policy);
        prop_assert_eq!(notice.world_name.as_str(), world.as_str());
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(notice.grant_on_use, use_grant_on_use);
        prop_assert!(notice.fetch_sources.is_empty());
        prop_assert!(notice.fetch_source_lines().is_empty());
        prop_assert_eq!(notice.client_side.len(), 1);
        prop_assert!(notice.client_side[0].deniable);
        prop_assert!(notice.client_side[0].load_bearing);
    }

    /// `apply_choice` respects `DontConnect`, `ConnectOnce`, and
    /// `ConnectAndRemember`, refuses load-bearing denials, and preserves
    /// `fetch_source_lines` count and verbatim entry text.
    #[test]
    fn cap_notice_apply_choice_and_fetch_source_lines(
        world in arb_world_name(),
        choice in arb_choice(),
        load_bearing in any::<bool>(),
        deny_client in any::<bool>(),
        lifetime_ms in prop::option::of(100u64..=60_000u64),
    ) {
        let entry = format!("api.{world}.example");
        let notice = CapNotice {
            world_name: world,
            client_side: vec![NoticeLine {
                class: "device.location".to_string(),
                message: "Location access".to_string(),
                deniable: true,
                load_bearing,
            }],
            server_side: vec![NoticeLine {
                class: "world.records".to_string(),
                message: "World records".to_string(),
                deniable: false,
                load_bearing: false,
            }],
            fetch_sources: vec![HttpFetchSource {
                entry: entry.clone(),
                capture_lifetime_ms: lifetime_ms,
            }],
            grant_on_use: false,
            uncomputable: false,
        };

        prop_assert!(notice.should_prompt());
        let lines = notice.fetch_source_lines();
        prop_assert_eq!(lines.len(), 1);
        prop_assert!(lines[0].starts_with(&entry));

        let new_set: BTreeSet<String> = BTreeSet::from([
            "device.location".to_string(),
            "world.records".to_string(),
        ]);
        let mut denied: BTreeSet<&str> = BTreeSet::new();
        if deny_client {
            denied.insert("device.location");
        }
        // Server-side classes are non-deniable and must be ignored.
        denied.insert("world.records");

        let applied = apply_choice(choice, &notice, &new_set, &denied);
        match choice {
            NoticeChoice::DontConnect => {
                prop_assert!(!applied.connects);
                prop_assert!(applied.remembered.is_none());
                prop_assert!(!applied.load_bearing_refusal);
            }
            NoticeChoice::ConnectOnce => {
                if deny_client && load_bearing {
                    prop_assert!(!applied.connects);
                    prop_assert!(applied.load_bearing_refusal);
                } else {
                    prop_assert!(applied.connects);
                    prop_assert!(!applied.load_bearing_refusal);
                }
                prop_assert!(applied.remembered.is_none());
            }
            NoticeChoice::ConnectAndRemember => {
                if deny_client && load_bearing {
                    prop_assert!(!applied.connects);
                    prop_assert!(applied.load_bearing_refusal);
                    prop_assert!(applied.remembered.is_none());
                } else {
                    prop_assert!(applied.connects);
                    prop_assert!(!applied.load_bearing_refusal);
                    prop_assert!(applied.remembered.is_some());
                    if let Some(rem) = &applied.remembered {
                        prop_assert_eq!(rem.contains("device.location"), !deny_client);
                        prop_assert!(rem.contains("world.records"));
                    }
                }
            }
        }
    }
}
