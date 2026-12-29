//! Property-based tests for `world_facts_pkarr` packet parsing and resolution error paths.

use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn world_facts_pkarr_functions_never_panic_on_arbitrary_bytes(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..512),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let _ = facts_records(&payload, &world_key);
        prop_assert!(resolve_facts(&world_key, &payload).is_err());
        prop_assert!(resolve_with_facts(&world_key, &payload, now).is_err());
    }
}
