//! Property-based tests for `creator_dashboard` and `program_registry_pkarr`.
//!
//! Covers dashboard journal aggregation, sorted world output, no-surveillance
//! JSON invariants, fail-closed `from_json` tamper checks, canonical pkarr
//! pointer encoding/decoding, permutation invariance, Ed25519 signing/resolution,
//! and fetched bundle identity verification.

use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched, resolve_pointers, sign_pointers,
};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn author_hex_from_seed(seed: [u8; 32]) -> (SigningKey, String) {
    let key = SigningKey::from_bytes(&seed);
    let hex = encode_hex(&key.verifying_key().to_bytes());
    (key, hex)
}

fn build_journal(
    world_id: &str,
    issued_times: &[u64],
    revoked_times: &[u64],
    torn_tail: bool,
) -> String {
    let mut out = format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": MAX_JOURNAL_VERSION
        })
    );
    for (idx, at) in issued_times.iter().enumerate() {
        let line = serde_json::json!({
            "entry": "issued",
            "participant": {
                "id": (idx as u64).saturating_add(1),
                "display_name": "secret-visitor-name-sentinel"
            },
            "digest": "ef".repeat(32),
            "scopes": 1,
            "issued_at": at
        });
        out.push_str(&line.to_string());
        out.push('\n');
    }
    for (idx, at) in revoked_times.iter().enumerate() {
        let line = serde_json::json!({
            "entry": "revoked",
            "participant_id": (idx as u64).saturating_add(1),
            "revoked_at": at
        });
        out.push_str(&line.to_string());
        out.push('\n');
    }
    if torn_tail {
        out.push_str("{\"entry\":\"issued\",\"partial\":true");
    }
    out
}

proptest! {
    #[test]
    fn prop_dashboard_builder_rejects_invalid_author_hex(
        bad in "[A-Z0-9!@#]{0,63}|[g-z]{64}|[A-F]{64}",
        built_at_ms in any::<u64>(),
    ) {
        let res = DashboardBuilder::new(&bad, built_at_ms);
        prop_assert!(matches!(res, Err(DashboardError::Author)));
    }

    #[test]
    fn prop_dashboard_aggregates_sorted_roundtrips_and_enforces_no_surveillance(
        seed in any::<[u8; 32]>(),
        built_at_ms in any::<u64>(),
        issued_a in prop::collection::vec(1u64..10_000, 0..6),
        revoked_a in prop::collection::vec(1u64..10_000, 0..4),
        issued_b in prop::collection::vec(1u64..10_000, 0..6),
        torn_a in any::<bool>(),
        torn_b in any::<bool>(),
    ) {
        let (_, author) = author_hex_from_seed(seed);
        let mut builder = DashboardBuilder::new(&author, built_at_ms)
            .map_err(|err| TestCaseError::fail(format!("builder init failed: {err}")))?;
        let records = Records::default();

        // Insert out of lexicographic order ("world-z" before "world-a") to verify sorting.
        let journal_z = build_journal("world-z", &issued_a, &revoked_a, torn_a);
        let journal_a = build_journal("world-a", &issued_b, &[], torn_b);
        builder
            .add_world("world-z", Cursor::new(journal_z.as_bytes()), &records)
            .map_err(|err| TestCaseError::fail(format!("add world-z failed: {err}")))?;
        builder
            .add_world("world-a", Cursor::new(journal_a.as_bytes()), &records)
            .map_err(|err| TestCaseError::fail(format!("add world-a failed: {err}")))?;

        let dashboard = builder.finish(None);
        prop_assert_eq!(dashboard.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(dashboard.worlds.len(), 2);
        prop_assert_eq!(dashboard.worlds[0].world_id.as_str(), "world-a");
        prop_assert_eq!(dashboard.worlds[1].world_id.as_str(), "world-z");

        let expected_last_z = issued_a.iter().chain(revoked_a.iter()).copied().max();
        prop_assert_eq!(dashboard.worlds[1].joins_issued, issued_a.len() as u64);
        prop_assert_eq!(dashboard.worlds[1].joins_revoked, revoked_a.len() as u64);
        prop_assert_eq!(dashboard.worlds[1].torn_tail, torn_a);
        prop_assert_eq!(dashboard.worlds[1].last_activity_ms, expected_last_z);

        prop_assert_eq!(dashboard.worlds[0].joins_issued, issued_b.len() as u64);
        prop_assert_eq!(dashboard.worlds[0].torn_tail, torn_b);

        prop_assert_eq!(dashboard.totals.worlds, 2);
        prop_assert_eq!(
            dashboard.totals.joins_issued,
            (issued_a.len() + issued_b.len()) as u64
        );
        prop_assert_eq!(dashboard.totals.joins_revoked, revoked_a.len() as u64);

        let json = dashboard
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        // No-surveillance invariant: visitor names and capability digests never appear.
        prop_assert!(!json.contains("secret-visitor-name-sentinel"));
        prop_assert!(!json.contains(&"ef".repeat(32)));

        let decoded = AuthorDashboard::from_json(&json);
        prop_assert_eq!(decoded, Some(dashboard));

        // Tampering with schema_version, totals, or unknown fields must return None.
        let mut val: serde_json::Value = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("json parse failed: {err}")))?;
        if let Some(obj) = val.as_object_mut() {
            let mut wrong_ver = obj.clone();
            wrong_ver.insert(
                "schema_version".to_owned(),
                serde_json::json!(DASHBOARD_SCHEMA_VERSION.saturating_add(1)),
            );
            prop_assert_eq!(
                AuthorDashboard::from_json(&serde_json::Value::Object(wrong_ver).to_string()),
                None
            );

            let mut unknown_field = obj.clone();
            unknown_field.insert("extra_field".to_owned(), serde_json::json!(true));
            prop_assert_eq!(
                AuthorDashboard::from_json(&serde_json::Value::Object(unknown_field).to_string()),
                None
            );
        }
    }

    #[test]
    fn prop_dashboard_rejects_wrong_world_bad_version_and_duplicate_preserving_state(
        seed in any::<[u8; 32]>(),
        bad_version in prop_oneof![Just(0u32), (MAX_JOURNAL_VERSION + 1)..=(MAX_JOURNAL_VERSION + 20)],
    ) {
        let (_, author) = author_hex_from_seed(seed);
        let mut builder = DashboardBuilder::new(&author, 1_000)
            .map_err(|err| TestCaseError::fail(format!("builder init failed: {err}")))?;
        let records = Records::default();

        let good_journal = build_journal("world-ok", &[10], &[], false);
        builder
            .add_world("world-ok", Cursor::new(good_journal.as_bytes()), &records)
            .map_err(|err| TestCaseError::fail(format!("add good failed: {err}")))?;

        let dup = builder.add_world("world-ok", Cursor::new(good_journal.as_bytes()), &records);
        prop_assert!(matches!(dup, Err(DashboardError::DuplicateWorld(_))));

        let wrong_world_journal = build_journal("other-world", &[], &[], false);
        let wrong_res =
            builder.add_world("world-mismatch", Cursor::new(wrong_world_journal.as_bytes()), &records);
        prop_assert!(matches!(wrong_res, Err(DashboardError::WrongWorld { .. })), "expected WrongWorld");

        let bad_ver_journal = format!(
            "{}\n",
            serde_json::json!({
                "entry": "created",
                "world_id": "world-bad-ver",
                "version": bad_version
            })
        );
        let ver_res =
            builder.add_world("world-bad-ver", Cursor::new(bad_ver_journal.as_bytes()), &records);
        prop_assert!(matches!(ver_res, Err(DashboardError::UnsupportedJournalVersion { .. })), "expected UnsupportedJournalVersion");

        let finished = builder.finish(None);
        prop_assert_eq!(finished.worlds.len(), 1);
        prop_assert!(finished.world("world-ok").is_some());
    }
}

proptest! {
    #[test]
    fn prop_pointer_encode_decode_roundtrip_and_permutation_invariance(
        author_bytes in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{0,28}",
        version in any::<u64>(),
    ) {
        let pointer = GalleryPkarrPointer {
            author: author_hex_from_seed(author_bytes).1,
            name: name.clone(),
            version,
            content_hash: encode_hex(&hash_bytes),
        };
        let encoded = pointer
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);

        let decoded = GalleryPkarrPointer::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &pointer);

        // Permuted field order must still decode identically.
        let mut parts: Vec<&str> = encoded.split(';').collect();
        parts.reverse();
        let reversed = parts.join(";");
        let decoded_rev = GalleryPkarrPointer::decode(&reversed)
            .map_err(|err| TestCaseError::fail(format!("permuted decode failed: {err}")))?;
        prop_assert_eq!(decoded_rev, pointer);

        // Appending an unknown field or bad version tag must fail.
        prop_assert!(GalleryPkarrPointer::decode(&format!("{encoded};extra=1")).is_err(), "expected decode failure for unknown field");
        prop_assert!(GalleryPkarrPointer::decode(&encoded.replacen("v=1", "v=2", 1)).is_err());
    }

    #[test]
    fn prop_pointer_rejects_txt_separator_characters_in_name(
        author_bytes in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        prefix in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        sep in prop_oneof![Just(';'), Just('=')],
    ) {
        let pointer = GalleryPkarrPointer {
            author: author_hex_from_seed(author_bytes).1,
            name: format!("{prefix}{sep}{suffix}"),
            version: 1,
            content_hash: encode_hex(&hash_bytes),
        };
        prop_assert!(pointer.encode().is_err());
    }

    #[test]
    fn prop_sign_and_resolve_pointers_roundtrip_and_reject_tamper(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>().prop_filter("distinct key", |s| *s != [0u8; 32]),
        timestamp_us in 1u64..10_000_000_000_000,
        name_a in "a-[a-z0-9]{1,10}",
        name_b in "b-[a-z0-9]{1,10}",
        ver_a in 1u64..1000,
        ver_b in 1u64..1000,
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(seed != other_seed);
        let (key, author) = author_hex_from_seed(seed);
        let (other_key, _) = author_hex_from_seed(other_seed);
        let p_a = GalleryPkarrPointer {
            author: author.clone(),
            name: name_a,
            version: ver_a,
            content_hash: encode_hex(&hash_a),
        };
        let p_b = GalleryPkarrPointer {
            author,
            name: name_b,
            version: ver_b,
            content_hash: encode_hex(&hash_b),
        };

        // Empty list and duplicate names must be refused.
        prop_assert!(sign_pointers(&key, &[], timestamp_us).is_err());
        prop_assert!(sign_pointers(&key, &[p_a.clone(), p_a.clone()], timestamp_us).is_err());

        let item = sign_pointers(&key, &[p_a.clone(), p_b.clone()], timestamp_us)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        let payload = item.to_relay_payload();
        let pub_bytes = key.verifying_key().to_bytes();

        let (resolved_ts, resolved_ptrs) = resolve_pointers(&pub_bytes, &payload)
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?;
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved_ptrs, vec![p_a, p_b]);

        // Wrong verifying key and tampered payload must be rejected.
        prop_assert!(resolve_pointers(&other_key.verifying_key().to_bytes(), &payload).is_err());
        let mut tampered = payload;
        if let Some(last) = tampered.last_mut() {
            *last ^= 0xff;
        }
        prop_assert!(resolve_pointers(&pub_bytes, &tampered).is_err());
    }

    #[test]
    fn prop_check_fetched_matches_exact_bundle_identity(
        seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{1,16}",
        version in 1u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let bundle = export(
            payload,
            ProgramSpec {
                name: &name,
                version,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;

        let pointer = GalleryPkarrPointer::from_manifest(bundle.manifest());
        prop_assert!(check_fetched(&pointer, &bundle).is_ok());

        let mut wrong_ver = pointer;
        wrong_ver.version = version.wrapping_add(1);
        prop_assert!(check_fetched(&wrong_ver, &bundle).is_err());
    }
}
