#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::gc::{
    CandidateState, KeepReason, MANIFEST_SCHEMA, MemoryObjectStore, ObjectStore, StoreFault,
};
use id_store::reference_generation::PhysicalKey;

#[test]
fn gc_candidate_terminal_states_and_memory_store_faults() {
    assert!(!MANIFEST_SCHEMA.is_empty());
    assert!(!CandidateState::Pending.is_terminal());
    assert!(CandidateState::Kept(KeepReason::Referenced).is_terminal());
    let key = PhysicalKey { content_id: [1u8; 32], generation: 0 };
    assert!(CandidateState::Reclaimed(key).is_terminal());

    let mut store = MemoryObjectStore::new();
    store.put(key, 5);
    assert!(store.contains(&key));
    assert_eq!(store.stored_bytes(), 5);

    store.fail_next_deletes(1);
    assert!(matches!(
        store.delete(&key),
        Err(StoreFault::Unavailable)
    ));
    assert!(store.contains(&key));

    store.delete(&key).unwrap();
    assert!(!store.contains(&key));
    assert_eq!(store.stored_bytes(), 0);
    assert!(store.deletes_issued().len() >= 1);
}
