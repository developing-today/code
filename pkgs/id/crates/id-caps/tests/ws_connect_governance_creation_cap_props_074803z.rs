#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `ws_connect`, `governance`, and `creation_cap`
//! (`id-caps` audit batch `20261223-074803z`, Refs #4403, Refs #25105).

use id_caps::creation_cap::{
    CreationRights, MAX_KIND_LEN, MAX_NAMESPACE_LEN, Namespace, ObjectKind,
};
use id_caps::governance::GovernanceScopes;
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_IDLE_TIMEOUT_MS, MIN_WS_IDLE_TIMEOUT_MS, validate_net_close, validate_ws_close,
    validate_ws_connect, validate_ws_url,
};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn ws_url_validation_accepts_wss_and_rejects_http_schemes(
        host in "[a-z][a-z0-9]{1,12}\\.[a-z]{2,6}",
        path in "[a-z0-9/_-]{0,20}",
    ) {
        let wss = format!("wss://{host}/{path}");
        prop_assert!(validate_ws_url(&wss).is_some());

        let https = format!("https://{host}/{path}");
        prop_assert!(validate_ws_url(&https).is_none());
        let args = json!({ "url": https });
        prop_assert!(validate_ws_connect(&args).is_err());

        prop_assert!(MIN_WS_IDLE_TIMEOUT_MS <= DEFAULT_WS_IDLE_TIMEOUT_MS);
        prop_assert!(DEFAULT_WS_IDLE_TIMEOUT_MS <= MAX_WS_IDLE_TIMEOUT_MS);
        prop_assert!(DEFAULT_WS_CLIENT_MESSAGE_BYTES <= MAX_WS_CLIENT_MESSAGE_BYTES);
    }

    #[test]
    fn ws_and_net_close_roundtrip_socket_ids(socket in any::<u64>()) {
        let args = json!({ "socket": socket });
        prop_assert_eq!(validate_ws_close(&args).ok(), Some(socket));
        prop_assert_eq!(validate_net_close(&args).ok(), Some(socket));
        let empty = json!({});
        prop_assert!(validate_ws_close(&empty).is_err());
    }

    #[test]
    fn governance_scopes_bitmask_roundtrip_and_attenuation(
        raw_a in 0u16..=GovernanceScopes::all_recognized().bits(),
        raw_b in 0u16..=GovernanceScopes::all_recognized().bits(),
    ) {
        let a = GovernanceScopes::from_bits(raw_a).expect("in-range bits must decode");
        let b = GovernanceScopes::from_bits(raw_b).expect("in-range bits must decode");
        prop_assert_eq!(GovernanceScopes::from_bits(a.bits()), Some(a));
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert_eq!(GovernanceScopes::all_recognized().attenuate(a), Some(a));
        if a != GovernanceScopes::EMPTY {
            prop_assert!(GovernanceScopes::EMPTY.attenuate(a).is_none());
        }
        let moderator = GovernanceScopes::from_role("moderator").expect("moderator role exists");
        prop_assert!(moderator.is_moderator());
        prop_assert!(GovernanceScopes::SUCCEED.is_successor());
    }

    #[test]
    fn governance_scopes_rejects_unknown_high_bits(
        extra in 1u16..=63u16,
    ) {
        let unrecognized = extra << 10;
        prop_assert!(GovernanceScopes::from_bits(unrecognized).is_none());
    }

    #[test]
    fn creation_cap_names_and_rights_boundaries(
        valid_ns in "[a-z][a-z0-9_.-]{0,32}",
        valid_kind in "[a-z][a-z0-9_.-]{0,32}",
        extra_len in 1usize..32usize,
        bad_bits in 4u8..=u8::MAX,
    ) {
        let ns = Namespace::new(&valid_ns).expect("valid namespace must succeed");
        prop_assert_eq!(ns.as_str(), valid_ns.as_str());
        let kind = ObjectKind::new(&valid_kind).expect("valid object kind must succeed");
        prop_assert_eq!(kind.as_str(), valid_kind.as_str());

        let too_long_ns = "a".repeat(MAX_NAMESPACE_LEN + extra_len);
        prop_assert!(Namespace::new(&too_long_ns).is_err());
        prop_assert!(Namespace::new("").is_err());

        let too_long_kind = "a".repeat(MAX_KIND_LEN + extra_len);
        prop_assert!(ObjectKind::new(&too_long_kind).is_err());
        prop_assert!(ObjectKind::new("").is_err());

        for bits in 0u8..=3u8 {
            let rights = CreationRights::from_bits(bits).expect("0..=3 are valid rights bits");
            prop_assert_eq!(rights.bits(), bits);
            prop_assert!(CreationRights::ALL.contains(rights));
        }
        prop_assert!(CreationRights::from_bits(bad_bits).is_none());
    }
}
