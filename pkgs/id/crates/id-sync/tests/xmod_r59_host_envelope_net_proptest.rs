//! Property-based tests for `id_sync::host` and `id_sync::envelope_net`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-sync/src/host.rs`
//! - `pkgs/id/crates/id-sync/src/envelope_net.rs`
//!
//! Refs #4406.

use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #[test]
    fn availability_predicates_and_into_option_match(value in prop::option::of(any::<i64>())) {
        let avail = match value {
            Some(v) => Availability::Available(v),
            None => Availability::Busy,
        };
        prop_assert_eq!(avail.is_available(), value.is_some());
        prop_assert_eq!(avail.is_busy(), value.is_none());
        prop_assert_eq!(avail.is_available(), !avail.is_busy());
        prop_assert_eq!(avail.into_option(), value);
    }

    #[test]
    fn availability_map_satisfies_functor_laws(
        value in prop::option::of(any::<i32>()),
        delta in any::<i32>(),
        scale in -16_i32..=16_i32,
    ) {
        let make = |opt: Option<i32>| match opt {
            Some(v) => Availability::Available(v),
            None => Availability::Busy,
        };

        // Identity law: map(|x| x) preserves value and variant.
        let id_mapped = make(value).map(|x| x);
        prop_assert_eq!(id_mapped.into_option(), value);

        // Composition law: map(f).map(g) == map(|x| g(f(x))).
        let f = |x: i32| x.wrapping_add(delta);
        let g = |x: i32| x.wrapping_mul(scale);
        let lhs = make(value).map(f).map(g).into_option();
        let rhs = make(value).map(|x| g(f(x))).into_option();
        prop_assert_eq!(lhs, rhs);
    }

    #[test]
    fn envelope_received_predicates_are_complementary(applied in any::<bool>()) {
        let state = if applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        prop_assert_eq!(state.is_applied(), applied);
        prop_assert_eq!(state.is_duplicate(), !applied);
        prop_assert_eq!(state, state);
    }

    #[test]
    fn reply_json_round_trip_preserves_tag_and_message(
        variant in 0_u8..4_u8,
        message in ".*",
    ) {
        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused {
                message: message.clone(),
            },
            _ => Reply::Retry {
                message: message.clone(),
            },
        };

        let encoded = serde_json::to_vec(&reply).map_err(failed("Reply should serialize to JSON"))?;
        let raw: serde_json::Value =
            serde_json::from_slice(&encoded).map_err(failed("encoded Reply must be valid JSON"))?;
        let expected_tag = match variant {
            0 => "applied",
            1 => "duplicate",
            2 => "refused",
            _ => "retry",
        };
        prop_assert_eq!(raw.get("status").and_then(|v| v.as_str()), Some(expected_tag));

        let decoded: Reply =
            serde_json::from_slice(&encoded).map_err(failed("encoded Reply should deserialize"))?;
        match (variant, decoded) {
            (0, Reply::Applied) | (1, Reply::Duplicate) => {}
            (2, Reply::Refused { message: got }) | (3, Reply::Retry { message: got }) => {
                prop_assert_eq!(got, message);
            }
            (_, other) => {
                prop_assert!(false, "unexpected decoded Reply variant: {other:?}");
            }
        }
    }

    #[test]
    fn reply_rejects_unknown_status_tags(
        tag in "[a-z_]{1,24}".prop_filter("must not be a valid Reply status", |s| {
            !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry")
        })
    ) {
        let payload = serde_json::json!({ "status": tag, "message": "detail" });
        let res = serde_json::from_value::<Reply>(payload);
        prop_assert!(res.is_err());
    }
}

#[test]
fn envelope_alpn_constant_matches_v1_wire_id() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
}

#[test]
fn reply_rejects_missing_message_on_refused_and_retry() {
    assert!(serde_json::from_str::<Reply>(r#"{"status":"refused"}"#).is_err());
    assert!(serde_json::from_str::<Reply>(r#"{"status":"retry"}"#).is_err());
}
