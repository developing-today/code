//! Property-based tests for `id_store::replay_graph` (audit batch 185857).
//!
//! Covers `check_id` syntax validation, content-addressed put idempotence,
//! quarantine gating (`include_untrusted = false` vs `true`), `MAX_BYTES`
//! enforcement, lexicographic `page` cursor pagination, and persistence
//! across `ReplayGraph::open` reopens.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use id_core::id_shape::HashProfile;
use id_store::replay_graph::{MAX_BYTES, PAGE, ReplayGraph, Trust, check_id};
use proptest::prelude::*;
use serde::Serialize;
use tempfile::tempdir;

fn arb_valid_hex_id() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

/// The current `ReplayGraph::put` contract: stored bytes must be a
/// canonical signed-envelope JSON document (field order is part of the
/// canonical form), with the arbitrary content carried base64-encoded in
/// `payload`. Mirrors the sibling 220001 suite's envelope shape.
#[derive(Serialize)]
struct CanonicalEnvelope {
    schema: &'static str,
    namespace: &'static str,
    kind: &'static str,
    previous: Option<String>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
}

fn make_unsigned_envelope(payload: &[u8]) -> Vec<u8> {
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind: "run",
        previous: None,
        issuer: None,
        payload: STANDARD.encode(payload),
        signature: None,
    };
    serde_json::to_vec(&env).unwrap()
}

fn arb_envelope_payload() -> impl Strategy<Value = Vec<u8>> {
    ("[a-z0-9_-]{1,24}", any::<i64>(), any::<bool>()).prop_map(|(label, num, flag)| {
        let inner = serde_json::json!({
            "label": label,
            "num": num,
            "flag": flag,
        })
        .to_string()
        .into_bytes();
        make_unsigned_envelope(&inner)
    })
}

proptest! {
    #[test]
    fn check_id_accepts_64_char_lowercase_hex(id in arb_valid_hex_id()) {
        prop_assert!(check_id(&id).is_ok());
    }

    #[test]
    fn check_id_rejects_uppercase_or_wrong_length(
        bad in prop_oneof![
            "[0-9a-f]{0,63}",
            "[0-9a-f]{65,80}",
            "[0-9A-F]{64}".prop_filter("must contain uppercase", |s| s.bytes().any(|b| b.is_ascii_uppercase())),
            "[g-z]{64}",
        ]
    ) {
        prop_assert!(check_id(&bad).is_err());
    }

    #[test]
    fn put_unsigned_is_content_addressed_idempotent_and_quarantined(
        payload in arb_envelope_payload(),
    ) {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("replay.redb");
        let graph = ReplayGraph::open(&db_path, &[]).expect("open replay graph");

        let ev1 = graph.put(&payload, None).expect("put unsigned envelope");
        // Current id derivation: hex of the Atlas-chunk SHA-256 profile
        // digest over the complete envelope bytes.
        let expected_id = hex::encode(
            HashProfile::AtlasChunkSha256Utf8
                .digest(&payload)
                .expect("envelope bytes are valid UTF-8"),
        );

        prop_assert_eq!(&ev1.id, &expected_id);
        prop_assert_eq!(ev1.trust, Trust::Unsigned);
        prop_assert_eq!(ev1.size, payload.len());
        prop_assert!(graph.contains(&ev1.id).expect("contains"));

        // Second identical put must be idempotent. `Evidence` has no
        // `PartialEq` in the current production API, so compare field-wise.
        let ev2 = graph.put(&payload, None).expect("idempotent put");
        prop_assert_eq!(&ev2.id, &ev1.id);
        prop_assert_eq!(ev2.trust, ev1.trust);
        prop_assert_eq!(ev2.size, ev1.size);

        // Quarantined by default unless include_untrusted is true.
        prop_assert!(graph.get(&ev1.id, false).is_err());
        let (fetched_ev, fetched_bytes) = graph.get(&ev1.id, true).expect("get untrusted");
        prop_assert_eq!(&fetched_ev.id, &ev1.id);
        prop_assert_eq!(fetched_ev.trust, ev1.trust);
        prop_assert_eq!(fetched_ev.size, ev1.size);
        prop_assert_eq!(&fetched_bytes, &payload);

        // Trusted listing excludes unsigned; untrusted listing includes it.
        prop_assert!(graph.page(None, false).expect("trusted page").is_empty());
        prop_assert_eq!(graph.page(None, true).expect("all page"), vec![ev1.id.clone()]);

        // Reopen preserves stored object and trust classification.
        drop(graph);
        let reopened = ReplayGraph::open(&db_path, &[]).expect("reopen replay graph");
        prop_assert!(reopened.contains(&ev1.id).expect("contains after reopen"));
        let (re_ev, re_bytes) = reopened.get(&ev1.id, true).expect("get after reopen");
        prop_assert_eq!(&re_ev.id, &ev1.id);
        prop_assert_eq!(re_ev.trust, ev1.trust);
        prop_assert_eq!(re_ev.size, ev1.size);
        prop_assert_eq!(re_bytes, fetched_bytes);
    }

    #[test]
    fn page_returns_sorted_unique_ids_and_respects_cursor(
        payloads in prop::collection::vec(arb_envelope_payload(), 1..40),
    ) {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("paged.redb");
        let graph = ReplayGraph::open(&db_path, &[]).expect("open");

        let mut expected = std::collections::BTreeSet::new();
        for payload in &payloads {
            let ev = graph.put(payload, None).expect("put");
            expected.insert(ev.id);
        }

        let mut collected = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = graph.page(cursor.as_deref(), true).expect("page");
            prop_assert!(page.len() <= PAGE);
            prop_assert!(page.windows(2).all(|w| w[0] < w[1]));
            if let Some(ref prev) = cursor {
                prop_assert!(page.iter().all(|id| id > prev));
            }
            if page.is_empty() {
                break;
            }
            cursor = page.last().cloned();
            collected.extend(page);
            if collected.len() > expected.len() + 1 {
                prop_assert!(false, "pagination loop did not terminate");
            }
        }

        let expected_vec: Vec<String> = expected.into_iter().collect();
        prop_assert_eq!(collected, expected_vec);
    }

    #[test]
    fn non_json_or_non_object_payloads_are_rejected(
        raw in prop_oneof![
            Just(b"not json at all".to_vec()),
            Just(b"[1, 2, 3]".to_vec()),
            Just(b"\"a plain string\"".to_vec()),
            Just(b"42".to_vec()),
            Just(b"null".to_vec()),
        ]
    ) {
        let dir = tempdir().expect("tempdir");
        let graph = ReplayGraph::open(&dir.path().join("reject.redb"), &[]).expect("open");
        prop_assert!(graph.put(&raw, None).is_err());
    }
}

#[test]
fn oversize_payload_is_rejected() {
    let dir = tempdir().expect("tempdir");
    let graph = ReplayGraph::open(&dir.path().join("oversize.redb"), &[]).expect("open");
    let oversize = vec![b' '; MAX_BYTES + 1];
    assert!(graph.put(&oversize, None).is_err());
}
