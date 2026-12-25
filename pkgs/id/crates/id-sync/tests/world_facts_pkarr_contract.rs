#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, facts_records, resolve_facts};

#[test]
fn world_facts_pkarr_label_and_malformed_input_rejection() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
    let world_id = [0u8; 32];

    assert!(facts_records(&[], &world_id).is_err());
    assert!(resolve_facts(&world_id, &[]).is_err());
    assert!(resolve_facts(&world_id, &[0x01, 0x02]).is_err());
}
