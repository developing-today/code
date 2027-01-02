//! Contract tests pinning `WANTS_PROTOCOL.md` §4 catalog membership,
//! `validate_grant_names` / `validate_ceiling_names` validation, and
//! `CapLedger` default-ceiling, sensor-consent, and unknown-bucket enforcement
//! against `id_caps::world_caps`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CapError, CapLedger, Decision, DefaultCeiling,
    PRODUCTION_CATALOG_ENTRIES, UNKNOWN_CAP_USAGE_KEY, catalog_names, default_ceiling_names,
    is_known, is_sensor_cap, validate_ceiling_names, validate_grant_names,
};

#[test]
fn section4_is_known_validate_grant_names_and_validate_ceiling_names_match_catalog() {
    let all_catalog = catalog_names();
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    let mut all_names = Vec::with_capacity(CATALOG_ENTRIES.len());
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        assert!(
            is_known(entry.name),
            "catalog entry `{}` must be recognized by is_known",
            entry.name
        );
        assert!(
            all_catalog.contains(entry.name),
            "catalog entry `{}` must appear in catalog_names()",
            entry.name
        );
        all_names.push(entry.name.to_owned());
    }

    for unknown in [
        "",
        "*",
        UNKNOWN_CAP_USAGE_KEY,
        "client.nonexistent",
        "nonexistent.cap",
    ] {
        assert!(
            !is_known(unknown),
            "non-catalog name `{unknown}` must not be recognized by is_known"
        );
    }

    assert!(validate_ceiling_names(&all_names).is_ok());

    let mut grants_with_wildcard = all_names;
    grants_with_wildcard.push(String::from("*"));
    assert!(validate_grant_names(&grants_with_wildcard).is_ok());

    let wildcard_only = vec![String::from("*")];
    assert!(
        validate_ceiling_names(&wildcard_only).is_err(),
        "wildcard `*` is a grant shorthand and must be rejected as a ceiling"
    );

    let unknown_only = vec![String::from("nonexistent.cap")];
    assert!(validate_grant_names(&unknown_only).is_err());
    assert!(validate_ceiling_names(&unknown_only).is_err());

    let unknown_bucket_literal = vec![UNKNOWN_CAP_USAGE_KEY.to_owned()];
    assert!(validate_grant_names(&unknown_bucket_literal).is_err());
    assert!(validate_ceiling_names(&unknown_bucket_literal).is_err());
}

#[test]
fn section4_default_ceiling_ledger_enforces_included_vs_excluded_across_all_catalog_entries() {
    let mut grants = BTreeSet::new();
    grants.insert(String::from("*"));
    let mut ledger = CapLedger::new(grants, true);

    assert_eq!(ledger.allowed(), &default_ceiling_names());
    assert!(ledger.grant_on_use());

    let mut included_count = 0usize;
    let mut excluded_count = 0usize;

    for entry in CATALOG_ENTRIES {
        let decision = ledger.decide(entry.name);
        match entry.default_ceiling {
            DefaultCeiling::Included => {
                included_count += 1;
                assert_eq!(
                    decision,
                    Decision::Allow,
                    "Included entry `{}` must be allowed under default ceiling + wildcard",
                    entry.name
                );
                let usage = ledger.usage().get(entry.name);
                assert!(usage.is_some());
                if let Some(record) = usage {
                    assert_eq!(record.allowed, 1);
                    assert_eq!(record.denied, 0);
                }
            }
            DefaultCeiling::Excluded => {
                excluded_count += 1;
                assert_eq!(
                    decision,
                    Decision::Deny(CapError::outside_ceiling()),
                    "Excluded entry `{}` must fail with outside_ceiling under default ceiling",
                    entry.name
                );
                let usage = ledger.usage().get(entry.name);
                assert!(usage.is_some());
                if let Some(record) = usage {
                    assert_eq!(record.allowed, 0);
                    assert_eq!(record.denied, 1);
                }
                assert!(
                    !ledger.granted().contains(entry.name),
                    "outside_ceiling denial for `{}` must never mint a grant",
                    entry.name
                );
            }
        }
    }

    assert_eq!(included_count, 37);
    assert_eq!(excluded_count, CATALOG_ENTRIES.len() - 37);
    assert!(!ledger.usage().contains_key(UNKNOWN_CAP_USAGE_KEY));
}

#[test]
fn section4_widened_catalog_ceiling_still_requires_explicit_sensor_consent() {
    let mut grants = BTreeSet::new();
    grants.insert(String::from("*"));
    let mut ledger = CapLedger::new(grants, true);

    let mut widened = catalog_names();
    widened.insert(String::from("bogus.cap"));
    widened.insert(String::from("*"));
    ledger.set_allowed(widened);

    assert_eq!(
        ledger.allowed(),
        &catalog_names(),
        "set_allowed must drop names outside the registered catalog"
    );

    for cap in [
        "http.fetch",
        "notify",
        "AudioOut",
        "client.file.read",
        "client.notify",
    ] {
        assert!(!is_sensor_cap(cap));
        assert!(ledger.is_granted(cap));
        assert_eq!(ledger.decide(cap), Decision::Allow);
    }

    let sensor_caps = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    let effective_before = ledger.effective();

    for sensor in sensor_caps {
        assert!(is_sensor_cap(sensor));
        assert!(
            !ledger.is_granted(sensor),
            "wildcard must never grant sensor capability `{sensor}`"
        );
        assert!(
            !effective_before.contains(sensor),
            "effective() must exclude ungranted sensor `{sensor}` even with wildcard"
        );
        assert_eq!(
            ledger.decide(sensor),
            Decision::Deny(CapError::consent_required()),
            "ungranted sensor `{sensor}` must return consent_required even with grant_on_use"
        );
        assert!(!ledger.granted().contains(sensor));
    }

    let mut explicit_grants = ledger.granted().clone();
    explicit_grants.insert(String::from("loc.watch"));
    explicit_grants.insert(String::from("layout.inspect.background"));
    ledger.set_granted(explicit_grants);

    let effective_after = ledger.effective();
    for granted_sensor in ["loc.watch", "layout.inspect.background"] {
        assert!(ledger.is_granted(granted_sensor));
        assert!(effective_after.contains(granted_sensor));
        assert_eq!(ledger.decide(granted_sensor), Decision::Allow);
    }
    for ungranted_sensor in ["loc.position", "speech.transcribe", "speech.capture"] {
        assert!(!ledger.is_granted(ungranted_sensor));
        assert!(!effective_after.contains(ungranted_sensor));
        assert_eq!(
            ledger.decide(ungranted_sensor),
            Decision::Deny(CapError::consent_required())
        );
    }
}

#[test]
fn section4_unknown_capability_names_aggregate_into_single_unknown_usage_bucket() {
    let mut grants = BTreeSet::new();
    grants.insert(String::from("*"));
    let mut ledger = CapLedger::new(grants, true);

    let unknown_requests = [
        "unknown.alpha",
        "client.unknown",
        UNKNOWN_CAP_USAGE_KEY,
        "*",
    ];

    for name in unknown_requests {
        assert_eq!(
            ledger.decide(name),
            Decision::Deny(CapError::unknown()),
            "unknown capability `{name}` must be denied with CapError::unknown()"
        );
    }

    assert_eq!(ledger.usage().len(), 1);
    let bucket = ledger.usage().get(UNKNOWN_CAP_USAGE_KEY);
    assert!(bucket.is_some());
    if let Some(record) = bucket {
        assert_eq!(record.allowed, 0);
        assert_eq!(record.denied, 4);
    }
}
