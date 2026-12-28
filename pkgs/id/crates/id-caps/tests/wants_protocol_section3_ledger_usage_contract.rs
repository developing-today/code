//! Contract tests pinning `WANTS_PROTOCOL.md` §3 (`CapLedger::decide_for`,
//! usage accounting, ceiling/grant authority, and admin name validators)
//! against `id_caps::world_caps`.
//!
//! Covers behavioral details in `world_caps.rs` that are omitted from or
//! underspecified in `WANTS_PROTOCOL.md` §3:
//! - `CapLedger::usage()` accounting across all 7 precedence outcomes,
//!   including aggregation of distinct unknown names (and literal `"<unknown>"`)
//!   into `UNKNOWN_CAP_USAGE_KEY`.
//! - `AllowAndGrant` idempotency (second call returns `Allow` and increments
//!   `allowed` without re-granting).
//! - `CapLedger::set_allowed()` silent filtering of unknown names and `"*"`
//!   while retaining `ProviderSide::Client` entries (`client.file.read`,
//!   `client.notify`).
//! - `CapLedger::effective()` wildcard expansion excluding sensor caps unless
//!   explicitly granted and allowed.
//! - `validate_grant_names` vs `validate_ceiling_names` admin rules (`"*"`
//!   permitted for grants, rejected for ceilings; client providers accepted).

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, CapError, CapLedger, CapUsage, Decision,
    UNKNOWN_CAP_USAGE_KEY, default_ceiling_names, is_known, is_sensor_cap, validate_ceiling_names,
    validate_grant_names,
};

fn string_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn usage_aggregates_unknowns_and_tracks_all_seven_precedence_outcomes() {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);

    // 1. Unknown capabilities (including literal "<unknown>") aggregate in UNKNOWN_CAP_USAGE_KEY.
    assert_eq!(
        ledger.decide("bogus.one"),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide("bogus.two"),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide(UNKNOWN_CAP_USAGE_KEY),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY).copied(),
        Some(CapUsage {
            allowed: 0,
            denied: 3,
        })
    );
    assert!(!ledger.usage().contains_key("bogus.one"));
    assert!(!ledger.usage().contains_key("bogus.two"));

    // 2. Known cap outside default ceiling -> outside_ceiling; denied count increments, never grants.
    assert_eq!(
        ledger.decide("http.fetch"),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert!(!ledger.granted().contains("http.fetch"));
    assert_eq!(
        ledger.usage().get("http.fetch").copied(),
        Some(CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // 3. Actor lacks scope -> actor_denied; denied count increments, never triggers grant_on_use.
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("chat.say"));
    assert_eq!(
        ledger.usage().get("chat.say").copied(),
        Some(CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // 4 & 6. First allowed use under grant_on_use -> AllowAndGrant; second -> Allow.
    assert_eq!(ledger.decide("chat.say"), Decision::AllowAndGrant);
    assert!(ledger.granted().contains("chat.say"));
    assert_eq!(ledger.decide("chat.say"), Decision::Allow);
    assert_eq!(
        ledger.usage().get("chat.say").copied(),
        Some(CapUsage {
            allowed: 2,
            denied: 1,
        })
    );

    // 5. Sensor cap in allowed ceiling still refuses with consent_required under grant_on_use.
    assert!(is_sensor_cap("loc.position"));
    let mut allowed = default_ceiling_names();
    allowed.insert("loc.position".to_owned());
    ledger.set_allowed(allowed);
    assert_eq!(
        ledger.decide("loc.position"),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.position"));
    assert_eq!(
        ledger.usage().get("loc.position").copied(),
        Some(CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // 7. Strict ledger (grant_on_use = false) refuses ungranted non-sensor cap with cap_denied.
    let mut strict = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(
        strict.decide("time.now"),
        Decision::Deny(CapError::denied())
    );
    assert_eq!(
        strict.usage().get("time.now").copied(),
        Some(CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
}

#[test]
fn set_allowed_filters_unknowns_and_effective_wildcard_excludes_ungranted_sensors() {
    let mut ledger = CapLedger::new(string_set(&["*", "loc.position"]), false);

    // Default ceiling excludes client providers and all sensor caps.
    assert!(!ledger.allowed().contains(CLIENT_FILE_READ_NAME));
    assert!(!ledger.allowed().contains(CLIENT_NOTIFY_NAME));
    assert!(!ledger.allowed().contains("loc.position"));

    // set_allowed drops unknown names and "*" while retaining known host + client providers.
    ledger.set_allowed(string_set(&[
        "time.now",
        "loc.position",
        "speech.capture",
        CLIENT_FILE_READ_NAME,
        CLIENT_NOTIFY_NAME,
        "*",
        "not.a.real.cap",
    ]));
    assert!(is_known(CLIENT_FILE_READ_NAME));
    assert!(is_known(CLIENT_NOTIFY_NAME));
    assert_eq!(
        ledger.allowed(),
        &string_set(&[
            "time.now",
            "loc.position",
            "speech.capture",
            CLIENT_FILE_READ_NAME,
            CLIENT_NOTIFY_NAME,
        ])
    );

    // Wildcard grants non-sensor caps (including client providers) and explicitly granted sensors,
    // but never ungranted sensor caps such as speech.capture.
    assert_eq!(
        ledger.effective(),
        string_set(&[
            "time.now",
            "loc.position",
            CLIENT_FILE_READ_NAME,
            CLIENT_NOTIFY_NAME,
        ])
    );
    assert!(ledger.is_granted("time.now"));
    assert!(ledger.is_granted("loc.position"));
    assert!(ledger.is_granted(CLIENT_FILE_READ_NAME));
    assert!(!ledger.is_granted("speech.capture"));
}

#[test]
fn admin_validators_distinguish_wildcard_grants_from_ceilings() {
    let valid_grants = vec![
        "*".to_owned(),
        "time.now".to_owned(),
        CLIENT_FILE_READ_NAME.to_owned(),
        CLIENT_NOTIFY_NAME.to_owned(),
    ];
    assert!(validate_grant_names(&valid_grants).is_ok());

    let invalid_grant = vec!["time.now".to_owned(), "nonexistent.cap".to_owned()];
    assert!(validate_grant_names(&invalid_grant).is_err());

    // Ceilings accept known host + client names, but reject "*" and unknown names.
    let valid_ceiling = vec![
        "time.now".to_owned(),
        CLIENT_FILE_READ_NAME.to_owned(),
        CLIENT_NOTIFY_NAME.to_owned(),
    ];
    assert!(validate_ceiling_names(&valid_ceiling).is_ok());
    assert!(validate_ceiling_names(&["*".to_owned()]).is_err());
    assert!(validate_ceiling_names(&["nonexistent.cap".to_owned()]).is_err());
}
