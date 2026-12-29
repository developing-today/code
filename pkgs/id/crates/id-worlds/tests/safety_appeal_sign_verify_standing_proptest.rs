//! Property-based integration tests for `id_worlds::safety_appeal`
//! covering signature round-trip, tamper rejection, input bounds,
//! clock-skew checks, standing enforcement, idempotent re-filing,
//! and duplicate open-appeal refusal.

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    AppealError, AppealLog, AppealStanding, MAX_APPEAL_DETAIL_BYTES, QueueDecided, SignedAppeal,
};
use id_worlds::safety_report::MAX_FUTURE_SKEW_MS;
use id_worlds::safety_review_queue::QueueItems;
use id_worlds::safety_transparency::{
    TRANSPARENCY_SCHEMA_VERSION, TransparencyAction, TransparencyEntry, TransparencyView,
    ViewSection, WorldActor,
};
use proptest::prelude::*;

struct FixedStanding {
    allowed: bool,
}

impl AppealStanding for FixedStanding {
    fn may_appeal(&self, _appellant: &str, _entry: &TransparencyEntry) -> bool {
        self.allowed
    }
}

struct FixedDecided {
    decided: bool,
}

impl QueueDecided for FixedDecided {
    fn decided(&self, _id: &str) -> bool {
        self.decided
    }
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(b"0123456789abcdef".to_vec()), 64)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

fn detail_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,:-]{1,120}"
}

fn view_with_action_hash(action_hash: String) -> TransparencyView {
    let entry = TransparencyEntry {
        action: TransparencyAction::ParticipantRevoked {
            journal_line: 1,
            participant_id: 7,
            by: WorldActor::Admin,
            at_ms: Some(1_000),
        },
        action_hash,
    };
    TransparencyView {
        schema_version: TRANSPARENCY_SCHEMA_VERSION,
        world_id: "world-proptest".to_string(),
        world_actions: ViewSection {
            total: 1,
            entries: vec![entry],
            truncated: false,
        },
        report_closures: ViewSection::default(),
        appeal_decisions: ViewSection::default(),
        journal_torn_tail: false,
    }
}

proptest! {
    #[test]
    fn prop_signed_appeal_roundtrips_and_id_is_stable_64_hex(
        seed in prop::array::uniform32(any::<u8>()),
        action_hash in hex64_strategy(),
        detail in detail_strategy(),
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let signed_res = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key);
        prop_assert!(signed_res.is_ok());
        if let Ok(signed) = signed_res {
            let id_first = signed.id();
            let id_second = signed.id();
            prop_assert_eq!(&id_first, &id_second);
            prop_assert_eq!(id_first.len(), 64);
            prop_assert!(id_first.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

            let verified_res = signed.verify();
            prop_assert!(verified_res.is_ok());
            if let Ok(appeal) = verified_res {
                prop_assert_eq!(appeal.action_hash, action_hash);
                prop_assert_eq!(appeal.detail, detail);
                prop_assert_eq!(appeal.filed_at_ms, filed_at_ms);
                prop_assert_eq!(appeal.appellant.len(), 64);
            }
        }
    }

    #[test]
    fn prop_swapped_signature_from_other_key_fails_verify(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_b in prop::array::uniform32(any::<u8>()),
        action_hash in hex64_strategy(),
        detail in detail_strategy(),
        filed_at_ms in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let signed_a = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key_a);
        let signed_b = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key_b);
        prop_assert!(signed_a.is_ok());
        prop_assert!(signed_b.is_ok());
        if let (Ok(a), Ok(b)) = (signed_a, signed_b) {
            let tampered = SignedAppeal {
                appeal: a.appeal,
                signature: b.signature,
            };
            prop_assert_eq!(tampered.verify(), Err(AppealError::Signature));
        }
    }

    #[test]
    fn prop_overlong_detail_or_short_hash_rejected_at_sign(
        seed in prop::array::uniform32(any::<u8>()),
        action_hash in hex64_strategy(),
        extra_len in 1usize..=64usize,
        short_len in 0usize..64usize,
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let overlong = "a".repeat(MAX_APPEAL_DETAIL_BYTES.saturating_add(extra_len));
        let overlong_res = SignedAppeal::sign(&action_hash, &overlong, filed_at_ms, &key);
        prop_assert!(matches!(overlong_res, Err(AppealError::Malformed(_))));

        let short_hash = &action_hash[..short_len];
        let short_res = SignedAppeal::sign(short_hash, "valid detail", filed_at_ms, &key);
        prop_assert!(matches!(short_res, Err(AppealError::Malformed(_))));
    }

    #[test]
    fn prop_appeal_log_enforces_skew_unknown_standing_idempotency_and_already_open(
        seed in prop::array::uniform32(any::<u8>()),
        action_hash in hex64_strategy(),
        other_hash in hex64_strategy(),
        detail_a in detail_strategy(),
        detail_b in detail_strategy(),
        now_ms in 10_000u64..1_000_000_000u64,
        future_extra in 1u64..60_000u64,
    ) {
        prop_assume!(action_hash != other_hash);
        prop_assume!(detail_a != detail_b);
        let key = SigningKey::from_bytes(&seed);
        let view = view_with_action_hash(action_hash.clone());
        let allow_standing = FixedStanding { allowed: true };
        let deny_standing = FixedStanding { allowed: false };
        let undecided = FixedDecided { decided: false };
        let decided = FixedDecided { decided: true };
        let mut log = AppealLog::new();

        // 1. Future skew rejected without mutating log.
        let future_ts = now_ms
            .saturating_add(MAX_FUTURE_SKEW_MS)
            .saturating_add(future_extra);
        let future_signed = SignedAppeal::sign(&action_hash, &detail_a, future_ts, &key);
        prop_assert!(future_signed.is_ok());
        if let Ok(signed) = future_signed {
            let res = log.file(signed, &view, &allow_standing, &undecided, now_ms, None);
            prop_assert_eq!(
                res,
                Err(AppealError::FromTheFuture {
                    filed_at_ms: future_ts,
                    now_ms,
                })
            );
            prop_assert!(log.is_empty());
        }

        // 2. Unknown action hash rejected without mutating log.
        let unknown_signed = SignedAppeal::sign(&other_hash, &detail_a, now_ms, &key);
        prop_assert!(unknown_signed.is_ok());
        if let Ok(signed) = unknown_signed {
            let res = log.file(signed, &view, &allow_standing, &undecided, now_ms, None);
            prop_assert_eq!(res, Err(AppealError::UnknownAction(other_hash)));
            prop_assert!(log.is_empty());
        }

        // 3. NoStanding rejected without mutating log.
        let valid_signed_res = SignedAppeal::sign(&action_hash, &detail_a, now_ms, &key);
        prop_assert!(valid_signed_res.is_ok());
        if let Ok(valid_signed) = valid_signed_res {
            let no_stand = log.file(
                valid_signed.clone(),
                &view,
                &deny_standing,
                &undecided,
                now_ms,
                None,
            );
            prop_assert!(matches!(no_stand, Err(AppealError::NoStanding(_))));
            prop_assert!(log.is_empty());

            // 4. Valid filing succeeds with sequence 1 and is indexed.
            let filed_res = log.file(
                valid_signed.clone(),
                &view,
                &allow_standing,
                &undecided,
                now_ms,
                None,
            );
            prop_assert!(filed_res.is_ok());
            if let Ok(fact) = filed_res {
                prop_assert_eq!(fact.sequence, 1);
                prop_assert_eq!(log.len(), 1);
                prop_assert!(log.holds(&fact.id));
                prop_assert_eq!(log.get(&fact.id), Some(&fact));
                prop_assert!(fact.appeal().is_ok());

                // 5. Re-filing exact same SignedAppeal is idempotent.
                let replay_res =
                    log.file(valid_signed, &view, &allow_standing, &undecided, now_ms, None);
                prop_assert_eq!(replay_res, Ok(fact));
                prop_assert_eq!(log.len(), 1);
            }
        }

        // 6. Distinct appeal on same action while undecided fails AlreadyOpen.
        let second_signed_res = SignedAppeal::sign(&action_hash, &detail_b, now_ms, &key);
        prop_assert!(second_signed_res.is_ok());
        if let Ok(second_signed) = second_signed_res {
            let open_err = log.file(
                second_signed.clone(),
                &view,
                &allow_standing,
                &undecided,
                now_ms,
                None,
            );
            prop_assert_eq!(open_err, Err(AppealError::AlreadyOpen(action_hash)));
            prop_assert_eq!(log.len(), 1);

            // 7. Once prior appeal is decided, filing succeeds with sequence 2.
            let after_decided =
                log.file(second_signed, &view, &allow_standing, &decided, now_ms, None);
            prop_assert!(after_decided.is_ok());
            if let Ok(fact2) = after_decided {
                prop_assert_eq!(fact2.sequence, 2);
                prop_assert_eq!(log.len(), 2);
            }
        }
    }
}
