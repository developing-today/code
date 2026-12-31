//! Defensive offline-replay verification tests for `id_worlds::safety_review_queue` (Refs #14464).
//!
//! Exercises `SignedClosure` wire strictness (oversized payload, duplicate JSON
//! keys, unknown fields, uppercase/short report IDs, control characters,
//! signature tampering), `ClosureLog::load` sequence continuity (gaps, zero
//! start, duplicate sequences, swapped lines, outer duplicate keys), duplicate
//! closure replay rejection, moderator authority enforcement vs. historical
//! key-rotation stability, `close()` failure atomicity including storage errors,
//! deterministic `ReviewQueue::rebuild` policy ordering and free-text
//! independence, clock-skewed timestamp replay behavior, and composite
//! `QueueItems` dispatch with orphan-closure isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{
    HostedScope, ReportFact, ReportLog, ReportReason, ReportTarget, SignedReport,
};
use id_worlds::safety_review_queue::{
    CLOSURES_FILE, ClosureDecision, ClosureFact, ClosureLog, MAX_CLOSURE_BYTES,
    MAX_CLOSURE_NOTE_BYTES, Moderators, QueueError, QueueItems, QueuePolicy, ReviewQueue,
    SignedClosure,
};
use id_worlds::world::Records;

const BASE_MS: u64 = 1_795_000_000_000;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hosted_scope() -> HostedScope {
    let mut scope = HostedScope::new();
    scope
        .host("alpha-world", &Records::new())
        .expect("host alpha-world");
    scope
        .host("beta-world", &Records::new())
        .expect("host beta-world");
    scope
}

fn file_report(
    log: &mut ReportLog,
    reporter_seed: u8,
    world: &str,
    reason: ReportReason,
    detail: &str,
    filed_at_ms: u64,
    dir: Option<&std::path::Path>,
) -> ReportFact {
    let signed = SignedReport::sign(
        ReportTarget::HostedWorld {
            world_id: world.to_owned(),
        },
        reason,
        detail,
        filed_at_ms,
        &key(reporter_seed),
    )
    .expect("sign test report");
    log.file(signed, &hosted_scope(), BASE_MS, dir)
        .expect("file test report")
}

#[test]
fn offline_replay_signed_closure_rejects_oversized_duplicate_keys_unknown_fields_and_ctrl_chars() {
    let mod_key = key(41);
    let report_id = "ab".repeat(32);

    // 1. Oversized outer closure JSON (> MAX_CLOSURE_BYTES) fails closed.
    let huge = SignedClosure {
        closure: " ".repeat(MAX_CLOSURE_BYTES + 1),
        signature: "00".repeat(64),
    };
    assert!(matches!(huge.verify(), Err(QueueError::Malformed(_))));

    // 2. Duplicate JSON key inside signed closure payload fails closed before signature check.
    let valid = SignedClosure::sign(
        &report_id,
        ClosureDecision::NoAction,
        "clean\tnote\nline2",
        BASE_MS,
        &mod_key,
    )
    .expect("sign valid closure with tab and newline");
    let verified = valid.verify().expect("verify valid closure");
    assert_eq!(verified.note, "clean\tnote\nline2");

    let dup_key_payload = format!(
        r#"{{"moderator":"{}","report_id":"{report_id}","decision":"no_action","decision":"actioned","decided_at_ms":{BASE_MS}}}"#,
        verified.moderator
    );
    let dup_key = SignedClosure {
        closure: dup_key_payload,
        signature: valid.signature.clone(),
    };
    assert!(matches!(dup_key.verify(), Err(QueueError::Malformed(_))));

    // 3. Unknown field inside Closure fails closed via deny_unknown_fields.
    let unknown_field_payload = format!(
        r#"{{"moderator":"{}","report_id":"{report_id}","decision":"no_action","decided_at_ms":{BASE_MS},"extra":true}}"#,
        verified.moderator
    );
    let unknown_field = SignedClosure {
        closure: unknown_field_payload,
        signature: valid.signature.clone(),
    };
    assert!(matches!(
        unknown_field.verify(),
        Err(QueueError::Malformed(_))
    ));

    // 4. Uppercase hex report_id, oversized note, and forbidden control characters fail closed.
    let upper_id = "AB".repeat(32);
    assert!(matches!(
        SignedClosure::sign(&upper_id, ClosureDecision::Duplicate, "", BASE_MS, &mod_key),
        Err(QueueError::Malformed(_))
    ));
    let long_note = "x".repeat(MAX_CLOSURE_NOTE_BYTES + 1);
    assert!(matches!(
        SignedClosure::sign(
            &report_id,
            ClosureDecision::Actioned,
            &long_note,
            BASE_MS,
            &mod_key
        ),
        Err(QueueError::Malformed(_))
    ));
    for bad_note in ["cr\rnot-allowed", "nul\0byte", "esc\x1bseq"] {
        assert!(matches!(
            SignedClosure::sign(
                &report_id,
                ClosureDecision::Actioned,
                bad_note,
                BASE_MS,
                &mod_key
            ),
            Err(QueueError::Malformed(_))
        ));
    }

    // 5. Short signature and modified closure bytes fail with QueueError::Signature.
    let mut short_sig = valid.clone();
    short_sig.signature = "00".repeat(32);
    assert_eq!(short_sig.verify(), Err(QueueError::Signature));

    let mut tampered_body = valid;
    tampered_body.closure.push(' ');
    assert_eq!(tampered_body.verify(), Err(QueueError::Signature));
}

#[test]
fn offline_replay_closure_log_load_enforces_strict_sequence_and_outer_json_hygiene() {
    let mod_key = key(42);
    let auth = Moderators::new([mod_key.verifying_key()]);

    // Missing file loads as empty log.
    let empty_dir = tempfile::tempdir().expect("empty tempdir");
    let empty_log = ClosureLog::load(empty_dir.path()).expect("missing closures.jsonl is empty");
    assert!(empty_log.is_empty());

    // Build two genuine ClosureFacts on disk.
    let src_dir = tempfile::tempdir().expect("src tempdir");
    let mut reports = ReportLog::new();
    let r1 = file_report(
        &mut reports,
        1,
        "alpha-world",
        ReportReason::Spam,
        "a",
        BASE_MS - 20,
        None,
    );
    let r2 = file_report(
        &mut reports,
        2,
        "alpha-world",
        ReportReason::Abuse,
        "b",
        BASE_MS - 10,
        None,
    );
    let mut closures = ClosureLog::new();
    let f1 = closures
        .close(
            SignedClosure::sign(&r1.id, ClosureDecision::NoAction, "", BASE_MS, &mod_key)
                .expect("sign f1"),
            &auth,
            &reports,
            BASE_MS,
            Some(src_dir.path()),
        )
        .expect("close r1");
    let f2 = closures
        .close(
            SignedClosure::sign(&r2.id, ClosureDecision::Actioned, "", BASE_MS + 1, &mod_key)
                .expect("sign f2"),
            &auth,
            &reports,
            BASE_MS + 1,
            Some(src_dir.path()),
        )
        .expect("close r2");

    let l1 = serde_json::to_string(&f1).expect("serialize f1");
    let l2 = serde_json::to_string(&f2).expect("serialize f2");

    // Blank lines between valid entries are accepted.
    let blank_dir = tempfile::tempdir().expect("blank tempdir");
    std::fs::write(
        blank_dir.path().join(CLOSURES_FILE),
        format!("\n{l1}\n   \n{l2}\n"),
    )
    .expect("write blank-padded log");
    assert_eq!(
        ClosureLog::load(blank_dir.path())
            .expect("load blank-padded")
            .len(),
        2
    );

    // Sequence starting at 0 fails closed.
    let seq0 = ClosureFact {
        sequence: 0,
        ..f1.clone()
    };
    let dir0 = tempfile::tempdir().expect("dir0");
    std::fs::write(
        dir0.path().join(CLOSURES_FILE),
        format!("{}\n", serde_json::to_string(&seq0).expect("ser seq0")),
    )
    .expect("write seq0");
    assert!(matches!(
        ClosureLog::load(dir0.path()),
        Err(QueueError::Malformed(_))
    ));

    // Gap (1 then 3) fails closed.
    let seq3 = ClosureFact {
        sequence: 3,
        ..f2.clone()
    };
    let dir_gap = tempfile::tempdir().expect("dir_gap");
    std::fs::write(
        dir_gap.path().join(CLOSURES_FILE),
        format!(
            "{l1}\n{}\n",
            serde_json::to_string(&seq3).expect("ser seq3")
        ),
    )
    .expect("write gap");
    assert!(matches!(
        ClosureLog::load(dir_gap.path()),
        Err(QueueError::Malformed(_))
    ));

    // Swapped sequence order (2 then 1) fails closed.
    let dir_swap = tempfile::tempdir().expect("dir_swap");
    std::fs::write(dir_swap.path().join(CLOSURES_FILE), format!("{l2}\n{l1}\n"))
        .expect("write swap");
    assert!(matches!(
        ClosureLog::load(dir_swap.path()),
        Err(QueueError::Malformed(_))
    ));

    // Outer duplicate JSON key on ClosureFact fails closed.
    let dup_outer = l1.replacen("\"sequence\":1", "\"sequence\":1,\"sequence\":1", 1);
    let dir_dup = tempfile::tempdir().expect("dir_dup");
    std::fs::write(dir_dup.path().join(CLOSURES_FILE), format!("{dup_outer}\n"))
        .expect("write dup_outer");
    assert!(matches!(
        ClosureLog::load(dir_dup.path()),
        Err(QueueError::Malformed(_))
    ));

    // Outer unknown field on ClosureFact fails closed via deny_unknown_fields.
    let extra_outer = l1.replacen("\"sequence\":1", "\"sequence\":1,\"injected\":true", 1);
    let dir_extra = tempfile::tempdir().expect("dir_extra");
    std::fs::write(
        dir_extra.path().join(CLOSURES_FILE),
        format!("{extra_outer}\n"),
    )
    .expect("write extra_outer");
    assert!(matches!(
        ClosureLog::load(dir_extra.path()),
        Err(QueueError::Malformed(_))
    ));
}

#[test]
fn offline_replay_closure_log_load_rejects_duplicate_report_closure_even_with_valid_second_mod() {
    let mod_a = key(50);
    let mod_b = key(51);
    let report_id = "cd".repeat(32);

    let f1 = ClosureFact {
        sequence: 1,
        logged_at_ms: BASE_MS,
        signed: SignedClosure::sign(
            &report_id,
            ClosureDecision::Actioned,
            "first",
            BASE_MS,
            &mod_a,
        )
        .expect("sign f1"),
    };
    let f2 = ClosureFact {
        sequence: 2,
        logged_at_ms: BASE_MS + 10,
        signed: SignedClosure::sign(
            &report_id,
            ClosureDecision::NoAction,
            "conflicting replay",
            BASE_MS + 10,
            &mod_b,
        )
        .expect("sign f2"),
    };

    let dir = tempfile::tempdir().expect("dup replay tempdir");
    std::fs::write(
        dir.path().join(CLOSURES_FILE),
        format!(
            "{}\n{}\n",
            serde_json::to_string(&f1).expect("ser f1"),
            serde_json::to_string(&f2).expect("ser f2")
        ),
    )
    .expect("write duplicate closure log");

    assert_eq!(
        ClosureLog::load(dir.path()),
        Err(QueueError::AlreadyClosed(report_id))
    );
}

#[test]
fn offline_replay_moderator_rotation_preserves_history_while_blocking_new_closures() {
    let dir = tempfile::tempdir().expect("rotation tempdir");
    let mod_old = key(60);
    let mod_new = key(61);

    let mut reports = ReportLog::new();
    let r1 = file_report(
        &mut reports,
        1,
        "alpha-world",
        ReportReason::Abuse,
        "first",
        BASE_MS - 30,
        Some(dir.path()),
    );
    let r2 = file_report(
        &mut reports,
        2,
        "alpha-world",
        ReportReason::Spam,
        "second",
        BASE_MS - 20,
        Some(dir.path()),
    );

    let old_auth = Moderators::new([mod_old.verifying_key()]);
    let mut closures = ClosureLog::new();
    closures
        .close(
            SignedClosure::sign(
                &r1.id,
                ClosureDecision::Actioned,
                "handled",
                BASE_MS,
                &mod_old,
            )
            .expect("sign r1"),
            &old_auth,
            &reports,
            BASE_MS,
            Some(dir.path()),
        )
        .expect("old moderator closes r1");

    // Rotate authority: remove mod_old, grant mod_new.
    let new_auth = Moderators::new([mod_new.verifying_key()]);

    // Reloading from disk and rebuilding the queue still accepts r1's historical closure.
    let mut reloaded_closures = ClosureLog::load(dir.path()).expect("reload closures");
    let reloaded_reports = ReportLog::load(dir.path()).expect("reload reports");
    let queue = ReviewQueue::rebuild(
        &reloaded_reports,
        &reloaded_closures,
        &QueuePolicy::default(),
    )
    .expect("rebuild after rotation");
    assert_eq!(queue.closed().len(), 1);
    assert_eq!(queue.closed()[0].fact.id, r1.id);
    assert_eq!(queue.open().len(), 1);
    assert_eq!(queue.open()[0].fact.id, r2.id);

    // Revoked mod_old can no longer close r2.
    let revoked_attempt =
        SignedClosure::sign(&r2.id, ClosureDecision::NoAction, "", BASE_MS + 5, &mod_old)
            .expect("sign revoked attempt");
    assert!(matches!(
        reloaded_closures.close(
            revoked_attempt,
            &new_auth,
            &reloaded_reports,
            BASE_MS + 5,
            Some(dir.path())
        ),
        Err(QueueError::NotModerator(_))
    ));
    assert_eq!(reloaded_closures.len(), 1);

    // Active mod_new closes r2 cleanly.
    let valid_new = SignedClosure::sign(
        &r2.id,
        ClosureDecision::Duplicate,
        "",
        BASE_MS + 6,
        &mod_new,
    )
    .expect("sign new mod closure");
    let fact2 = reloaded_closures
        .close(
            valid_new,
            &new_auth,
            &reloaded_reports,
            BASE_MS + 6,
            Some(dir.path()),
        )
        .expect("new moderator closes r2");
    assert_eq!(fact2.sequence, 2);
}

#[test]
fn offline_replay_close_failure_atomicity_including_storage_error() {
    let mod_key = key(70);
    let stranger_key = key(71);
    let auth = Moderators::new([mod_key.verifying_key()]);

    let mut reports = ReportLog::new();
    let r1 = file_report(
        &mut reports,
        1,
        "alpha-world",
        ReportReason::Other,
        "",
        BASE_MS - 10,
        None,
    );
    let mut closures = ClosureLog::new();

    // 1. Storage failure: create a directory at closures.jsonl so opening it as a file fails.
    let broken_dir = tempfile::tempdir().expect("broken tempdir");
    std::fs::create_dir(broken_dir.path().join(CLOSURES_FILE))
        .expect("create blocking directory at closures.jsonl");

    let valid_signed =
        SignedClosure::sign(&r1.id, ClosureDecision::Actioned, "note", BASE_MS, &mod_key)
            .expect("sign valid closure");
    assert!(matches!(
        closures.close(
            valid_signed.clone(),
            &auth,
            &reports,
            BASE_MS,
            Some(broken_dir.path())
        ),
        Err(QueueError::Storage(_))
    ));
    assert!(closures.is_empty());
    assert!(closures.closure_of(&r1.id).is_none());

    // 2. Non-moderator and unknown report leave log untouched.
    let stranger = SignedClosure::sign(
        &r1.id,
        ClosureDecision::NoAction,
        "",
        BASE_MS,
        &stranger_key,
    )
    .expect("sign stranger");
    assert!(matches!(
        closures.close(stranger, &auth, &reports, BASE_MS, None),
        Err(QueueError::NotModerator(_))
    ));

    let unknown = SignedClosure::sign(
        &"ef".repeat(32),
        ClosureDecision::NoAction,
        "",
        BASE_MS,
        &mod_key,
    )
    .expect("sign unknown");
    assert!(matches!(
        closures.close(unknown, &auth, &reports, BASE_MS, None),
        Err(QueueError::UnknownReport(_))
    ));
    assert!(closures.is_empty());

    // 3. Valid close succeeds, and subsequent duplicate close leaves sequence/facts untouched.
    let closed = closures
        .close(valid_signed, &auth, &reports, BASE_MS, None)
        .expect("close r1");
    assert_eq!(closed.sequence, 1);

    let dup = SignedClosure::sign(
        &r1.id,
        ClosureDecision::Duplicate,
        "",
        BASE_MS + 1,
        &mod_key,
    )
    .expect("sign dup");
    assert_eq!(
        closures.close(dup, &auth, &reports, BASE_MS + 1, None),
        Err(QueueError::AlreadyClosed(r1.id))
    );
    assert_eq!(closures.len(), 1);
}

#[test]
fn offline_replay_queue_ordering_ignores_free_text_and_handles_unlisted_reasons_and_closure_order()
{
    let mod_key = key(80);
    let auth = Moderators::new([mod_key.verifying_key()]);

    let mut reports = ReportLog::new();
    // Same reason and identical filed_at_ms; wildly different free-text detail must NOT affect order.
    let tie_first = file_report(
        &mut reports,
        1,
        "alpha-world",
        ReportReason::Spam,
        "zzzzz URGENT PRIORITY 0",
        BASE_MS - 100,
        None,
    );
    let tie_second = file_report(
        &mut reports,
        2,
        "alpha-world",
        ReportReason::Spam,
        "aaaaa",
        BASE_MS - 100,
        None,
    );
    let abuse_late = file_report(
        &mut reports,
        3,
        "beta-world",
        ReportReason::Abuse,
        "late abuse",
        BASE_MS - 5,
        None,
    );
    let other_early = file_report(
        &mut reports,
        4,
        "beta-world",
        ReportReason::Other,
        "early other",
        BASE_MS - 500,
        None,
    );

    // Custom policy listing only Impersonation: all four reports are unlisted and share fallback rank,
    // so they must sort strictly by (filed_at_ms, sequence).
    let sparse_policy = QueuePolicy {
        reason_order: vec![ReportReason::Impersonation],
    };
    let q_open = ReviewQueue::rebuild(&reports, &ClosureLog::new(), &sparse_policy)
        .expect("rebuild sparse policy");
    let open_ids: Vec<&str> = q_open
        .open()
        .iter()
        .map(|item| item.fact.id.as_str())
        .collect();
    assert_eq!(
        open_ids,
        vec![
            other_early.id.as_str(),
            tie_first.id.as_str(),
            tie_second.id.as_str(),
            abuse_late.id.as_str(),
        ]
    );

    // Close abuse_late FIRST, then other_early SECOND: closed() must reflect closure sequence order,
    // not original report filing order.
    let mut closures = ClosureLog::new();
    closures
        .close(
            SignedClosure::sign(
                &abuse_late.id,
                ClosureDecision::Actioned,
                "",
                BASE_MS,
                &mod_key,
            )
            .expect("sign abuse_late"),
            &auth,
            &reports,
            BASE_MS,
            None,
        )
        .expect("close abuse_late");
    closures
        .close(
            SignedClosure::sign(
                &other_early.id,
                ClosureDecision::NoAction,
                "",
                BASE_MS + 1,
                &mod_key,
            )
            .expect("sign other_early"),
            &auth,
            &reports,
            BASE_MS + 1,
            None,
        )
        .expect("close other_early");

    let q_closed = ReviewQueue::rebuild(&reports, &closures, &QueuePolicy::default())
        .expect("rebuild with closures");
    let closed_ids: Vec<&str> = q_closed
        .closed()
        .iter()
        .map(|item| item.fact.id.as_str())
        .collect();
    assert_eq!(
        closed_ids,
        vec![abuse_late.id.as_str(), other_early.id.as_str()]
    );
    assert_eq!(q_closed.open().len(), 2);
}

#[test]
fn offline_replay_clock_skew_and_non_monotonic_timestamps_preserve_sequence_order() {
    let dir = tempfile::tempdir().expect("skew tempdir");
    let mod_key = key(90);
    let auth = Moderators::new([mod_key.verifying_key()]);

    let mut reports = ReportLog::new();
    let r1 = file_report(
        &mut reports,
        1,
        "alpha-world",
        ReportReason::Abuse,
        "r1",
        BASE_MS,
        Some(dir.path()),
    );
    let r2 = file_report(
        &mut reports,
        2,
        "alpha-world",
        ReportReason::Abuse,
        "r2",
        BASE_MS + 1_000,
        Some(dir.path()),
    );

    // Close r2 with a far-future decided_at_ms and logged_at_ms, then close r1 with
    // backdated timestamps (decided_at_ms = 0, logged_at_ms < first closure's logged_at_ms).
    let mut closures = ClosureLog::new();
    let c1 = closures
        .close(
            SignedClosure::sign(
                &r2.id,
                ClosureDecision::Actioned,
                "skewed future",
                u64::MAX,
                &mod_key,
            )
            .expect("sign skewed future"),
            &auth,
            &reports,
            BASE_MS + 999_999,
            Some(dir.path()),
        )
        .expect("close r2 first");
    let c2 = closures
        .close(
            SignedClosure::sign(
                &r1.id,
                ClosureDecision::NoAction,
                "skewed past",
                0,
                &mod_key,
            )
            .expect("sign skewed past"),
            &auth,
            &reports,
            1,
            Some(dir.path()),
        )
        .expect("close r1 second");
    assert_eq!(c1.sequence, 1);
    assert_eq!(c2.sequence, 2);

    // Offline reload and rebuild must order closed items strictly by closure sequence [r2, r1],
    // never by skewed decided_at_ms or logged_at_ms.
    let reloaded_reports = ReportLog::load(dir.path()).expect("reload reports");
    let reloaded_closures = ClosureLog::load(dir.path()).expect("reload closures");
    let queue = ReviewQueue::rebuild(
        &reloaded_reports,
        &reloaded_closures,
        &QueuePolicy::default(),
    )
    .expect("rebuild skewed");
    assert!(queue.open().is_empty());
    let closed_ids: Vec<&str> = queue
        .closed()
        .iter()
        .map(|item| item.fact.id.as_str())
        .collect();
    assert_eq!(closed_ids, vec![r2.id.as_str(), r1.id.as_str()]);
    assert_eq!(
        queue.closed()[0]
            .closure
            .as_ref()
            .expect("c0")
            .decided_at_ms,
        u64::MAX
    );
    assert_eq!(
        queue.closed()[1]
            .closure
            .as_ref()
            .expect("c1")
            .decided_at_ms,
        0
    );
}

#[test]
fn offline_replay_composite_queue_items_and_orphan_closure_isolation() {
    struct ExternalAppealItems {
        known_id: String,
    }
    impl QueueItems for ExternalAppealItems {
        fn holds(&self, id: &str) -> bool {
            self.known_id == id
        }
    }

    let mod_key = key(95);
    let auth = Moderators::new([mod_key.verifying_key()]);
    let external_id = "11".repeat(32);
    let extra_items = ExternalAppealItems {
        known_id: external_id.clone(),
    };

    let mut reports = ReportLog::new();
    let r1 = file_report(
        &mut reports,
        1,
        "alpha-world",
        ReportReason::Spam,
        "",
        BASE_MS - 10,
        None,
    );
    let composite = (&reports, &extra_items);

    let mut closures = ClosureLog::new();
    // Closing an item known only to the second half of the tuple succeeds.
    let ext_fact = closures
        .close(
            SignedClosure::sign(
                &external_id,
                ClosureDecision::Actioned,
                "appeal",
                BASE_MS,
                &mod_key,
            )
            .expect("sign external"),
            &auth,
            &composite,
            BASE_MS,
            None,
        )
        .expect("close external item via tuple QueueItems");
    assert_eq!(ext_fact.sequence, 1);

    // Unknown ID absent from both halves fails closed.
    let unknown = SignedClosure::sign(
        &"22".repeat(32),
        ClosureDecision::NoAction,
        "",
        BASE_MS,
        &mod_key,
    )
    .expect("sign unknown");
    assert!(matches!(
        closures.close(unknown, &auth, &composite, BASE_MS, None),
        Err(QueueError::UnknownReport(_))
    ));

    // ReviewQueue::rebuild over ReportLog alone isolates the orphan external closure
    // without failing or closing r1.
    let queue = ReviewQueue::rebuild(&reports, &closures, &QueuePolicy::default())
        .expect("rebuild ignores orphan external closure");
    assert_eq!(queue.open().len(), 1);
    assert_eq!(queue.open()[0].fact.id, r1.id);
    assert!(queue.closed().is_empty());
}
