//! Property-based audit tests for `id_worlds::world::journal`
//! (Run 164903, Refs #20785).
//!
//! Exercises public, ungated APIs re-exported through `id_worlds::world`:
//! 1. Contiguous monotonic `JOURNAL_VERSION`..=`MAX_JOURNAL_VERSION` sequence
//!    (`1..=30`).
//! 2. `CoordinatorJournalEntry` JSON serde round-trips across all 6 variants
//!    plus `skip_serializing_if = "Option::is_none"` on
//!    `destination_jurisdiction`.
//! 3. `TrustBasis` / `TrustDecision` JSON round-trips and
//!    `deny_unknown_fields` rejection.
//! 4. `JournalSignedMove::to_record` refusal on malformed hex, wrong-length
//!    author keys, and invalid event ids, plus `deny_unknown_fields`.

use id_worlds::world::{
    CoordinatorJournalEntry, JOURNAL_VERSION, JOURNAL_VERSION_ADMISSION_LOCKS,
    JOURNAL_VERSION_APPEND_STAMP, JOURNAL_VERSION_BLOB, JOURNAL_VERSION_CHAT_REFUSAL,
    JOURNAL_VERSION_CHECKPOINT_PARTS, JOURNAL_VERSION_CONSTITUTION,
    JOURNAL_VERSION_EXECUTION_PROFILE, JOURNAL_VERSION_GOVERNANCE_GRANTS,
    JOURNAL_VERSION_HTTP_FETCH_CAPTURE, JOURNAL_VERSION_HTTP_FETCH_SOURCES,
    JOURNAL_VERSION_INSTALL_POLICY, JOURNAL_VERSION_JOIN_TIMES, JOURNAL_VERSION_KV,
    JOURNAL_VERSION_LEASE_POSITION, JOURNAL_VERSION_MEMBERSHIP, JOURNAL_VERSION_MIRROR_RECEIPT,
    JOURNAL_VERSION_NOTIFY, JOURNAL_VERSION_OPEN_PRESENCE, JOURNAL_VERSION_PORTALS,
    JOURNAL_VERSION_PRESENTATION_POLICY, JOURNAL_VERSION_PROGRAM_BUNDLE,
    JOURNAL_VERSION_PROGRAM_UPGRADE, JOURNAL_VERSION_REGION_HANDOFF,
    JOURNAL_VERSION_SAFETY_RECORDS, JOURNAL_VERSION_SCHEDULE_RECURRENCE,
    JOURNAL_VERSION_SIGNED_PLAY, JOURNAL_VERSION_TEMPLATE_ROLES, JOURNAL_VERSION_WORLD_BUDGET,
    JOURNAL_VERSION_WRITE_LEASE, JournalSignedMove, MAX_JOURNAL_VERSION, TrustBasis, TrustDecision,
};
use proptest::prelude::*;

fn boundary_u64() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn coord_entry_strategy() -> impl Strategy<Value = CoordinatorJournalEntry> {
    let tok = "[a-z0-9_-]{1,16}";
    let opt_j = prop::option::of("[a-z0-9-]{1,12}");
    prop_oneof![
        (
            tok,
            tok,
            tok,
            tok,
            opt_j,
            boundary_u64(),
            boundary_u64(),
            tok,
            tok,
            boundary_u64()
        )
            .prop_map(
                |(
                    handoff_id,
                    entity_ref,
                    source_region,
                    target_region,
                    destination_jurisdiction,
                    expected_owner_epoch,
                    region_map_epoch,
                    program_module_hash,
                    payload_schema,
                    requested_at,
                )| {
                    CoordinatorJournalEntry::HandoffStarted {
                        handoff_id,
                        entity_ref,
                        source_region,
                        target_region,
                        destination_jurisdiction,
                        expected_owner_epoch,
                        region_map_epoch,
                        program_module_hash,
                        payload_schema,
                        requested_at,
                    }
                },
            ),
        tok.prop_map(|handoff_id| CoordinatorJournalEntry::HandoffExportDispatched { handoff_id }),
        (tok, tok, boundary_u64()).prop_map(|(handoff_id, payload_digest, observed_at)| {
            CoordinatorJournalEntry::HandoffExportObserved {
                handoff_id,
                payload_digest,
                observed_at,
            }
        }),
        (tok, tok, boundary_u64()).prop_map(|(handoff_id, payload_digest, observed_at)| {
            CoordinatorJournalEntry::HandoffImportObserved {
                handoff_id,
                payload_digest,
                observed_at,
            }
        }),
        (
            tok,
            tok,
            tok,
            tok,
            tok,
            boundary_u64(),
            boundary_u64(),
            tok,
            tok
        )
            .prop_map(
                |(
                    handoff_id,
                    entity_ref,
                    source_region,
                    target_region,
                    payload_digest,
                    new_owner_epoch,
                    new_region_map_epoch,
                    program_module_hash,
                    payload_schema,
                )| {
                    CoordinatorJournalEntry::HandoffCompleted {
                        handoff_id,
                        entity_ref,
                        source_region,
                        target_region,
                        payload_digest,
                        new_owner_epoch,
                        new_region_map_epoch,
                        program_module_hash,
                        payload_schema,
                    }
                },
            ),
        (tok, tok, tok).prop_map(|(handoff_id, entity_ref, reason)| {
            CoordinatorJournalEntry::HandoffCancelled {
                handoff_id,
                entity_ref,
                reason,
            }
        }),
    ]
}

fn trust_basis_strategy() -> impl Strategy<Value = TrustBasis> {
    prop_oneof![
        Just(TrustBasis::SignatureVerified),
        Just(TrustBasis::NoTrustList),
        Just(TrustBasis::ServerCompiled),
    ]
}

#[test]
fn journal_version_constants_form_contiguous_monotonic_sequence() {
    const VERSIONS: [u32; 30] = [
        JOURNAL_VERSION,
        JOURNAL_VERSION_EXECUTION_PROFILE,
        JOURNAL_VERSION_REGION_HANDOFF,
        JOURNAL_VERSION_WORLD_BUDGET,
        JOURNAL_VERSION_OPEN_PRESENCE,
        JOURNAL_VERSION_CHECKPOINT_PARTS,
        JOURNAL_VERSION_WRITE_LEASE,
        JOURNAL_VERSION_SCHEDULE_RECURRENCE,
        JOURNAL_VERSION_SIGNED_PLAY,
        JOURNAL_VERSION_PORTALS,
        JOURNAL_VERSION_PROGRAM_BUNDLE,
        JOURNAL_VERSION_JOIN_TIMES,
        JOURNAL_VERSION_KV,
        JOURNAL_VERSION_BLOB,
        JOURNAL_VERSION_NOTIFY,
        JOURNAL_VERSION_LEASE_POSITION,
        JOURNAL_VERSION_PRESENTATION_POLICY,
        JOURNAL_VERSION_TEMPLATE_ROLES,
        JOURNAL_VERSION_APPEND_STAMP,
        JOURNAL_VERSION_MIRROR_RECEIPT,
        JOURNAL_VERSION_HTTP_FETCH_SOURCES,
        JOURNAL_VERSION_PROGRAM_UPGRADE,
        JOURNAL_VERSION_HTTP_FETCH_CAPTURE,
        JOURNAL_VERSION_CHAT_REFUSAL,
        JOURNAL_VERSION_SAFETY_RECORDS,
        JOURNAL_VERSION_INSTALL_POLICY,
        JOURNAL_VERSION_MEMBERSHIP,
        JOURNAL_VERSION_GOVERNANCE_GRANTS,
        JOURNAL_VERSION_ADMISSION_LOCKS,
        JOURNAL_VERSION_CONSTITUTION,
    ];

    for (idx, version) in VERSIONS.iter().enumerate() {
        let expected = (idx as u32) + 1;
        assert_eq!(*version, expected);
    }
    assert_eq!(MAX_JOURNAL_VERSION, JOURNAL_VERSION_CONSTITUTION);
    assert_eq!(MAX_JOURNAL_VERSION, 30);
}

proptest! {
    #[test]
    fn coordinator_journal_entry_serde_round_trips(entry in coord_entry_strategy()) {
        let Ok(json) = serde_json::to_string(&entry) else {
            return Err(TestCaseError::fail("serialize CoordinatorJournalEntry failed"));
        };
        if matches!(
            &entry,
            CoordinatorJournalEntry::HandoffStarted {
                destination_jurisdiction: None,
                ..
            }
        ) {
            prop_assert!(!json.contains("destination_jurisdiction"));
        }
        let Ok(decoded) = serde_json::from_str::<CoordinatorJournalEntry>(&json) else {
            return Err(TestCaseError::fail("deserialize CoordinatorJournalEntry failed"));
        };
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn trust_decision_round_trips_and_denies_unknown_fields(
        basis in trust_basis_strategy(),
        publisher in prop::option::of("[0-9a-f]{1,64}"),
    ) {
        let decision = TrustDecision { basis, publisher };
        let Ok(json) = serde_json::to_string(&decision) else {
            return Err(TestCaseError::fail("serialize TrustDecision failed"));
        };
        let Ok(decoded) = serde_json::from_str::<TrustDecision>(&json) else {
            return Err(TestCaseError::fail("deserialize TrustDecision failed"));
        };
        prop_assert_eq!(decoded, decision);

        let Ok(mut obj) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("parse TrustDecision value failed"));
        };
        if let Some(map) = obj.as_object_mut() {
            map.insert("extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<TrustDecision>(obj).is_err());
    }

    #[test]
    fn journal_signed_move_refuses_bad_author_or_event_id(
        world_sequence in boundary_u64(),
        participant_id in boundary_u64(),
        short_hex in "[0-9a-f]{0,62}",
        author_seq in any::<u32>(),
        bad_event_id in "[g-z!@#]{1,16}",
    ) {
        let mv = JournalSignedMove {
            world_sequence,
            participant_id,
            author: short_hex,
            author_seq,
            event_id: bad_event_id,
            bytes: "00".to_owned(),
        };
        prop_assert!(mv.to_record().is_err());

        let Ok(mut obj) = serde_json::to_value(&mv) else {
            return Err(TestCaseError::fail("to_value JournalSignedMove failed"));
        };
        if let Some(map) = obj.as_object_mut() {
            map.insert("unexpected".to_owned(), serde_json::Value::Null);
        }
        prop_assert!(serde_json::from_value::<JournalSignedMove>(obj).is_err());
    }
}
