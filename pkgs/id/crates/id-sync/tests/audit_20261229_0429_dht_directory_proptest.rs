//! Property-based tests for `id_sync::dht::directory` (public service selector
//! validation, `Directory` allowlist bounds, `RoomListing::retain_live` pruning
//! monotonicity/idempotence, JSON flattening, and `custom_relay` origin checks).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::dht::directory::{
    ALPN, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate,
};
use iroh::{Endpoint, RelayUrl, endpoint::presets};
use proptest::prelude::*;

const ALLOWED_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn arb_valid_selector() -> impl Strategy<Value = String> {
    (prop::sample::select(&ALLOWED_KINDS[..]), "[a-z0-9_-]{1,64}")
        .prop_map(|(kind, name)| format!("{kind}:{name}"))
}

fn make_hint(service: &str, expires_at: u64) -> Hint {
    Hint {
        endpoint: "endpoint-test".to_owned(),
        service: service.to_owned(),
        expires_at,
    }
}

proptest! {
    #[test]
    fn validate_accepts_all_allowed_kinds_and_valid_names(
        selector in arb_valid_selector(),
    ) {
        prop_assert!(validate(&selector).is_ok());
    }

    #[test]
    fn validate_rejects_unknown_kinds_missing_colon_and_bad_chars(
        name in "[a-z0-9_-]{1,32}",
        bad_kind in prop_oneof![
            Just("world"),
            Just("private"),
            Just("admin"),
            Just("relay"),
            Just("ROOM"),
            Just(""),
        ],
        bad_char in prop_oneof![
            Just('A'),
            Just('Z'),
            Just(' '),
            Just('/'),
            Just('?'),
            Just('*'),
            Just(':'),
            Just('.'),
        ],
    ) {
        prop_assert!(validate(&name).is_err());
        prop_assert!(validate(&format!("{bad_kind}:{name}")).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&format!("room:{name}{bad_char}")).is_err(), "expected the asserted condition to hold");
    }

    #[test]
    fn directory_new_enforces_cardinality_and_validity(
        valid_services in prop::collection::vec(arb_valid_selector(), 1..=32),
        overflow_extra in 1_usize..=16,
    ) {
        prop_assert!(Directory::new(valid_services.clone()).is_ok());

        let mut with_invalid = valid_services.clone();
        with_invalid[0] = "invalid:bad/name".to_owned();
        prop_assert!(Directory::new(with_invalid).is_err());

        let mut too_many = Vec::with_capacity(32 + overflow_extra);
        for i in 0..(32 + overflow_extra) {
            too_many.push(format!("room:svc-{i}"));
        }
        prop_assert!(Directory::new(too_many).is_err());
    }

    #[test]
    fn room_listing_retain_live_is_exact_idempotent_and_monotone(
        room_expiry in any::<u64>(),
        service_expiries in prop::collection::vec(any::<u64>(), 0..=24),
        t_a in any::<u64>(),
        t_b in any::<u64>(),
    ) {
        let (t1, t2) = if t_a <= t_b { (t_a, t_b) } else { (t_b, t_a) };

        let build_listing = || RoomListing {
            room: make_hint("room:arcade", room_expiry),
            services: service_expiries
                .iter()
                .enumerate()
                .map(|(i, &exp)| make_hint(&format!("board:s{i}"), exp))
                .collect(),
        };

        let mut listing1 = build_listing();
        let live1 = listing1.retain_live(t1);
        prop_assert_eq!(live1, room_expiry > t1);

        let expected1: Vec<String> = service_expiries
            .iter()
            .enumerate()
            .filter(|(_, exp)| **exp > t1)
            .map(|(i, _)| format!("board:s{i}"))
            .collect();
        let actual1: Vec<String> = listing1
            .services
            .iter()
            .map(|h| h.service.clone())
            .collect();
        prop_assert_eq!(&actual1, &expected1);

        // Idempotence at t1
        let live1_again = listing1.retain_live(t1);
        prop_assert_eq!(live1_again, live1);
        prop_assert_eq!(listing1.services.len(), expected1.len());

        // Monotonicity for t2 >= t1
        let live2 = listing1.retain_live(t2);
        prop_assert_eq!(live2, room_expiry > t2);
        if live2 {
            prop_assert!(live1);
        }
        prop_assert!(listing1.services.len() <= expected1.len());
        for hint in &listing1.services {
            prop_assert!(hint.expires_at > t2);
            prop_assert!(expected1.contains(&hint.service));
        }
    }

    #[test]
    fn custom_relay_accepts_bare_https_and_rejects_non_bare_origins(
        label in "[a-z][a-z0-9-]{0,15}",
        port in 1024_u16..=65535,
        path_seg in "[a-z0-9]{1,10}",
    ) {
        let bare: RelayUrl = format!("https://{label}.example/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &bare).is_ok());

        let with_port: RelayUrl = format!("https://{label}.example:{port}/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_port).is_ok());

        let http: RelayUrl = format!("http://{label}.example/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &http).is_err());

        let with_path: RelayUrl = format!("https://{label}.example/{path_seg}").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_path).is_err());

        let with_query: RelayUrl = format!("https://{label}.example/?q={path_seg}").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_query).is_err());

        let with_frag: RelayUrl = format!("https://{label}.example/#{path_seg}").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_frag).is_err());

        let with_creds: RelayUrl = format!("https://user:pass@{label}.example/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_creds).is_err());
    }
}

#[test]
fn directory_boundaries_constants_and_json_flatten() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);

    assert!(Directory::new(Vec::new()).is_err());

    let exact_64 = format!("room:{}", "a".repeat(64));
    let over_64 = format!("room:{}", "a".repeat(65));
    assert!(validate(&exact_64).is_ok());
    assert!(validate(&over_64).is_err());
    assert!(validate("room:").is_err());

    // Duplicate valid selectors are accepted and deduplicated inside Directory.
    assert!(Directory::new(vec![exact_64.clone(), exact_64]).is_ok());

    let listing = RoomListing {
        room: make_hint("room:arcade", 500),
        services: vec![
            make_hint("presence:arcade", 500),
            make_hint("board:arcade", 600),
        ],
    };
    let val = serde_json::to_value(&listing).unwrap();
    assert_eq!(val["endpoint"], "endpoint-test");
    assert_eq!(val["service"], "room:arcade");
    assert_eq!(val["expires_at"], 500);
    assert_eq!(val["services"].as_array().unwrap().len(), 2);
}
