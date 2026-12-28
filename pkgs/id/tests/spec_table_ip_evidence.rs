#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::ip_evidence`.
//!
//! Covers proxy-trust resolution (`resolve_evidence`, `resolve_signals`),
//! raw/derived/verdict-only retention boundaries (`retain`), and contradiction
//! judgement (`judge`) ensuring IP evidence alone never revokes existing access.

use id_core::ip_evidence::{
    AccessKind, ContradictionChoice, ForwardTrust, IpEvidence, IpObservation, IpOutcome,
    IpPostureError, IpUnknownReason, IpVerdict, MAX_RAW_RETENTION_SECS, Retention, RetentionError,
    judge, resolve_evidence, resolve_signals, retain,
};
use id_core::residency::PrivacyClass;
use std::net::{IpAddr, Ipv4Addr};

fn ip(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(a, b, c, d))
}

fn verdict(country: Option<&str>, region: Option<&str>, inside: Option<bool>) -> IpVerdict {
    IpVerdict {
        country: country.map(str::to_owned),
        region: region.map(str::to_owned),
        inside_boundary: inside,
    }
}

fn obs(socket: IpAddr, forwarded: Option<IpAddr>, via_relay: bool, observed_at: u64) -> IpObservation {
    IpObservation {
        socket_ip: socket,
        forwarded_for: forwarded,
        via_relay,
        observed_at,
    }
}

fn lookup(addr: IpAddr) -> IpVerdict {
    match addr {
        IpAddr::V4(v4) if v4.octets()[0] == 10 => verdict(Some("NL"), Some("NH"), Some(true)),
        _ => verdict(Some("DE"), None, Some(false)),
    }
}

#[test]
fn resolve_evidence_and_signals_table() {
    assert_eq!(MAX_RAW_RETENTION_SECS, 86_400);

    let mut trusted = ForwardTrust::default();
    trusted.trusted_proxies.insert("192.0.2.1".to_owned());
    assert!(trusted.trusts(&ip(192, 0, 2, 1)));
    assert!(!trusted.trusts(&ip(192, 0, 2, 2)));

    // Missing observation and relayed observation are unknown.
    assert_eq!(
        resolve_evidence(None, &ForwardTrust::default(), &lookup),
        IpEvidence::Unknown(IpUnknownReason::NoObservation)
    );
    let relayed = obs(ip(10, 0, 0, 1), None, true, 1_000);
    assert_eq!(
        resolve_evidence(Some(&relayed), &trusted, &lookup),
        IpEvidence::Unknown(IpUnknownReason::RelayUnavailable)
    );

    // Untrusted forwarded header is ignored; socket verdict stands.
    let spoofing = obs(ip(192, 0, 2, 1), Some(ip(10, 1, 2, 3)), false, 1_000);
    let untrusted_ev = resolve_evidence(Some(&spoofing), &ForwardTrust::default(), &lookup);
    assert!(untrusted_ev.is_known());
    assert_eq!(
        untrusted_ev,
        IpEvidence::Known(verdict(Some("DE"), None, Some(false)))
    );

    // Trusted proxy with disagreeing forwarded IP becomes unknown.
    assert_eq!(
        resolve_evidence(Some(&spoofing), &trusted, &lookup),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree)
    );

    // Trusted proxy with agreeing forwarded IP stays known.
    let agreeing = obs(ip(192, 0, 2, 1), Some(ip(198, 51, 100, 9)), false, 1_000);
    assert_eq!(
        resolve_evidence(Some(&agreeing), &trusted, &lookup),
        IpEvidence::Known(verdict(Some("DE"), None, Some(false)))
    );

    // Empty signals list yields LookupEmpty.
    assert_eq!(
        resolve_signals(&[]),
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty)
    );
}

#[test]
fn retain_privacy_class_and_error_matrix() {
    let direct = obs(ip(10, 0, 0, 5), None, false, 1_000);
    let relayed = obs(ip(10, 0, 0, 5), None, true, 1_000);
    let derived_ev = IpEvidence::Known(verdict(Some("NL"), Some("NH"), Some(true)));
    let verdict_only_ev = IpEvidence::Known(verdict(None, None, Some(true)));

    // Without retention policy, derived fields are stripped to VerdictOnly.
    let stripped = retain(derived_ev.clone(), Some(&direct), true, None).unwrap();
    assert_eq!(stripped.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(stripped.raw_ip, None);
    assert_eq!(stripped.retention, None);
    assert_eq!(stripped.evidence, verdict_only_ev);

    // Invalid windows and missing purpose fail closed.
    assert_eq!(
        retain(
            derived_ev.clone(),
            Some(&direct),
            true,
            Some(Retention {
                purpose: "abuse".to_owned(),
                retain_until: 1_000,
            }),
        ),
        Err(RetentionError::WindowInPast)
    );
    assert_eq!(
        retain(
            derived_ev.clone(),
            Some(&direct),
            true,
            Some(Retention {
                purpose: "abuse".to_owned(),
                retain_until: 1_000 + MAX_RAW_RETENTION_SECS + 1,
            }),
        ),
        Err(RetentionError::WindowTooLong)
    );
    assert_eq!(
        retain(
            derived_ev.clone(),
            Some(&direct),
            false,
            Some(Retention {
                purpose: "   ".to_owned(),
                retain_until: 2_000,
            }),
        ),
        Err(RetentionError::PurposeMissing)
    );

    let ok_retention = Retention {
        purpose: "fraud-review".to_owned(),
        retain_until: 1_000 + MAX_RAW_RETENTION_SECS,
    };

    // Exact raw IP retained only when raw_enabled && !via_relay.
    let exact = retain(
        derived_ev.clone(),
        Some(&direct),
        true,
        Some(ok_retention.clone()),
    )
    .unwrap();
    assert_eq!(exact.privacy_class, PrivacyClass::Exact);
    assert_eq!(exact.raw_ip, Some(ip(10, 0, 0, 5)));

    // Relayed observation never retains raw IP even when raw_enabled is true.
    let relayed_kept = retain(
        derived_ev.clone(),
        Some(&relayed),
        true,
        Some(ok_retention.clone()),
    )
    .unwrap();
    assert_eq!(relayed_kept.privacy_class, PrivacyClass::Derived);
    assert_eq!(relayed_kept.raw_ip, None);

    // Verdict-only evidence without raw_enabled stays VerdictOnly.
    let minimal = retain(verdict_only_ev, Some(&direct), false, Some(ok_retention)).unwrap();
    assert_eq!(minimal.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(minimal.raw_ip, None);
}

#[test]
fn judge_contradiction_and_access_kind_table() {
    let inside = IpEvidence::Known(verdict(Some("NL"), None, Some(true)));
    let outside = IpEvidence::Known(verdict(Some("DE"), None, Some(false)));
    let unknown = IpEvidence::Unknown(IpUnknownReason::RelayUnavailable);

    struct Case {
        label: &'static str,
        decl_admits: Option<bool>,
        decl_boundary: Option<bool>,
        evidence: &'static str,
        access: AccessKind,
        choice: Option<ContradictionChoice>,
        expected: Result<IpOutcome, IpPostureError>,
    }

    let cases = [
        Case {
            label: "unknown on new access is NotSatisfied",
            decl_admits: Some(true),
            decl_boundary: Some(true),
            evidence: "unknown",
            access: AccessKind::New,
            choice: Some(ContradictionChoice::Warn),
            expected: Ok(IpOutcome::NotSatisfied),
        },
        Case {
            label: "unknown on existing access is NoEffect",
            decl_admits: Some(true),
            decl_boundary: Some(true),
            evidence: "unknown",
            access: AccessKind::Existing,
            choice: None,
            expected: Ok(IpOutcome::NoEffect),
        },
        Case {
            label: "no declaration on new access is StepUp",
            decl_admits: None,
            decl_boundary: None,
            evidence: "inside",
            access: AccessKind::New,
            choice: None,
            expected: Ok(IpOutcome::StepUp),
        },
        Case {
            label: "no declaration on existing access is NoEffect",
            decl_admits: None,
            decl_boundary: None,
            evidence: "outside",
            access: AccessKind::Existing,
            choice: None,
            expected: Ok(IpOutcome::NoEffect),
        },
        Case {
            label: "declaration denies is Consistent",
            decl_admits: Some(false),
            decl_boundary: Some(true),
            evidence: "outside",
            access: AccessKind::New,
            choice: None,
            expected: Ok(IpOutcome::Consistent),
        },
        Case {
            label: "declaration admits and IP agrees is Consistent",
            decl_admits: Some(true),
            decl_boundary: Some(true),
            evidence: "inside",
            access: AccessKind::New,
            choice: None,
            expected: Ok(IpOutcome::Consistent),
        },
        Case {
            label: "contradiction without choice errors",
            decl_admits: Some(true),
            decl_boundary: Some(true),
            evidence: "outside",
            access: AccessKind::Existing,
            choice: None,
            expected: Err(IpPostureError::MissingContradictionChoice),
        },
        Case {
            label: "contradiction with Warn choice warns",
            decl_admits: Some(true),
            decl_boundary: Some(true),
            evidence: "outside",
            access: AccessKind::Existing,
            choice: Some(ContradictionChoice::Warn),
            expected: Ok(IpOutcome::Warn),
        },
        Case {
            label: "contradiction with StepUp choice steps up",
            decl_admits: Some(true),
            decl_boundary: Some(true),
            evidence: "outside",
            access: AccessKind::New,
            choice: Some(ContradictionChoice::StepUp),
            expected: Ok(IpOutcome::StepUp),
        },
    ];

    for case in cases {
        let ev = match case.evidence {
            "inside" => &inside,
            "outside" => &outside,
            _ => &unknown,
        };
        assert_eq!(
            judge(
                case.decl_admits,
                case.decl_boundary,
                ev,
                case.access,
                case.choice
            ),
            case.expected,
            "{}",
            case.label
        );
    }
}
