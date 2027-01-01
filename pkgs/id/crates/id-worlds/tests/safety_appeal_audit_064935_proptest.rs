//! Additive property-based and boundary audit tests for
//! `id_worlds::safety_appeal` (`Run 20261230-064935`, `Refs #20785`).
//!
//! Focuses on contracts not pinned by earlier suites:
//! - Ordering of checks in `AppealLog::file`: `FromTheFuture` precedes
//!   idempotent re-filing, while idempotent re-filing precedes `UnknownAction`,
//!   `NoStanding`, and `AlreadyOpen`.
//! - Single-open-appeal-per-appellant-per-action enforcement: concurrent
//!   different appellants succeed, a second open appeal by the same appellant
//!   fails with `AlreadyOpen`, and marking the prior appeal decided via
//!   `QueueDecided` unlocks a new appeal.
//! - Exact detail character/length rules (`\n` and `\t` permitted up to
//!   `MAX_APPEAL_DETAIL_BYTES`; `\r`, `\0`, ESC, DEL, and `MAX + 1` rejected).
//! - `AppealFact::appeal()` checks `id` mismatch (`Malformed`) before
//!   cryptographic signature verification.
//! - Exact `MAX_FUTURE_SKEW_MS` and `u64::MAX` saturation boundaries, plus
//!   duplicate-JSON-key and `MAX_APPEAL_BYTES + 1` rejection in `verify()`.
//!
//! ABI.md drift audit (Run 20270101-072435, base 20e737cd579b):
//! Pure Rust `id-worlds` property-based and boundary audit test suite for
//! `id_worlds::safety_appeal`; no `extern "C"`, `#[no_mangle]`, or Roc
//! host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    APPEAL_DOMAIN, APPEALS_FILE, AppealError, AppealFact, AppealLog, AppealStanding,
    MAX_APPEAL_BYTES, MAX_APPEAL_DETAIL_BYTES, QueueDecided, SignedAppeal,
};
use id_worlds::safety_report::MAX_FUTURE_SKEW_MS;
use id_worlds::safety_review_queue::{ClosureLog, QueueItems};
use id_worlds::safety_transparency::{
    ReadAuthority, TransparencyEntry, TransparencyView, ViewLimits, ViewRequest, replay,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct AllowAllRead;

impl ReadAuthority for AllowAllRead {
    fn may_read(&self, _reader: &str) -> bool {
        true
    }
}

struct StaticStanding(bool);

impl AppealStanding for StaticStanding {
    fn may_appeal(&self, _appellant: &str, _entry: &TransparencyEntry) -> bool {
        self.0
    }
}

struct DecidedSet(BTreeSet<String>);

impl QueueDecided for DecidedSet {
    fn decided(&self, id: &str) -> bool {
        self.0.contains(id)
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn to_lower_hex(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn flip_first_hex_char(hex: &str) -> String {
    let mut chars = hex.chars();
    let first = chars.next().unwrap_or('0');
    let flipped = if first == '0' { '1' } else { '0' };
    let mut out = String::with_capacity(hex.len());
    out.push(flipped);
    out.extend(chars);
    out
}

fn build_view(world_id: &str, include_revocation: bool) -> Result<TransparencyView, String> {
    let mut bytes = Vec::new();
    let header = JournalEntry::Created {
        world_id: String::from(world_id),
        version: MAX_JOURNAL_VERSION,
    };
    bytes.extend_from_slice(&serde_json::to_vec(&header).map_err(|e| e.to_string())?);
    bytes.push(b'\n');
    if include_revocation {
        let rev = JournalEntry::Revoked {
            participant_id: 42,
            by: None,
            revoked_at: Some(1_700_000_000_000),
        };
        bytes.extend_from_slice(&serde_json::to_vec(&rev).map_err(|e| e.to_string())?);
        bytes.push(b'\n');
    }
    let closures = ClosureLog::new();
    let request = ViewRequest {
        world_id,
        reader: "owner",
        limits: ViewLimits::default(),
    };
    replay(bytes.as_slice(), &closures, &request, &AllowAllRead).map_err(|e| e.to_string())
}

proptest! {
    #[test]
    fn prop_idempotent_refiling_precedes_view_and_standing_while_future_skew_still_blocks(
        seed in 1_u8..=255,
        now_ms in 10_000_000_u64..1_000_000_000_000,
        later_delta in 0_u64..100_000,
        detail in "[a-zA-Z0-9 _.,-]{1,64}",
    ) {
        let view_with_action = build_view("w-idem", true).map_err(TestCaseError::fail)?;
        let empty_view = build_view("w-idem", false).map_err(TestCaseError::fail)?;
        let Some(entry) = view_with_action.world_actions.entries.first() else {
            return Err(TestCaseError::fail("expected one revocation entry"));
        };
        let contested = entry.action_hash().to_owned();

        let signed = SignedAppeal::sign(&contested, &detail, now_ms, &key(seed))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decided = DecidedSet(BTreeSet::new());
        let mut log = AppealLog::new();

        let first = log
            .file(
                signed.clone(),
                &view_with_action,
                &StaticStanding(true),
                &decided,
                now_ms,
                None,
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(first.sequence, 1);
        prop_assert_eq!(first.received_at_ms, now_ms);
        prop_assert!(log.holds(&first.id));
        prop_assert_eq!(log.len(), 1);

        // Re-filing the exact same signed appeal succeeds even against an empty view
        // and denying standing, returning the original fact unchanged.
        let refilled = log
            .file(
                signed.clone(),
                &empty_view,
                &StaticStanding(false),
                &decided,
                now_ms.saturating_add(later_delta),
                None,
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&refilled, &first);
        prop_assert_eq!(log.len(), 1);

        // However, FromTheFuture is checked before the idempotency short-circuit.
        let too_early_now = now_ms.saturating_sub(MAX_FUTURE_SKEW_MS.saturating_add(1));
        prop_assert_eq!(
            log.file(
                signed,
                &view_with_action,
                &StaticStanding(true),
                &decided,
                too_early_now,
                None,
            ),
            Err(AppealError::FromTheFuture {
                filed_at_ms: now_ms,
                now_ms: too_early_now,
            })
        );
    }

    #[test]
    fn prop_single_open_per_appellant_unlocks_when_decided_and_allows_distinct_appellants(
        seed_a in 1_u8..=250,
        seed_offset in 1_u8..=4,
        now_ms in 1_000_000_u64..1_000_000_000_000,
        detail_1 in "[a-z]{1,24}",
        mut detail_2 in "[a-z]{1,24}",
    ) {
        let seed_b = seed_a.wrapping_add(seed_offset);
        prop_assume!(seed_b != seed_a);
        if detail_2 == detail_1 {
            detail_2.push('z');
        }

        let view = build_view("w-open", true).map_err(TestCaseError::fail)?;
        let Some(entry) = view.world_actions.entries.first() else {
            return Err(TestCaseError::fail("expected one revocation entry"));
        };
        let contested = entry.action_hash().to_owned();

        let appeal_a1 = SignedAppeal::sign(&contested, &detail_1, now_ms, &key(seed_a))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let appeal_a2 = SignedAppeal::sign(&contested, &detail_2, now_ms, &key(seed_a))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let appeal_b1 = SignedAppeal::sign(&contested, &detail_1, now_ms, &key(seed_b))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut decided = DecidedSet(BTreeSet::new());
        let mut log = AppealLog::new();

        let fact_a1 = log
            .file(appeal_a1, &view, &StaticStanding(true), &decided, now_ms, None)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(fact_a1.sequence, 1);

        // Same appellant cannot open a second distinct appeal while the first is undecided.
        prop_assert_eq!(
            log.file(
                appeal_a2.clone(),
                &view,
                &StaticStanding(true),
                &decided,
                now_ms,
                None,
            ),
            Err(AppealError::AlreadyOpen(contested.clone()))
        );
        prop_assert_eq!(log.len(), 1);

        // A different appellant with standing can concurrently appeal the same action.
        let fact_b1 = log
            .file(appeal_b1, &view, &StaticStanding(true), &decided, now_ms, None)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(fact_b1.sequence, 2);
        prop_assert_eq!(log.len(), 2);

        // Once fact_a1 is decided, appellant A may file a new appeal on the same action.
        decided.0.insert(fact_a1.id);
        let fact_a2 = log
            .file(appeal_a2, &view, &StaticStanding(true), &decided, now_ms, None)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(fact_a2.sequence, 3);
        prop_assert_eq!(log.len(), 3);
    }

    #[test]
    fn prop_detail_allows_newlines_and_tabs_and_rejects_disallowed_controls_or_oversize(
        hash_bytes in any::<[u8; 32]>(),
        seed in 1_u8..=255,
        filed_at_ms in 0_u64..10_000_000,
        prefix in "[a-z0-9 ]{0,32}",
        suffix in "[a-z0-9 ]{0,32}",
        bad_ctrl in prop_oneof![Just('\r'), Just('\0'), Just('\x07'), Just('\x1b'), Just('\x7f')],
    ) {
        let action_hash = to_lower_hex(&hash_bytes);
        let appellant = key(seed);

        let valid_detail = format!("{prefix}\n\t{suffix}");
        let signed = SignedAppeal::sign(&action_hash, &valid_detail, filed_at_ms, &appellant)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let verified = signed
            .verify()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(verified.action_hash, action_hash.clone());
        prop_assert_eq!(verified.detail, valid_detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let bad_detail = format!("{prefix}{bad_ctrl}{suffix}");
        prop_assert!(matches!(
            SignedAppeal::sign(&action_hash, &bad_detail, filed_at_ms, &appellant),
            Err(AppealError::Malformed(_))
        ));

        let exact_max = "a".repeat(MAX_APPEAL_DETAIL_BYTES);
        prop_assert!(SignedAppeal::sign(&action_hash, &exact_max, filed_at_ms, &appellant).is_ok());

        let over_max = "a".repeat(MAX_APPEAL_DETAIL_BYTES.saturating_add(1));
        prop_assert!(matches!(
            SignedAppeal::sign(&action_hash, &over_max, filed_at_ms, &appellant),
            Err(AppealError::Malformed(_))
        ));
    }

    #[test]
    fn prop_fact_id_mismatch_reports_malformed_before_signature_check(
        hash_bytes in any::<[u8; 32]>(),
        seed in 1_u8..=255,
        filed_at_ms in 0_u64..10_000_000,
        also_corrupt_sig in any::<bool>(),
    ) {
        let action_hash = to_lower_hex(&hash_bytes);
        let mut signed = SignedAppeal::sign(&action_hash, "detail", filed_at_ms, &key(seed))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let wrong_id = flip_first_hex_char(&signed.id());
        if also_corrupt_sig {
            signed.signature = flip_first_hex_char(&signed.signature);
        }
        let fact = AppealFact {
            sequence: 1,
            id: wrong_id,
            received_at_ms: filed_at_ms,
            signed,
        };
        prop_assert!(matches!(fact.appeal(), Err(AppealError::Malformed(_))));
    }
}

#[test]
fn exact_future_skew_boundary_and_u64_max_saturation_in_file() -> Result<(), String> {
    let view = build_view("w-skew", true)?;
    let contested = view
        .world_actions
        .entries
        .first()
        .ok_or_else(|| String::from("missing revocation entry"))?
        .action_hash()
        .to_owned();
    let decided = DecidedSet(BTreeSet::new());
    let now_ms = 5_000_000_u64;

    // Exactly MAX_FUTURE_SKEW_MS + 1 in the future is rejected without mutating log.
    let too_far = now_ms.saturating_add(MAX_FUTURE_SKEW_MS).saturating_add(1);
    let future_appeal =
        SignedAppeal::sign(&contested, "too far", too_far, &key(11)).map_err(|e| e.to_string())?;
    let mut log = AppealLog::new();
    assert_eq!(
        log.file(
            future_appeal,
            &view,
            &StaticStanding(true),
            &decided,
            now_ms,
            None,
        ),
        Err(AppealError::FromTheFuture {
            filed_at_ms: too_far,
            now_ms,
        })
    );
    assert!(log.is_empty());

    // Exactly MAX_FUTURE_SKEW_MS in the future is accepted.
    let exact_edge = now_ms.saturating_add(MAX_FUTURE_SKEW_MS);
    let edge_appeal = SignedAppeal::sign(&contested, "at edge", exact_edge, &key(11))
        .map_err(|e| e.to_string())?;
    let fact = log
        .file(
            edge_appeal,
            &view,
            &StaticStanding(true),
            &decided,
            now_ms,
            None,
        )
        .map_err(|e| e.to_string())?;
    assert_eq!(fact.sequence, 1);

    // u64::MAX saturates cleanly without arithmetic overflow.
    let max_appeal =
        SignedAppeal::sign(&contested, "at max", u64::MAX, &key(12)).map_err(|e| e.to_string())?;
    let max_fact = log
        .file(
            max_appeal,
            &view,
            &StaticStanding(true),
            &decided,
            u64::MAX,
            None,
        )
        .map_err(|e| e.to_string())?;
    assert_eq!(max_fact.sequence, 2);
    Ok(())
}

#[test]
fn duplicate_json_keys_and_oversized_signed_appeal_rejected_by_verify() {
    assert!(!APPEAL_DOMAIN.is_empty());
    assert_eq!(APPEALS_FILE, "appeals.jsonl");
    assert!(MAX_APPEAL_DETAIL_BYTES < MAX_APPEAL_BYTES);

    let duplicate_key_json = concat!(
        r#"{"appellant":"0000000000000000000000000000000000000000000000000000000000000000","#,
        r#""action_hash":"1111111111111111111111111111111111111111111111111111111111111111","#,
        r#""detail":"first","detail":"second","filed_at_ms":1}"#
    );
    let dup_signed = SignedAppeal {
        appeal: String::from(duplicate_key_json),
        signature: "00".repeat(64),
    };
    assert!(matches!(
        dup_signed.verify(),
        Err(AppealError::Malformed(_))
    ));

    let oversized = SignedAppeal {
        appeal: " ".repeat(MAX_APPEAL_BYTES.saturating_add(1)),
        signature: "00".repeat(64),
    };
    assert!(matches!(oversized.verify(), Err(AppealError::Malformed(_))));
}
