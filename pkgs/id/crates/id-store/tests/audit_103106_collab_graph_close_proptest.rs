//! Property-based audit suite for [`id_store::collab_graph`] session closure
//! (`pkgs/id/crates/id-store/src/collab_graph/close.rs`,
//! Gemini 22:49:01 id-store audit, 2027-01-02T16:31:06Z).
//!
//! Exercises `DocumentLog::close_session`, `DocumentLog::session_close`,
//! `DocumentLog::session_changelog`, `DocumentLog::document_changelog`,
//! `SessionClose`, `SessionRecord` (JSON round-trip & `deny_unknown_fields`),
//! and `ClosedSession` invariants.

use ed25519_dalek::SigningKey;
use id_store::collab_graph::{
    Descriptor, DocumentLog, Session, SessionClose, SessionRecord,
};
use id_store::talk_page::{ChangeKind, OpLogRange};
use proptest::prelude::*;
use serde_json::{Value, json};
use tempfile::TempDir;

const MAX_INDEX: u64 = (1_u64 << 53) - 1;

fn hex64_strategy() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(hex::encode)
}

fn signing_key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0_u8; 32];
    for (idx, slot) in bytes.iter_mut().enumerate() {
        let offset = u8::try_from(idx).unwrap_or(0);
        *slot = seed.wrapping_mul(31).wrapping_add(offset).wrapping_add(1);
    }
    SigningKey::from_bytes(&bytes)
}

fn participant_key_bytes(seed: u8) -> [u8; 32] {
    signing_key_from_seed(seed).verifying_key().to_bytes()
}

fn make_doc_and_log(
    origin_hex: &str,
    owner_hex: &str,
    build_hex: &str,
    classification: &str,
) -> Result<(TempDir, DocumentLog, String), TestCaseError> {
    let owner_id = format!("content/raw-blake3-256.{owner_hex}");
    let build_id = format!("content/raw-blake3-256.{build_hex}");
    let desc = Descriptor::new(
        origin_hex,
        "namespace",
        &owner_id,
        "rich",
        &build_id,
        classification,
    )
    .map_err(|err| TestCaseError::fail(format!("Descriptor::new failed: {err}")))?;
    let doc_id = desc
        .id()
        .map_err(|err| TestCaseError::fail(format!("Descriptor::id failed: {err}")))?;
    let dir = TempDir::new()
        .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
    let log = DocumentLog::open(dir.path().join("collab_close.redb"))
        .map_err(|err| TestCaseError::fail(format!("DocumentLog::open failed: {err}")))?;
    let pm = json!({
        "type": "doc",
        "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "audit" }] }]
    });
    log.create(&desc, &pm)
        .map_err(|err| TestCaseError::fail(format!("DocumentLog::create failed: {err}")))?;
    Ok((dir, log, doc_id))
}

fn make_session(
    doc_id: &str,
    session_name: &str,
    host_signer: &SigningKey,
    initial_head: &str,
    initial_version: u64,
) -> Session {
    Session {
        doc: doc_id.to_owned(),
        session: session_name.to_owned(),
        host: hex::encode(host_signer.verifying_key().as_bytes()),
        initial_head: initial_head.to_owned(),
        initial_version,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_close_session_roundtrip_idempotent_retry_and_first_closed_at_wins(
        origin_hex in hex64_strategy(),
        owner_hex in hex64_strategy(),
        build_hex in hex64_strategy(),
        host_seed in 1_u8..=40,
        member_seeds in prop::collection::btree_set(41_u8..=200, 1..=5),
        opened_at in 0_u64..=1_000_000_000,
        delta_1 in 0_u64..=100_000,
        delta_2 in 0_u64..=100_000,
        initial_version in 0_u64..=10_000,
        use_checkpoint_on_retry in any::<bool>(),
    ) {
        let (_dir, log, doc_id) = make_doc_and_log(&origin_hex, &owner_hex, &build_hex, "public")?;
        let host_signer = signing_key_from_seed(host_seed);
        let session = make_session(&doc_id, "sess-primary", &host_signer, &origin_hex, initial_version);

        let mut participants: Vec<[u8; 32]> = member_seeds
            .iter()
            .copied()
            .map(participant_key_bytes)
            .collect();
        let closed_at_1 = opened_at.saturating_add(delta_1);
        let closed_at_2 = opened_at.saturating_add(delta_2);

        let close_1 = SessionClose {
            participants: &participants,
            opened_at,
            closed_at: closed_at_1,
            ceiling: "public",
            expected_through: None,
            expected_head: None,
        };
        let closed = log
            .close_session(&session, &host_signer, close_1, |_, _, _| true)
            .map_err(|err| TestCaseError::fail(format!("first close_session failed: {err}")))?;

        let mut expected_roster: Vec<String> = participants.iter().map(hex::encode).collect();
        expected_roster.sort_unstable();

        prop_assert_eq!(closed.record.schema.as_str(), "id.collab.session/v1");
        prop_assert_eq!(closed.record.doc.as_str(), doc_id.as_str());
        prop_assert_eq!(closed.record.classification.as_str(), "public");
        prop_assert_eq!(closed.record.session.as_str(), "sess-primary");
        prop_assert_eq!(closed.record.participants.as_slice(), expected_roster.as_slice());
        prop_assert_eq!(closed.record.opened_at, opened_at);
        prop_assert_eq!(closed.record.closed_at, closed_at_1);
        prop_assert_eq!(closed.record.initial_version, initial_version);
        prop_assert!(closed.record.op_log.is_none());
        prop_assert_eq!(closed.entry.signed().kind(), ChangeKind::Session);
        prop_assert_eq!(closed.entry.signed().seq(), 0);

        let fetched = log
            .session_close(&session, "public")
            .map_err(|err| TestCaseError::fail(format!("session_close failed: {err}")))?;
        prop_assert!(fetched.is_some());
        if let Some(found) = fetched {
            prop_assert!(found == closed);
        }

        let doc_cl = log
            .document_changelog(&doc_id, "public")
            .map_err(|err| TestCaseError::fail(format!("document_changelog failed: {err}")))?;
        let sess_cl = log
            .session_changelog(&doc_id, "public")
            .map_err(|err| TestCaseError::fail(format!("session_changelog failed: {err}")))?;
        prop_assert_eq!(doc_cl.len(), 1);
        prop_assert_eq!(sess_cl.len(), 1);
        prop_assert_eq!(doc_cl.first(), Some(&closed.entry));

        // Reverse participant order and supply a different closed_at on retry:
        // idempotent retry must succeed and preserve the first committed closed_at.
        participants.reverse();
        let retry_head = if use_checkpoint_on_retry {
            let cp = closed
                .entry
                .checkpoint()
                .map_err(|err| TestCaseError::fail(format!("checkpoint failed: {err}")))?;
            Some(cp)
        } else {
            None
        };
        let close_2 = SessionClose {
            participants: &participants,
            opened_at,
            closed_at: closed_at_2,
            ceiling: "public",
            expected_through: None,
            expected_head: retry_head,
        };
        let retried = log
            .close_session(&session, &host_signer, close_2, |_, _, _| true)
            .map_err(|err| TestCaseError::fail(format!("idempotent retry failed: {err}")))?;
        prop_assert!(retried == closed);
        prop_assert_eq!(retried.record.closed_at, closed_at_1);
    }

    #[test]
    fn prop_sequential_sessions_build_monotonic_changelog_and_reject_stale_head(
        origin_hex in hex64_strategy(),
        owner_hex in hex64_strategy(),
        build_hex in hex64_strategy(),
        host_seed in 1_u8..=40,
        session_count in 2_usize..=4,
        base_time in 1_000_u64..=1_000_000,
    ) {
        let (_dir, log, doc_id) = make_doc_and_log(&origin_hex, &owner_hex, &build_hex, "internal")?;
        let host_signer = signing_key_from_seed(host_seed);
        let participants = [participant_key_bytes(90), participant_key_bytes(91)];

        let mut head = None;
        for idx in 0..session_count {
            let idx_u64 = u64::try_from(idx).unwrap_or(0);
            let name = format!("seq-session-{idx}");
            let session = make_session(&doc_id, &name, &host_signer, &origin_hex, idx_u64);
            let opened_at = base_time.saturating_add(idx_u64.saturating_mul(100));
            let closed_at = opened_at.saturating_add(50);

            let closed = log
                .close_session(
                    &session,
                    &host_signer,
                    SessionClose {
                        participants: &participants,
                        opened_at,
                        closed_at,
                        ceiling: "internal",
                        expected_through: None,
                        expected_head: head,
                    },
                    |_, _, _| true,
                )
                .map_err(|err| TestCaseError::fail(format!("session {idx} close failed: {err}")))?;

            prop_assert_eq!(closed.entry.signed().seq(), idx_u64);
            let next_head = closed
                .entry
                .checkpoint()
                .map_err(|err| TestCaseError::fail(format!("checkpoint failed: {err}")))?;
            head = Some(next_head);
        }

        let entries = log
            .document_changelog(&doc_id, "internal")
            .map_err(|err| TestCaseError::fail(format!("document_changelog failed: {err}")))?;
        prop_assert_eq!(entries.len(), session_count);
        for (idx, entry) in entries.iter().enumerate() {
            prop_assert_eq!(entry.signed().seq(), u64::try_from(idx).unwrap_or(0));
        }

        // Closing a fresh session with stale expected_head = None must fail.
        let stale_session = make_session(&doc_id, "stale-session", &host_signer, &origin_hex, 0);
        let stale_res = log.close_session(
            &stale_session,
            &host_signer,
            SessionClose {
                participants: &participants,
                opened_at: base_time,
                closed_at: base_time.saturating_add(10),
                ceiling: "internal",
                expected_through: None,
                expected_head: None,
            },
            |_, _, _| true,
        );
        prop_assert!(stale_res.is_err(), "stale expected_head must be rejected");
    }

    #[test]
    fn prop_close_session_rejects_wrong_signer_denied_auth_bad_time_and_ceiling(
        origin_hex in hex64_strategy(),
        owner_hex in hex64_strategy(),
        build_hex in hex64_strategy(),
        host_seed in 1_u8..=40,
        wrong_seed in 41_u8..=80,
        opened_at in 10_u64..=1_000_000,
    ) {
        let (_dir, log, doc_id) = make_doc_and_log(&origin_hex, &owner_hex, &build_hex, "private")?;
        let host_signer = signing_key_from_seed(host_seed);
        let wrong_signer = signing_key_from_seed(wrong_seed);
        let session = make_session(&doc_id, "gated-session", &host_signer, &origin_hex, 0);
        let participants = [participant_key_bytes(101)];

        // 1. Wrong signer
        let wrong_signer_res = log.close_session(
            &session,
            &wrong_signer,
            SessionClose {
                participants: &participants,
                opened_at,
                closed_at: opened_at,
                ceiling: "private",
                expected_through: None,
                expected_head: None,
            },
            |_, _, _| true,
        );
        prop_assert!(wrong_signer_res.is_err());

        // 2. Authorization callback denies
        let denied_res = log.close_session(
            &session,
            &host_signer,
            SessionClose {
                participants: &participants,
                opened_at,
                closed_at: opened_at,
                ceiling: "private",
                expected_through: None,
                expected_head: None,
            },
            |_, _, _| false,
        );
        prop_assert!(denied_res.is_err());

        // 3. Reversed timestamps (opened_at > closed_at)
        let bad_order_res = log.close_session(
            &session,
            &host_signer,
            SessionClose {
                participants: &participants,
                opened_at,
                closed_at: opened_at.saturating_sub(1),
                ceiling: "private",
                expected_through: None,
                expected_head: None,
            },
            |_, _, _| true,
        );
        prop_assert!(bad_order_res.is_err());

        // 4. closed_at exceeds MAX_INDEX (2^53 - 1)
        let overflow_time_res = log.close_session(
            &session,
            &host_signer,
            SessionClose {
                participants: &participants,
                opened_at,
                closed_at: MAX_INDEX.saturating_add(1),
                ceiling: "private",
                expected_through: None,
                expected_head: None,
            },
            |_, _, _| true,
        );
        prop_assert!(overflow_time_res.is_err());

        // 5. Caller ceiling below document classification ("public" < "private")
        let low_ceiling_res = log.close_session(
            &session,
            &host_signer,
            SessionClose {
                participants: &participants,
                opened_at,
                closed_at: opened_at,
                ceiling: "public",
                expected_through: None,
                expected_head: None,
            },
            |_, _, _| true,
        );
        prop_assert!(low_ceiling_res.is_err());

        // None of the rejected attempts may commit anything.
        let fetched = log
            .session_close(&session, "private")
            .map_err(|err| TestCaseError::fail(format!("session_close failed: {err}")))?;
        prop_assert!(fetched.is_none());
    }

    #[test]
    fn prop_close_session_rejects_duplicate_weak_and_conflicting_retry(
        origin_hex in hex64_strategy(),
        owner_hex in hex64_strategy(),
        build_hex in hex64_strategy(),
        host_seed in 1_u8..=40,
        member_a in 41_u8..=100,
        member_b in 101_u8..=200,
        opened_at in 100_u64..=1_000_000,
    ) {
        let (_dir, log, doc_id) = make_doc_and_log(&origin_hex, &owner_hex, &build_hex, "public")?;
        let host_signer = signing_key_from_seed(host_seed);
        let session = make_session(&doc_id, "roster-session", &host_signer, &origin_hex, 0);
        let key_a = participant_key_bytes(member_a);
        let key_b = participant_key_bytes(member_b);

        // Duplicate participant rejected
        let dup_res = log.close_session(
            &session,
            &host_signer,
            SessionClose {
                participants: &[key_a, key_a],
                opened_at,
                closed_at: opened_at,
                ceiling: "public",
                expected_through: None,
                expected_head: None,
            },
            |_, _, _| true,
        );
        prop_assert!(dup_res.is_err());

        // Weak all-zero Ed25519 key rejected
        let weak_res = log.close_session(
            &session,
            &host_signer,
            SessionClose {
                participants: &[[0_u8; 32]],
                opened_at,
                closed_at: opened_at,
                ceiling: "public",
                expected_through: None,
                expected_head: None,
            },
            |_, _, _| true,
        );
        prop_assert!(weak_res.is_err());

        // Commit valid close with [key_a]
        let committed = log
            .close_session(
                &session,
                &host_signer,
                SessionClose {
                    participants: &[key_a],
                    opened_at,
                    closed_at: opened_at.saturating_add(5),
                    ceiling: "public",
                    expected_through: None,
                    expected_head: None,
                },
                |_, _, _| true,
            )
            .map_err(|err| TestCaseError::fail(format!("valid close failed: {err}")))?;
        let cp = committed
            .entry
            .checkpoint()
            .map_err(|err| TestCaseError::fail(format!("checkpoint failed: {err}")))?;

        // Conflicting retry: altered opened_at
        let conflict_opened = log.close_session(
            &session,
            &host_signer,
            SessionClose {
                participants: &[key_a],
                opened_at: opened_at.saturating_sub(1),
                closed_at: opened_at.saturating_add(5),
                ceiling: "public",
                expected_through: None,
                expected_head: Some(cp),
            },
            |_, _, _| true,
        );
        prop_assert!(conflict_opened.is_err());

        // Conflicting retry: altered participant roster
        let conflict_roster = log.close_session(
            &session,
            &host_signer,
            SessionClose {
                participants: &[key_a, key_b],
                opened_at,
                closed_at: opened_at.saturating_add(5),
                ceiling: "public",
                expected_through: None,
                expected_head: Some(cp),
            },
            |_, _, _| true,
        );
        prop_assert!(conflict_roster.is_err());
    }

    #[test]
    fn prop_session_record_serde_json_roundtrip_and_deny_unknown_fields(
        doc_hex in hex64_strategy(),
        host_hex in hex64_strategy(),
        init_hex in hex64_strategy(),
        opened_at in 0_u64..=MAX_INDEX,
        closed_delta in 0_u64..=10_000,
        initial_version in 0_u64..=MAX_INDEX,
        first_bytes in prop::array::uniform32(any::<u8>()),
        last_bytes in prop::array::uniform32(any::<u8>()),
        op_count in 1_u64..=100_000,
        has_op_log in any::<bool>(),
    ) {
        let op_log = has_op_log.then_some(OpLogRange {
            first: first_bytes,
            last: last_bytes,
            count: op_count,
        });
        let record = SessionRecord {
            schema: "id.collab.session/v1".to_owned(),
            doc: format!("content/raw-blake3-256.{doc_hex}"),
            classification: "public".to_owned(),
            session: "serde-session".to_owned(),
            host: host_hex,
            participants: vec![hex::encode(participant_key_bytes(11))],
            opened_at,
            closed_at: opened_at.saturating_add(closed_delta).min(MAX_INDEX),
            initial_head: init_hex,
            initial_version,
            op_log,
        };

        let bytes = serde_json::to_vec(&record)
            .map_err(|err| TestCaseError::fail(format!("to_vec failed: {err}")))?;
        let decoded: SessionRecord = serde_json::from_slice(&bytes)
            .map_err(|err| TestCaseError::fail(format!("from_slice failed: {err}")))?;
        prop_assert!(decoded == record);

        // Verify camelCase keys and deny_unknown_fields enforcement.
        let mut val: Value = serde_json::from_slice(&bytes)
            .map_err(|err| TestCaseError::fail(format!("json Value decode failed: {err}")))?;
        prop_assert!(val.get("openedAt").is_some());
        prop_assert!(val.get("closedAt").is_some());
        prop_assert!(val.get("initialHead").is_some());
        prop_assert!(val.get("initialVersion").is_some());
        prop_assert!(val.get("opLog").is_some());

        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpectedExtraField".to_owned(), Value::Bool(true));
        }
        let unknown_res: Result<SessionRecord, _> = serde_json::from_value(val);
        prop_assert!(unknown_res.is_err(), "unknown fields must be rejected");
    }
}
