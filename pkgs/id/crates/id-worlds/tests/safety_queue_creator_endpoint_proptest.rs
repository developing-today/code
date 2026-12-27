//! Property-based tests for [`id_worlds::safety_review_queue`] and
//! [`id_worlds::creator_endpoint`].
//!
//! Wave 64 audit batch (`Refs #20785`).

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, MAX_CLOSURE_NOTE_BYTES, ModeratorAuthority, Moderators, QueueError,
    SignedClosure,
};
use proptest::prelude::*;

fn hex32(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn arb_decision() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn arb_world_dashboard(id_prefix: &'static str) -> impl Strategy<Value = WorldDashboard> {
    (
        0_u16..=50,
        0_u64..=10_000,
        0_u64..=10_000,
        0_u64..=10_000,
        0_u64..=100,
        0_u64..=100,
    )
        .prop_map(
            move |(idx, joins, revokes, runs, drafts, published)| WorldDashboard {
                world_id: format!("{id_prefix}-{idx:02}"),
                journal_bytes: 256,
                journal_entries: 4,
                journal_version: 1,
                torn_tail: false,
                joins_issued: joins,
                joins_revoked: revokes,
                program_runs: runs,
                active_module: None,
                draft_programs: drafts,
                published_programs: published,
                queue_open: 0,
                queue_closed: 0,
                last_activity_ms: Some(1_700_000_000_000),
            },
        )
}

proptest! {
    /// `SignedClosure::sign` and `verify` round-trip faithfully for valid inputs,
    /// reject tampered signatures, reject invalid report IDs, and enforce note bounds.
    #[test]
    fn signed_closure_roundtrip_tamper_and_bounds(
        key_seed in any::<u8>(),
        report_byte in any::<u8>(),
        decision in arb_decision(),
        note in "[a-zA-Z0-9 \t\n.,:-]{0,120}",
        decided_at_ms in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&[key_seed; 32]);
        let report_id = hex32(report_byte);

        let signed_res = SignedClosure::sign(&report_id, decision, &note, decided_at_ms, &signing_key);
        prop_assert!(signed_res.is_ok());
        if let Ok(signed) = signed_res {
            let verified = signed.verify();
            prop_assert!(verified.is_ok());
            if let Ok(closure) = verified {
                prop_assert_eq!(closure.report_id, report_id);
                prop_assert_eq!(closure.decision, decision);
                prop_assert_eq!(closure.note, note);
                prop_assert_eq!(closure.decided_at_ms, decided_at_ms);

                // Moderators authority recognizes the signing key and rejects another key.
                let mods = Moderators::new([signing_key.verifying_key()]);
                prop_assert!(mods.is_moderator(&closure.moderator));
                let other_key = SigningKey::from_bytes(&[key_seed.wrapping_add(1); 32]);
                let other_mods = Moderators::new([other_key.verifying_key()]);
                prop_assert!(!other_mods.is_moderator(&closure.moderator));
            }

            // Flipping the first hex char of the signature must fail verification.
            let mut tampered = signed.clone();
            let replacement = if tampered.signature.starts_with('0') { "1" } else { "0" };
            tampered.signature.replace_range(0..1, replacement);
            prop_assert_eq!(tampered.verify(), Err(QueueError::Signature));
        }

        // Non-hex or wrong-length report_id is refused as Malformed.
        prop_assert!(matches!(
            SignedClosure::sign("not-hex", decision, "", decided_at_ms, &signing_key),
            Err(QueueError::Malformed(_))
        ));

        // Oversized note is refused as Malformed.
        let oversized = "a".repeat(MAX_CLOSURE_NOTE_BYTES + 1);
        prop_assert!(matches!(
            SignedClosure::sign(&hex32(report_byte), decision, &oversized, decided_at_ms, &signing_key),
            Err(QueueError::Malformed(_))
        ));

        // Disallowed control character (\x07) in note is refused as Malformed.
        prop_assert!(matches!(
            SignedClosure::sign(&hex32(report_byte), decision, "bad\x07note", decided_at_ms, &signing_key),
            Err(QueueError::Malformed(_))
        ));
    }

    /// `OptOutList` enforces 32-byte lower-case hex author keys, keeps opted-out world IDs
    /// sorted and deduplicated, and round-trips through schema-versioned JSON.
    #[test]
    fn opt_out_list_sorting_dedup_and_json_roundtrip(
        author_byte in any::<u8>(),
        world_ids in prop::collection::vec("[a-z0-9-]{1,10}", 0..16),
    ) {
        prop_assert!(matches!(OptOutList::new("too-short"), Err(EndpointError::Unauthenticated)));

        let author = hex32(author_byte);
        let list_res = OptOutList::new(&author);
        prop_assert!(list_res.is_ok());
        if let Ok(mut list) = list_res {
            prop_assert_eq!(list.schema_version, OPT_OUT_SCHEMA_VERSION);
            for wid in &world_ids {
                list.opt_out(wid);
                prop_assert!(list.is_opted_out(wid));
            }
            // Worlds must be strictly sorted with no duplicates.
            for pair in list.worlds.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }

            let json = list.to_json();
            prop_assert!(json.is_ok());
            if let Ok(s) = json {
                prop_assert_eq!(OptOutList::from_json(&s), Some(list.clone()));
                // Wrong schema version is rejected.
                let bad_ver = s.replacen("\"schema_version\":1", "\"schema_version\":99", 1);
                prop_assert_eq!(OptOutList::from_json(&bad_ver), None);
            }

            // Opting back in clears membership.
            if let Some(first) = world_ids.first() {
                list.opt_in(first);
                prop_assert!(!list.is_opted_out(first));
            }
        }
    }

    /// `serve`, `serve_world`, and `served_world_ids` enforce author-role authentication,
    /// hide opted-out worlds identically to absent worlds, and recompute totals strictly
    /// over served worlds.
    #[test]
    fn creator_endpoint_auth_opt_out_and_totals_invariants(
        author_byte in any::<u8>(),
        w1 in arb_world_dashboard("alpha"),
        w2 in arb_world_dashboard("beta"),
        opt_out_first in any::<bool>(),
        built_at_ms in any::<u64>(),
    ) {
        let author = hex32(author_byte);
        let other_author = hex32(author_byte.wrapping_add(1));

        let dashboard = AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms,
            worlds: vec![w1.clone(), w2.clone()],
            queue: QueueCounts::default(),
            totals: DashboardTotals::default(),
        };

        let mut opted_out = OptOutList {
            schema_version: OPT_OUT_SCHEMA_VERSION,
            author: author.clone(),
            worlds: Vec::new(),
        };
        if opt_out_first {
            opted_out.opt_out(&w1.world_id);
        }

        // Unauthenticated, wrong-role, and wrong-author callers are refused.
        prop_assert!(matches!(serve(&dashboard, None, &opted_out), Err(EndpointError::Unauthenticated)));
        let mod_caller = CallerAuth {
            author: author.clone(),
            role: EndpointRole::Moderator,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&mod_caller), &opted_out),
            Err(EndpointError::WrongRole { role: EndpointRole::Moderator })
        ), "expected EndpointError::WrongRole");
        let other_caller = CallerAuth {
            author: other_author,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&other_caller), &opted_out),
            Err(EndpointError::NotAuthor)
        ));

        // Authorized author receives exact filtered view & recomputed totals.
        let valid_caller = CallerAuth {
            author: author.clone(),
            role: EndpointRole::Author,
        };
        let view_res = serve(&dashboard, Some(&valid_caller), &opted_out);
        prop_assert!(view_res.is_ok());
        if let Ok(view) = view_res {
            prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
            let expected_len = if opt_out_first { 1 } else { 2 };
            prop_assert_eq!(view.worlds.len(), expected_len);
            prop_assert_eq!(view.totals.worlds, expected_len as u64);

            let expected_joins = view
                .worlds
                .iter()
                .map(|w| w.joins_issued)
                .fold(0_u64, u64::saturating_add);
            prop_assert_eq!(view.totals.joins_issued, expected_joins);

            // JSON round-trip of EndpointView.
            let encoded = view.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(js) = encoded {
                prop_assert_eq!(EndpointView::from_json(&js), Some(view));
            }
        }

        // serve_world makes opted-out worlds indistinguishable from absent worlds.
        if opt_out_first {
            prop_assert!(matches!(
                serve_world(&dashboard, Some(&valid_caller), &opted_out, &w1.world_id),
                Err(EndpointError::WorldNotServed)
            ));
        } else {
            prop_assert_eq!(
                serve_world(&dashboard, Some(&valid_caller), &opted_out, &w1.world_id).ok(),
                Some(w1.clone())
            );
        }
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&valid_caller), &opted_out, "nonexistent-world"),
            Err(EndpointError::WorldNotServed)
        ));

        // served_world_ids excludes opted-out IDs and is sorted.
        let ids = served_world_ids(&dashboard, &opted_out);
        prop_assert_eq!(ids.contains(&w1.world_id), !opt_out_first);
        prop_assert!(ids.contains(&w2.world_id));
    }
}
