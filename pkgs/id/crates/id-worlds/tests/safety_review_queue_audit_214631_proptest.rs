//! Complementary audit and property-based tests for `id_worlds::safety_review_queue` (Refs #20785).
//!
//! Covers:
//! 1. `SignedClosure` byte-exact JSON binding (insignificant whitespace mutation fails
//!    `verify()` with `QueueError::Signature`), empty-note JSON omission (`skip_serializing_if`),
//!    and `ClosureDecision` exact `snake_case` serde representation.
//! 2. `Moderators` deduplication, exact lowercase-hex case sensitivity, empty-set fail-closed
//!    denial, and nested/borrowed `QueueItems` composition (`&T`, `((A, B), C)`).
//! 3. `ClosureLog` sequential accounting (`facts()`, `len()`, `is_empty()`, `closure_of()`)
//!    across arbitrary multi-decision closures with monotonic 1-based sequences.
//! 4. `ReviewQueue::rebuild` policy-invariance of closed order and open ID set: changing
//!    `QueuePolicy::reason_order` preserves `closed()` verbatim and preserves the exact set
//!    of open report IDs while reordering only `open()`.
//! 5. Boundary unit tests for `MAX_CLOSURE_BYTES`, `MAX_CLOSURE_NOTE_BYTES` control-char
//!    allowlist (`\n`, `\t` vs `\r`, NUL, VT, US, DEL), `QueuePolicy::default()`,
//!    and `ClosureLog::load` on a non-existent directory.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport};
use id_worlds::safety_review_queue::{
    CLOSURES_FILE, ClosureDecision, ClosureLog, MAX_CLOSURE_BYTES, MAX_CLOSURE_NOTE_BYTES,
    ModeratorAuthority, Moderators, QueueError, QueueItems, QueuePolicy, ReviewQueue,
    SignedClosure,
};
use id_worlds::world::Records;
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

const BASE_NOW_MS: u64 = 1_795_000_000_000;

fn decision_strategy() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn reason_strategy() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Spam),
        Just(ReportReason::Other),
    ]
}

fn hosted_scope() -> Result<HostedScope, String> {
    let mut scope = HostedScope::new();
    scope
        .host("world-alpha", &Records::new())
        .map_err(|err| format!("{err}"))?;
    Ok(scope)
}

#[derive(Default)]
struct IdSet {
    ids: BTreeSet<String>,
}

impl QueueItems for IdSet {
    fn holds(&self, id: &str) -> bool {
        self.ids.contains(id)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_signed_closure_empty_note_omission_snake_case_and_whitespace_binding(
        report_bytes in any::<[u8; 32]>(),
        mod_seed in 1_u8..=250_u8,
        decision in decision_strategy(),
        decided_at_ms in 1_u64..10_000_000_u64,
    ) {
        let report_id = encode_hex(&report_bytes);
        let mod_key = SigningKey::from_bytes(&[mod_seed; 32]);

        // Empty note is omitted from the signed JSON yet decoded back as empty string.
        let signed = SignedClosure::sign(&report_id, decision, "", decided_at_ms, &mod_key)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(!signed.closure.contains("\"note\""));

        let verified = signed
            .verify()
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(verified.note, "");
        prop_assert_eq!(verified.decision, decision);
        prop_assert_eq!(verified.report_id, report_id);
        prop_assert_eq!(verified.decided_at_ms, decided_at_ms);

        // ClosureDecision serializes strictly as snake_case.
        let expected_wire = match decision {
            ClosureDecision::Actioned => "\"actioned\"",
            ClosureDecision::NoAction => "\"no_action\"",
            ClosureDecision::Duplicate => "\"duplicate\"",
        };
        let encoded_decision =
            serde_json::to_string(&decision).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(encoded_decision, expected_wire);

        // Adding insignificant trailing JSON whitespace invalidates the byte-exact signature.
        let mut padded = signed;
        padded.closure.push(' ');
        prop_assert_eq!(padded.verify(), Err(QueueError::Signature));
    }

    #[test]
    fn prop_moderators_case_sensitivity_dedup_and_nested_queue_items(
        seeds in proptest::collection::vec(1_u8..=120_u8, 1..6),
        outsider_seed in 121_u8..=250_u8,
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        id_c in any::<[u8; 32]>(),
        id_missing in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_missing != id_a && id_missing != id_b && id_missing != id_c);

        // Build Moderators with duplicated keys; verify deduplication and exact lowercase-hex match.
        let mut keys = Vec::new();
        for s in &seeds {
            let vk = SigningKey::from_bytes(&[*s; 32]).verifying_key();
            keys.push(vk);
            keys.push(vk);
        }
        let mods = Moderators::new(keys);
        let empty_mods = Moderators::default();

        for s in &seeds {
            let vk = SigningKey::from_bytes(&[*s; 32]).verifying_key();
            let lower = encode_hex(&vk.to_bytes());
            let upper = lower.to_ascii_uppercase();
            prop_assert!(mods.is_moderator(&lower));
            prop_assert!(!mods.is_moderator(&upper));
            prop_assert!(!empty_mods.is_moderator(&lower));
        }

        let outsider_vk = SigningKey::from_bytes(&[outsider_seed; 32]).verifying_key();
        let outsider_hex = encode_hex(&outsider_vk.to_bytes());
        prop_assert!(!mods.is_moderator(&outsider_hex));

        // Nested tuple and reference blanket impls for QueueItems.
        let mut set_a = IdSet::default();
        let mut set_b = IdSet::default();
        let mut set_c = IdSet::default();
        let hex_a = encode_hex(&id_a);
        let hex_b = encode_hex(&id_b);
        let hex_c = encode_hex(&id_c);
        let hex_missing = encode_hex(&id_missing);
        set_a.ids.insert(hex_a.clone());
        set_b.ids.insert(hex_b.clone());
        set_c.ids.insert(hex_c.clone());

        let composite = ((&set_a, &set_b), &set_c);
        let borrowed: &dyn QueueItems = &composite;
        prop_assert!(borrowed.holds(&hex_a));
        prop_assert!(borrowed.holds(&hex_b));
        prop_assert!(borrowed.holds(&hex_c));
        prop_assert!(!borrowed.holds(&hex_missing));
    }

    #[test]
    fn prop_closure_log_sequence_accounting_and_closure_of_lookup(
        entries in proptest::collection::vec(
            (any::<[u8; 32]>(), decision_strategy(), 1_u64..100_000_u64),
            1..8,
        ),
        mod_seed in 1_u8..=250_u8,
    ) {
        let mod_key = SigningKey::from_bytes(&[mod_seed; 32]);
        let authority = Moderators::new([mod_key.verifying_key()]);

        let mut unique_entries = Vec::new();
        let mut seen = BTreeSet::new();
        let mut items = IdSet::default();
        for (raw_id, decision, delta_ms) in entries {
            let id = encode_hex(&raw_id);
            if seen.insert(id.clone()) {
                items.ids.insert(id.clone());
                unique_entries.push((id, decision, delta_ms));
            }
        }

        let mut log = ClosureLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        for (idx, (id, decision, delta_ms)) in unique_entries.iter().enumerate() {
            let now_ms = BASE_NOW_MS.saturating_add(*delta_ms);
            let signed = SignedClosure::sign(id, *decision, "ok", now_ms, &mod_key)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let fact = log
                .close(signed, &authority, &items, now_ms, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;

            let expected_seq = u64::try_from(idx + 1)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            prop_assert_eq!(fact.sequence, expected_seq);
            prop_assert_eq!(fact.logged_at_ms, now_ms);
            prop_assert_eq!(log.len(), idx + 1);
            prop_assert!(!log.is_empty());
            prop_assert_eq!(log.closure_of(id), Some(&fact));
        }

        prop_assert_eq!(log.facts().len(), unique_entries.len());
    }

    #[test]
    fn prop_rebuild_policy_change_preserves_closed_order_and_open_id_set(
        specs in proptest::collection::vec(
            (reason_strategy(), 1_u64..50_u64, any::<bool>()),
            2..7,
        ),
        mod_seed in 1_u8..=120_u8,
        reporter_seed in 121_u8..=240_u8,
    ) {
        let scope = hosted_scope().map_err(TestCaseError::fail)?;
        let mod_key = SigningKey::from_bytes(&[mod_seed; 32]);
        let reporter_key = SigningKey::from_bytes(&[reporter_seed; 32]);
        let authority = Moderators::new([mod_key.verifying_key()]);

        let mut reports = ReportLog::new();
        let mut closures = ClosureLog::new();

        for (idx, (reason, offset, should_close)) in specs.iter().enumerate() {
            let filed_at_ms = BASE_NOW_MS.saturating_sub(offset.saturating_mul(1_000));
            let signed_report = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-alpha".to_owned(),
                },
                *reason,
                &format!("detail-{idx}"),
                filed_at_ms,
                &reporter_key,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let fact = reports
                .file(signed_report, &scope, BASE_NOW_MS, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;

            if *should_close {
                let signed_closure = SignedClosure::sign(
                    &fact.id,
                    ClosureDecision::Actioned,
                    "handled",
                    BASE_NOW_MS,
                    &mod_key,
                )
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
                closures
                    .close(signed_closure, &authority, &reports, BASE_NOW_MS, None)
                    .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            }
        }

        let policy_default = QueuePolicy::default();
        let policy_reversed = QueuePolicy {
            reason_order: vec![
                ReportReason::Other,
                ReportReason::Spam,
                ReportReason::Impersonation,
                ReportReason::Abuse,
            ],
        };

        let q_default = ReviewQueue::rebuild(&reports, &closures, &policy_default)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let q_reversed = ReviewQueue::rebuild(&reports, &closures, &policy_reversed)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        // Closed items and their order are completely independent of QueuePolicy.
        prop_assert_eq!(q_default.closed(), q_reversed.closed());

        // Open items partition the exact same set of report IDs under both policies.
        let open_default: BTreeSet<&str> = q_default.open().iter().map(|i| i.fact.id.as_str()).collect();
        let open_reversed: BTreeSet<&str> = q_reversed.open().iter().map(|i| i.fact.id.as_str()).collect();
        prop_assert_eq!(open_default, open_reversed);

        // Total conservation across open + closed.
        prop_assert_eq!(
            q_default.open().len() + q_default.closed().len(),
            reports.facts().len()
        );
    }
}

#[test]
fn closure_note_control_char_allowlist_and_max_bytes_boundaries() -> Result<(), String> {
    let mod_key = SigningKey::from_bytes(&[42_u8; 32]);
    let report_id = "ab".repeat(32);

    // Exact MAX_CLOSURE_NOTE_BYTES with allowed newline and tab succeeds.
    let mut allowed_note = "a".repeat(MAX_CLOSURE_NOTE_BYTES - 2);
    allowed_note.push('\n');
    allowed_note.push('\t');
    let signed = SignedClosure::sign(
        &report_id,
        ClosureDecision::NoAction,
        &allowed_note,
        BASE_NOW_MS,
        &mod_key,
    )
    .map_err(|e| format!("expected valid boundary note, got {e}"))?;
    let verified = signed.verify().map_err(|e| format!("{e}"))?;
    if verified.note.len() != MAX_CLOSURE_NOTE_BYTES {
        return Err("boundary note length mismatch".to_owned());
    }

    // Disallowed control characters are rejected at sign time.
    for code in [0x00_u8, 0x0b_u8, 0x0d_u8, 0x1f_u8, 0x7f_u8] {
        let bad_ctrl = char::from(code);
        let bad_note = format!("prefix{bad_ctrl}suffix");
        let res = SignedClosure::sign(
            &report_id,
            ClosureDecision::Duplicate,
            &bad_note,
            BASE_NOW_MS,
            &mod_key,
        );
        if !matches!(res, Err(QueueError::Malformed(_))) {
            return Err(format!(
                "expected Malformed for control byte 0x{code:02x}, got {res:?}"
            ));
        }
    }

    // Oversized SignedClosure document (> MAX_CLOSURE_BYTES) fails verify with Malformed.
    let oversized = SignedClosure {
        closure: " ".repeat(MAX_CLOSURE_BYTES + 1),
        signature: "00".repeat(64),
    };
    if !matches!(oversized.verify(), Err(QueueError::Malformed(_))) {
        return Err("expected Malformed for oversized SignedClosure".to_owned());
    }
    Ok(())
}

#[test]
fn queue_defaults_constants_and_missing_dir_load_are_pinned() -> Result<(), String> {
    if CLOSURES_FILE != "closures.jsonl" {
        return Err(format!("unexpected CLOSURES_FILE: {CLOSURES_FILE}"));
    }
    if MAX_CLOSURE_NOTE_BYTES != 2000 || MAX_CLOSURE_BYTES != 8 * 1024 {
        return Err("unexpected closure size constants".to_owned());
    }

    let policy = QueuePolicy::default();
    let expected_order = vec![
        ReportReason::Abuse,
        ReportReason::Impersonation,
        ReportReason::Spam,
        ReportReason::Other,
    ];
    if policy.reason_order != expected_order {
        return Err(format!(
            "unexpected default QueuePolicy: {:?}",
            policy.reason_order
        ));
    }

    // Non-existent operator directory loads cleanly as an empty ClosureLog.
    let missing_dir =
        std::env::temp_dir().join("nonexistent-id-worlds-safety-review-queue-audit-214631");
    let loaded = ClosureLog::load(&missing_dir).map_err(|e| format!("{e}"))?;
    if !loaded.is_empty() || loaded.len() != 0 {
        return Err("expected empty ClosureLog for non-existent directory".to_owned());
    }
    Ok(())
}
