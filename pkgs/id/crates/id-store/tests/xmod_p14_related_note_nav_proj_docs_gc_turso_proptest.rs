//! Phase 14 cross-module property-based integration tests for `related_links`,
//! `note_navigation`, `note_projections`, `documents`, `gc`, and `turso`
//! (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::documents::{DocumentError, DocumentRef};
use id_store::gc::{
    CandidateState, KeepReason, MANIFEST_SCHEMA, MemoryObjectStore, ObjectStore, StoreFault,
};
use id_store::note_projections::{CalendarDate, DateError};
use id_store::reference_generation::PhysicalKey;
use id_store::related_links::{LINKS_VIEW_KEY, is_valid_relation};
use id_store::turso::TursoError;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CalendarDate::check` must match Gregorian leap-year rules and
    /// `related_links::is_valid_relation` must accept lowercase slugs and
    /// reject empty/uppercase strings.
    #[test]
    fn prop_calendar_date_and_related_links_validation(
        year in 1u16..=4000u16,
        month in 0u8..=20u8,
        day in 0u8..=35u8,
        rel in "[a-z][a-z0-9_-]{0,20}",
    ) {
        prop_assert_eq!(LINKS_VIEW_KEY, "related_links");
        prop_assert!(is_valid_relation(&rel));
        prop_assert!(!is_valid_relation(""));
        prop_assert!(!is_valid_relation(&rel.to_ascii_uppercase()));

        let date = CalendarDate { year, month, day };
        let res = date.check();
        if !(1..=12).contains(&month) {
            prop_assert_eq!(res, Err(DateError::Month(month)));
        } else {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let max_day = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 => if leap { 29 } else { 28 },
                _ => unreachable!(),
            };
            if day == 0 || day > max_day {
                prop_assert_eq!(res, Err(DateError::Day(day, year, month)));
            } else {
                prop_assert!(res.is_ok());
            }
        }
    }

    /// `DocumentRef::for_bytes` must verify matching bytes and reject single-byte
    /// mutations with `DocumentError::Hash`.
    #[test]
    fn prop_documents_verify_and_tamper_detection(
        media_type in "[a-z0-9/+.-]{1,64}",
        bytes in prop::collection::vec(any::<u8>(), 1..=512),
        pos in any::<usize>(),
        delta in 1u8..=255u8,
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &bytes).unwrap();
        prop_assert!(doc.check().is_ok());
        prop_assert!(doc.verify_content(&bytes).is_ok());

        let mut tampered = bytes;
        let idx = pos % tampered.len();
        tampered[idx] = tampered[idx].wrapping_add(delta);
        prop_assert_eq!(doc.verify_content(&tampered), Err(DocumentError::Hash));
    }

    /// `MemoryObjectStore` must track stored bytes accurately across put,
    /// injected delete faults, and successful deletion, and `TursoError`
    /// display strings must preserve detail text.
    #[test]
    fn prop_gc_memory_object_store_and_turso_error_display(
        content_id in any::<[u8; 32]>(),
        generation in any::<u64>(),
        size in 1u64..100_000u64,
        detail in "[ -~]{1,48}",
    ) {
        prop_assert!(!MANIFEST_SCHEMA.is_empty());
        prop_assert!(!CandidateState::Pending.is_terminal());
        prop_assert!(CandidateState::Kept(KeepReason::Referenced).is_terminal());

        let key = PhysicalKey { content_id, generation };
        prop_assert!(CandidateState::Reclaimed(key).is_terminal());

        let mut store = MemoryObjectStore::new();
        store.put(key, size);
        prop_assert!(store.contains(&key));
        prop_assert_eq!(store.stored_bytes(), size);

        store.fail_next_deletes(1);
        prop_assert!(matches!(store.delete(&key), Err(StoreFault::Unavailable)));
        prop_assert!(store.contains(&key));
        prop_assert_eq!(store.stored_bytes(), size);

        store.delete(&key).unwrap();
        prop_assert!(!store.contains(&key));
        prop_assert_eq!(store.stored_bytes(), 0);

        let err = TursoError::Transport(detail.clone());
        prop_assert!(err.to_string().contains(&detail));
    }
}
