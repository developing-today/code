#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::gc::{
    CandidateState, KeepReason, MANIFEST_SCHEMA, MemoryObjectStore, ObjectStore, StoreFault,
};

#[test]
fn gc_candidate_terminal_states_and_memory_store_faults() {
    assert!(MANIFEST_SCHEMA >= 1);
    assert!(!CandidateState::Pending.is_terminal());
    assert!(CandidateState::Kept(KeepReason::Referenced).is_terminal());
    assert!(CandidateState::Reclaimed("obj/1".to_owned()).is_terminal());

    let mut store = MemoryObjectStore::new();
    store.put("obj/a", b"hello".to_vec());
    assert!(store.contains("obj/a"));
    assert_eq!(store.stored_bytes(), 5);

    store.fail_next_deletes(1);
    assert!(matches!(
        store.delete("obj/a"),
        Err(StoreFault::Unavailable(_))
    ));
    assert!(store.contains("obj/a"));

    store.delete("obj/a").unwrap();
    assert!(!store.contains("obj/a"));
    assert_eq!(store.stored_bytes(), 0);
    assert!(store.deletes_issued() >= 1);
}
