//! Defensive offline-replay integration tests for `id_core::ip_evidence`.
//!
//! Covers proxy forward-trust canonicalization, relay structural unavailability,
//! disagreeing/empty signal fail-closed resolution, retention window & purpose
//! enforcement, verdict-only geography stripping, raw-IP retention invariants,
//! judge contradiction/non-revocation guarantees, and replay determinism.
//!
//! Refs #5683, #7784, #3447

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_core::ip_evidence::{
    AccessKind, ContradictionChoice, ForwardTrust, IpEvidence, IpObservation, IpOutcome,
    IpPostureError, IpUnknownReason, IpVerdict, MAX_RAW_RETENTION_SECS, Retention, RetentionError,
    judge, resolve_evidence, resolve_signals, retain, signals_for,
};
use id_core::residency::PrivacyClass;

const T0: u64 = 1_800_000_000;

fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(a, b, c, d))
}

fn verdict(
    country: Option<&str>,
    region: Option<&str>,
    inside_boundary: Option<bool>,
) -> IpVerdict {
    IpVerdict {
        country: country.map(str::to_owned),
        region: region.map(str::to_owned),
        inside_boundary,
    }
}

fn obs(socket_ip: IpAddr, forwarded_for: Option<IpAddr>, via_relay: bool) -> IpObservation {
    IpObservation {
        socket_ip,
        forwarded_for,
        via_relay,
        observed_at: T0,
    }
}

#[test]
fn offline_replay_forward_trust_canonicalizes_ipv6_and_ignores_untrusted_headers() {
    let canonical_proxy = IpAddr::V6("2001:db8::1".parse::<Ipv6Addr>().unwrap());
    let mut trusted = BTreeSet::new();
    trusted.insert("2001:0db8:0000:0000:0000:0000:0000:0001".to_owned());
    trusted.insert("not-an-ip-literal".to_owned());
    let trust = ForwardTrust {
        trusted_proxies: trusted,
    };

    assert!(trust.trusts(&canonical_proxy));
    assert!(!trust.trusts(&v4(198, 51, 100, 10)));

    let client = v4(203, 0, 113, 42);
    let untrusted_obs = obs(v4(198, 51, 100, 10), Some(client), false);
    let lookup = |addr: IpAddr| {
        if addr == client {
            verdict(Some("DE"), Some("BE"), Some(false))
        } else {
            verdict(Some("US"), Some("WI"), Some(true))
        }
    };

    // Untrusted proxy header must be ignored so only socket_ip speaks.
    let untrusted_signals = signals_for(&untrusted_obs, &trust, &lookup);
    assert_eq!(untrusted_signals.len(), 1);
    assert_eq!(
        resolve_evidence(Some(&untrusted_obs), &trust, &lookup),
        IpEvidence::Known(verdict(Some("US"), Some("WI"), Some(true)))
    );

    // Trusted proxy (matched via non-canonical IPv6 spelling) contributes forwarded signal;
    // disagreement between proxy and client resolves to Unknown(SignalsDisagree).
    let trusted_obs = obs(canonical_proxy, Some(client), false);
    let trusted_signals = signals_for(&trusted_obs, &trust, &lookup);
    assert_eq!(trusted_signals.len(), 2);
    assert_eq!(
        resolve_evidence(Some(&trusted_obs), &trust, &lookup),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree)
    );
}

#[test]
fn offline_replay_relay_path_is_structurally_unknown_and_never_retains_raw_ip() {
    let relay_obs = obs(v4(192, 0, 2, 1), Some(v4(203, 0, 113, 5)), true);
    let trust = ForwardTrust {
        trusted_proxies: BTreeSet::from(["192.0.2.1".to_owned()]),
    };
    let lookup = |_: IpAddr| verdict(Some("US"), Some("WI"), Some(true));

    assert!(signals_for(&relay_obs, &trust, &lookup).is_empty());
    let ev = resolve_evidence(Some(&relay_obs), &trust, &lookup);
    assert_eq!(ev, IpEvidence::Unknown(IpUnknownReason::RelayUnavailable));
    assert!(!ev.is_known());

    let retention = Retention {
        purpose: "abuse-audit".to_owned(),
        retain_until: T0 + 3_600,
    };
    let retained = retain(ev.clone(), Some(&relay_obs), true, Some(retention.clone())).unwrap();
    assert_eq!(retained.evidence, ev);
    assert_eq!(retained.raw_ip, None);
    assert_eq!(retained.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(retained.retention, Some(retention));
}

#[test]
fn offline_replay_disagreeing_and_empty_signals_fail_closed_to_unknown() {
    assert_eq!(
        resolve_signals(&[]),
        IpEvidence::Unknown(IpUnknownReason::NoObservation)
    );
    assert_eq!(
        resolve_evidence(None, &ForwardTrust::default(), &|_| {
            verdict(Some("US"), None, Some(true))
        }),
        IpEvidence::Unknown(IpUnknownReason::NoObservation)
    );

    let empty = verdict(None, None, None);
    let known = verdict(Some("US"), Some("WI"), Some(true));
    assert_eq!(
        resolve_signals(&[empty.clone(), empty.clone()]),
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty)
    );
    // Characterizes current behavior: empty first signal short-circuits to LookupEmpty
    // before checking disagreement against subsequent non-empty signals.
    assert_eq!(
        resolve_signals(&[empty.clone(), known.clone()]),
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty)
    );
    assert_eq!(
        resolve_signals(&[known.clone(), empty]),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree)
    );
    assert_eq!(
        resolve_signals(&[known.clone(), verdict(Some("US"), Some("MN"), Some(true))]),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree)
    );
    assert_eq!(
        resolve_signals(&[known.clone(), known.clone()]),
        IpEvidence::Known(known)
    );
}

#[test]
fn offline_replay_retention_window_boundaries_and_purpose_enforcement() {
    let direct_obs = obs(v4(198, 51, 100, 7), None, false);
    let ev = IpEvidence::Known(verdict(Some("US"), Some("WI"), Some(true)));

    // retain_until <= observed_at fails closed.
    assert_eq!(
        retain(
            ev.clone(),
            Some(&direct_obs),
            true,
            Some(Retention {
                purpose: "audit".to_owned(),
                retain_until: T0,
            }),
        ),
        Err(RetentionError::WindowInPast)
    );

    // Window exceeding MAX_RAW_RETENTION_SECS by 1 second fails closed.
    assert_eq!(
        retain(
            ev.clone(),
            Some(&direct_obs),
            false,
            Some(Retention {
                purpose: "audit".to_owned(),
                retain_until: T0 + MAX_RAW_RETENTION_SECS + 1,
            }),
        ),
        Err(RetentionError::WindowTooLong)
    );

    // Whitespace-only purpose fails for derived geography and raw IP.
    assert_eq!(
        retain(
            ev.clone(),
            Some(&direct_obs),
            false,
            Some(Retention {
                purpose: "   \t  ".to_owned(),
                retain_until: T0 + 60,
            }),
        ),
        Err(RetentionError::PurposeMissing)
    );

    // Exact ceiling MAX_RAW_RETENTION_SECS with purpose succeeds.
    let at_ceiling = retain(
        ev,
        Some(&direct_obs),
        true,
        Some(Retention {
            purpose: "incident-triage".to_owned(),
            retain_until: T0 + MAX_RAW_RETENTION_SECS,
        }),
    )
    .unwrap();
    assert_eq!(at_ceiling.privacy_class, PrivacyClass::Exact);
    assert_eq!(at_ceiling.raw_ip, Some(direct_obs.socket_ip));
}

#[test]
fn offline_replay_verdict_only_strips_geography_and_handles_missing_observation() {
    let direct_obs = obs(v4(203, 0, 113, 9), None, false);
    let full_ev = IpEvidence::Known(verdict(Some("US"), Some("WI"), Some(true)));

    // Without retention, country/region are stripped down to boundary verdict only.
    let stripped = retain(full_ev, Some(&direct_obs), true, None).unwrap();
    assert_eq!(stripped.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(stripped.raw_ip, None);
    assert_eq!(stripped.retention, None);
    assert_eq!(
        stripped.evidence,
        IpEvidence::Known(verdict(None, None, Some(true)))
    );

    // Geography-only evidence with no boundary verdict normalizes to LookupEmpty.
    let geo_only = IpEvidence::Known(verdict(Some("US"), Some("WI"), None));
    let normalized = retain(geo_only, Some(&direct_obs), false, None).unwrap();
    assert_eq!(
        normalized.evidence,
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty)
    );

    // Characterizes current behavior: when observation is None, retain() strips evidence
    // to VerdictOnly without validating retention.retain_until or retention.purpose.
    let unvalidated = retain(
        IpEvidence::Known(verdict(Some("US"), None, Some(false))),
        None,
        true,
        Some(Retention {
            purpose: String::new(),
            retain_until: 0,
        }),
    )
    .unwrap();
    assert_eq!(unvalidated.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(unvalidated.raw_ip, None);
    assert_eq!(
        unvalidated.evidence,
        IpEvidence::Known(verdict(None, None, Some(false)))
    );
}

#[test]
fn offline_replay_raw_retention_on_unknown_non_relay_observation_characterization() {
    let proxy_ip = v4(198, 51, 100, 50);
    let client_ip = v4(203, 0, 113, 99);
    let proxied_obs = obs(proxy_ip, Some(client_ip), false);
    let retention = Retention {
        purpose: "fraud-review".to_owned(),
        retain_until: T0 + 300,
    };

    // Characterizes current behavior: raw_enabled on a non-relay observation with
    // Unknown(SignalsDisagree) still retains socket_ip and marks PrivacyClass::Exact.
    let retained = retain(
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree),
        Some(&proxied_obs),
        true,
        Some(retention),
    )
    .unwrap();
    assert_eq!(retained.raw_ip, Some(proxy_ip));
    assert_eq!(retained.privacy_class, PrivacyClass::Exact);
}

#[test]
fn offline_replay_judge_never_revokes_existing_access_and_requires_contradiction_choice() {
    let unknown = IpEvidence::Unknown(IpUnknownReason::RelayUnavailable);
    assert_eq!(
        judge(Some(true), Some(true), &unknown, AccessKind::New, None),
        Ok(IpOutcome::NotSatisfied)
    );
    assert_eq!(
        judge(Some(true), Some(true), &unknown, AccessKind::Existing, None),
        Ok(IpOutcome::NoEffect)
    );

    let outside = IpEvidence::Known(verdict(Some("FR"), None, Some(false)));
    // No declaration: IP alone can at most request StepUp for New, never touch Existing.
    assert_eq!(
        judge(None, None, &outside, AccessKind::New, None),
        Ok(IpOutcome::StepUp)
    );
    assert_eq!(
        judge(None, None, &outside, AccessKind::Existing, None),
        Ok(IpOutcome::NoEffect)
    );

    // Declaration denies: Consistent regardless of IP.
    assert_eq!(
        judge(Some(false), Some(true), &outside, AccessKind::New, None),
        Ok(IpOutcome::Consistent)
    );

    // Declaration admits and IP contradicts: choice is mandatory.
    assert_eq!(
        judge(Some(true), Some(true), &outside, AccessKind::New, None),
        Err(IpPostureError::MissingContradictionChoice)
    );
    assert_eq!(
        judge(
            Some(true),
            Some(true),
            &outside,
            AccessKind::Existing,
            Some(ContradictionChoice::Warn),
        ),
        Ok(IpOutcome::Warn)
    );
    assert_eq!(
        judge(
            Some(true),
            Some(true),
            &outside,
            AccessKind::New,
            Some(ContradictionChoice::StepUp),
        ),
        Ok(IpOutcome::StepUp)
    );

    // Non-contradicting Known verdict returns Consistent even when choice is None.
    let inside = IpEvidence::Known(verdict(Some("US"), None, Some(true)));
    assert_eq!(
        judge(Some(true), Some(true), &inside, AccessKind::New, None),
        Ok(IpOutcome::Consistent)
    );
}

#[test]
fn offline_replay_repeated_resolution_and_judgment_are_deterministic_and_idempotent() {
    let direct = obs(v4(198, 51, 100, 123), None, false);
    let trust = ForwardTrust::default();
    let lookup = |_: IpAddr| verdict(Some("US"), Some("WI"), Some(true));

    let ev1 = resolve_evidence(Some(&direct), &trust, &lookup);
    let ev2 = resolve_evidence(Some(&direct), &trust, &lookup);
    assert_eq!(ev1, ev2);
    assert!(ev1.is_known());

    let o1 = judge(
        Some(true),
        Some(false),
        &ev1,
        AccessKind::Existing,
        Some(ContradictionChoice::Warn),
    );
    let o2 = judge(
        Some(true),
        Some(false),
        &ev2,
        AccessKind::Existing,
        Some(ContradictionChoice::Warn),
    );
    assert_eq!(o1, Ok(IpOutcome::Warn));
    assert_eq!(o1, o2);
}
