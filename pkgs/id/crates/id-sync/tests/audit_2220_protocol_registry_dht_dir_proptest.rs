#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `protocol`, `registry`,
//! and `dht::directory` in `id-sync`.
//!
//! Covers `match_kind` priority ordering and `decode_meta_exact` strict
//! framing, `Registry` policy length limits and resume verification, and
//! `dht::directory::validate` selector bounds.

use ed25519_dalek::SigningKey;
use id_sync::dht::directory::{ALPN, MAX_PEERS, validate};
use id_sync::protocol::{MatchKind, WireTag, decode_meta_exact, match_kind};
use id_sync::registry::{MAX_POLICY_CHARS, Registry};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

proptest! {
    #[test]
    fn prop_protocol_match_kind_and_wire_tag_strict_postcard_roundtrip(
        lead in "[a-z]{1,6}",
        core in "[0-9]{1,6}",
        tail in "[a-z]{1,6}",
        subject in "[a-zA-Z0-9._/-]{1,20}",
        key in "[a-zA-Z0-9._-]{1,20}",
        value in prop::option::of("[a-zA-Z0-9._ -]{0,20}"),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        prop_assert!(MatchKind::Exact < MatchKind::Prefix);
        prop_assert!(MatchKind::Prefix < MatchKind::Contains);
        prop_assert_eq!(match_kind(&core, &core), Some(MatchKind::Exact));
        prop_assert_eq!(match_kind(&format!("{core}{tail}"), &core), Some(MatchKind::Prefix));
        prop_assert_eq!(
            match_kind(&format!("{lead}{core}{tail}"), &core),
            Some(MatchKind::Contains)
        );
        prop_assert_eq!(match_kind(&lead, &core), None);

        let tag = WireTag::from_strs(&subject, &key, value.as_deref());
        let encoded = postcard::to_allocvec(&tag).unwrap();
        let decoded: WireTag = decode_meta_exact(&encoded).unwrap();
        prop_assert_eq!(decoded, tag);

        // Trailing bytes must be rejected by decode_meta_exact.
        let mut padded = encoded;
        padded.extend_from_slice(&extra);
        let trailing_res: anyhow::Result<WireTag> = decode_meta_exact(&padded);
        prop_assert!(trailing_res.is_err());
    }

    #[test]
    fn prop_registry_policy_length_boundary_enforced(
        seed in any::<[u8; 32]>(),
        policy_len in 0_usize..=(MAX_POLICY_CHARS + 16),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let policy = "x".repeat(policy_len);
        let res = Registry::new(sk, policy);
        prop_assert_eq!(res.is_ok(), policy_len <= MAX_POLICY_CHARS);
    }

    #[test]
    fn prop_dht_directory_selector_validation_bounds(
        kind_idx in 0_usize..VALID_KINDS.len(),
        valid_name in "[a-z0-9_-]{1,64}",
        overlong_name in "[a-z0-9_-]{65,80}",
    ) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        let kind = VALID_KINDS[kind_idx];
        { let __prop_ok = (validate(&format!("{kind}:{valid_name}")).is_ok()); prop_assert!(__prop_ok); };
        { let __prop_ok = (validate(&format!("{kind}:")).is_err()); prop_assert!(__prop_ok); };
        { let __prop_ok = (validate(&format!("{kind}:{overlong_name}")).is_err()); prop_assert!(__prop_ok); };
        { let __prop_ok = (validate(&format!("unknown:{valid_name}")).is_err()); prop_assert!(__prop_ok); };
    }
}
