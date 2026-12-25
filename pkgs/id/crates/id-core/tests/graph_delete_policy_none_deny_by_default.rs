#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::delete_policy::{ClearAuthority, ClearMarker, authorizes_clear_delete};

#[test]
fn missing_policy_denies_every_authority_at_every_timestamp() {
    for authority in [
        ClearAuthority::ClaimAuthor,
        ClearAuthority::GroupAdmin,
        ClearAuthority::ServerOwner,
    ] {
        let marker = ClearMarker {
            event_id: [0x11; 32],
            authority,
            created_at: 0,
        };
        for now in [0u64, 1, 1_000_000, u64::MAX] {
            assert!(!authorizes_clear_delete(None, &marker, now));
        }
    }
}
