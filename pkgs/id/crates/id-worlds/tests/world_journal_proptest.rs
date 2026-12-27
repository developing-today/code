#![allow(missing_docs)]

use id_worlds::world::{
    JOURNAL_VERSION, JOURNAL_VERSION_EXECUTION_PROFILE, JOURNAL_VERSION_REGION_HANDOFF,
    JOURNAL_VERSION_SAFETY_RECORDS, JOURNAL_VERSION_WORLD_BUDGET, JournalAckMode,
    JournalAdminHistory, JournalEntry, MAX_JOURNAL_VERSION, TrustBasis, TrustDecision,
    journal_version_required_by,
};
use proptest::prelude::*;

fn trust_basis_strategy() -> impl Strategy<Value = TrustBasis> {
    prop_oneof![
        Just(TrustBasis::SignatureVerified),
        Just(TrustBasis::NoTrustList),
        Just(TrustBasis::ServerCompiled),
    ]
}

proptest! {
    #[test]
    fn trust_decision_json_roundtrip_and_rejects_unknown_fields(
        basis in trust_basis_strategy(),
        publisher in prop::option::of("[0-9a-f]{64}"),
    ) {
        let decision = TrustDecision { basis, publisher };
        let encoded = serde_json::to_string(&decision);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<TrustDecision, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(decision));

            // deny_unknown_fields must reject unexpected keys.
            if let Some(prefix) = json.strip_suffix('}') {
                let mut with_extra = prefix.to_owned();
                with_extra.push_str(",\"unexpected_field\":1");
                with_extra.push('}');
                let bad: Result<TrustDecision, _> = serde_json::from_str(&with_extra);
                prop_assert!(bad.is_err());
            }
        }
    }

    #[test]
    fn journal_ack_mode_default_is_sync_and_distinct_from_batched(
        _dummy in 0u8..2u8,
    ) {
        prop_assert_eq!(JournalAckMode::default(), JournalAckMode::Sync);
        prop_assert_ne!(JournalAckMode::Sync, JournalAckMode::Batched);
    }

    #[test]
    fn journal_admin_history_preserves_completeness_flag(complete in any::<bool>()) {
        let history = JournalAdminHistory::new(Vec::new(), complete);
        prop_assert_eq!(history.is_complete(), complete);
        prop_assert!(history.events().is_empty());
        prop_assert!(history.into_events().is_empty());
    }

    #[test]
    fn journal_version_constants_are_strictly_ordered_within_max(
        _dummy in 0u8..2u8,
    ) {
        prop_assert!(JOURNAL_VERSION < JOURNAL_VERSION_EXECUTION_PROFILE);
        prop_assert!(JOURNAL_VERSION_EXECUTION_PROFILE < JOURNAL_VERSION_REGION_HANDOFF);
        prop_assert!(JOURNAL_VERSION_REGION_HANDOFF < JOURNAL_VERSION_WORLD_BUDGET);
        prop_assert!(JOURNAL_VERSION_WORLD_BUDGET <= MAX_JOURNAL_VERSION);
        prop_assert!(JOURNAL_VERSION_SAFETY_RECORDS <= MAX_JOURNAL_VERSION);
    }

    #[test]
    fn block_recorded_entry_requires_safety_records_version_and_roundtrips(
        kind in "[a-z_]{1,16}",
        value in prop::collection::vec(any::<u8>(), 0..32),
        blocked in any::<bool>(),
        at_ms in any::<u64>(),
    ) {
        let entry = JournalEntry::block_recorded(&kind, &value, blocked, at_ms);
        let req = journal_version_required_by(&entry);
        prop_assert!(req >= JOURNAL_VERSION_SAFETY_RECORDS);
        prop_assert!(req <= MAX_JOURNAL_VERSION);

        let encoded = serde_json::to_string(&entry);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<JournalEntry, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(entry));
        }
    }
}
