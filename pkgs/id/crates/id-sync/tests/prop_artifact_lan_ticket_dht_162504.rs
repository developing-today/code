//! Property-based tests for `artifact`, `lan_ticket`, `dht`, and `dht::directory`.
//!
//! Producer batch `20261224-162504` (Run 60, Rank #3).

use std::collections::BTreeSet;

use id_sync::artifact::{
    PAGE_BYTES, ProfileError, RecordProfile, is_friend_request_id, record_profile,
};
use id_sync::dht::DhtPolicy;
use id_sync::dht::directory::{ALPN, MAX_PEERS, validate as validate_directory_selector};
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_record_profile_partitions_first_byte_totally(
        first in any::<u8>(),
        rest in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let mut bytes = Vec::with_capacity(1 + rest.len());
        bytes.push(first);
        bytes.extend_from_slice(&rest);

        match first {
            b'{' => prop_assert_eq!(record_profile(&bytes), Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => prop_assert_eq!(record_profile(&bytes), Ok(RecordProfile::SignedEnvelopeCbor)),
            other => prop_assert_eq!(record_profile(&bytes), Err(ProfileError::Unrecognized(other))),
        }
    }

    #[test]
    fn prop_friend_request_id_accepts_32_lower_hex_and_rejects_others(
        raw in any::<[u8; 16]>(),
        bad in "[A-Z g-z!@#]{1,40}",
    ) {
        let mut hex = String::with_capacity(32);
        for b in raw {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        prop_assert!(is_friend_request_id(&hex));
        prop_assert!(!is_friend_request_id(&hex[..31]));
        prop_assert!(!is_friend_request_id(&format!("{hex}0")));
        prop_assert!(!is_friend_request_id(&bad));
    }

    #[test]
    fn prop_lan_directory_capacity_and_ticket_uri_rejection(
        cap in 1usize..=512,
        garbage in "[a-zA-Z0-9._-]{0,48}",
    ) {
        let dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap);
        prop_assert_eq!(dir.len(), 0);
        prop_assert!(dir.is_empty());

        if !garbage.starts_with(SHAPE2_TICKET_URI_PREFIX) {
            prop_assert!(Shape2Ticket::from_uri(&garbage, None).is_err());
        }
        let prefixed = format!("{SHAPE2_TICKET_URI_PREFIX}{garbage}");
        prop_assert!(Shape2Ticket::from_uri(&prefixed, None).is_err());
    }

    #[test]
    fn prop_dht_policy_from_worlds_tracks_exact_membership(
        worlds in prop::collection::vec("[a-z0-9]{1,12}", 0..=12),
        probe in "[a-z0-9]{1,12}",
    ) {
        let unique: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);
        prop_assert_eq!(policy.opted_in_count(), unique.len());
        prop_assert_eq!(policy.is_on(), !unique.is_empty());
        prop_assert_eq!(policy.is_off(), unique.is_empty());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.has_opted_in_world(&probe), unique.contains(&probe));
    }

    #[test]
    fn prop_dht_directory_validate_accepts_valid_and_rejects_malformed(
        kind_idx in 0usize..6,
        name in "[a-z0-9_-]{1,64}",
        bad_kind in "[a-z]{1,8}",
    ) {
        const KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];
        let kind = KINDS[kind_idx];
        let valid = format!("{kind}:{name}");
        prop_assert!(validate_directory_selector(&valid).is_ok());

        // Missing colon or empty name must fail
        prop_assert!(validate_directory_selector(&name).is_err());
        prop_assert!(validate_directory_selector(&format!("{kind}:")).is_err());
        // Overlong name (>64 bytes) must fail
        let overlong = format!("{kind}:{}", "a".repeat(65));
        prop_assert!(validate_directory_selector(&overlong).is_err());
        // Uppercase in name must fail
        prop_assert!(validate_directory_selector(&format!("{kind}:A{name}")).is_err());
        // Unknown kind must fail
        if !KINDS.contains(&bad_kind.as_str()) {
            prop_assert!(validate_directory_selector(&format!("{bad_kind}:{name}")).is_err());
        }
    }
}

#[test]
fn artifact_lan_and_dht_constants_and_server_policy() {
    assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
    assert!(PAGE_BYTES > 0);
    assert!(DEFAULT_LAN_DIRECTORY_CAPACITY > 0);
    assert!(!ALPN.is_empty());
    assert!(MAX_PEERS > 0);

    let on = DhtPolicy::from_server(true);
    assert!(on.is_on() && !on.is_off() && on.is_server_wide());

    let off = DhtPolicy::from_server(false);
    assert!(off.is_off() && !off.is_on() && !off.is_server_wide());
}
