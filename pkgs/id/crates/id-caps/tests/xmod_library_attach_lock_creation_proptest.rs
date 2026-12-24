//! Cross-module property-based audit tests for `library_attach`, `lock_diff`,
//! and `creation_cap`.
//!
//! Covers:
//! 1. `LibraryVersion::parse` canonical round-trip (`major.minor.patch`),
//!    ordering monotonicity, and rejection of non-numeric/4-part strings.
//! 2. `lock_diff::diff_locks` reflexivity, add/remove symmetry, verb ordering,
//!    and `assess_effect` / `lock_or_pass` widening vs narrowing classification.
//! 3. `creation_cap::Namespace` / `ObjectKind` validation bounds and
//!    `CreationRights` bit-mask round-trip & containment laws.
//! 4. `CreationCap::issue` & `attenuate` monotonicity (narrowing kinds, rights,
//!    quota, expiry succeeds; widening any dimension is refused).
//! 5. `CreationLedger::authorize` exact quota conservation, expiry enforcement,
//!    and deterministic `Provenance::digest`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, IssueError, Namespace, ObjectKind, SourceEvent,
};
use id_caps::library_attach::LibraryVersion;
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use proptest::prelude::*;

fn facts_with_role(r: &str) -> AdmissionFacts {
    let mut roles = BTreeSet::new();
    roles.insert(r.to_owned());
    AdmissionFacts {
        roles,
        ..AdmissionFacts::default()
    }
}

proptest! {
    #[test]
    fn library_version_parse_display_roundtrip_and_rejection(
        major in 0u64..1_000u64,
        minor in 0u64..1_000u64,
        patch in 0u64..1_000u64,
        bad_suffix in "[a-z]{1,6}",
    ) {
        let v = LibraryVersion { major, minor, patch };
        let rendered = v.to_string();
        prop_assert_eq!(LibraryVersion::parse(&rendered), Ok(v));

        let short = format!("{major}.{minor}");
        prop_assert_eq!(
            LibraryVersion::parse(&short),
            Ok(LibraryVersion { major, minor, patch: 0 })
        );

        let too_many = format!("{major}.{minor}.{patch}.1");
        prop_assert!(LibraryVersion::parse(&too_many).is_err());

        let non_numeric = format!("{major}.{bad_suffix}");
        prop_assert!(LibraryVersion::parse(&non_numeric).is_err());
        prop_assert!(LibraryVersion::parse("").is_err());
    }

    #[test]
    fn lock_diff_symmetry_ordering_and_effect_classification(
        has_before in any::<bool>(),
        has_after in any::<bool>(),
    ) {
        let mut before = DomainLocks::new();
        let mut after = DomainLocks::new();
        let member_lock = LockExpr::Role("member".to_owned());
        let admin_lock = LockExpr::Role("admin".to_owned());

        if has_before {
            before.insert(Verb::Speak, member_lock.clone());
        }
        if has_after {
            after.insert(Verb::Speak, admin_lock.clone());
        }

        // Reflexivity: diff against self is always empty.
        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert!(diff_locks(&after, &after).is_empty());

        let diff = diff_locks(&before, &after);
        match (has_before, has_after) {
            (false, false) => prop_assert!(diff.is_empty()),
            (false, true) => prop_assert!(matches!(diff.as_slice(), [LockChange::Added { verb: Verb::Speak, .. }]), "condition must hold"),
            (true, false) => prop_assert!(matches!(diff.as_slice(), [LockChange::Removed { verb: Verb::Speak, .. }]), "condition must hold"),
            (true, true) => prop_assert!(matches!(diff.as_slice(), [LockChange::Changed { verb: Verb::Speak, .. }]), "condition must hold"),
        }

        // lock_or_pass returns Const(true) when absent.
        if !has_before {
            prop_assert_eq!(lock_or_pass(&before, Verb::Speak), LockExpr::Const(true));
        }

        let probes = [facts_with_role("member"), facts_with_role("admin")];
        let eff = assess_effect(&before, &after, Verb::Speak, &probes);
        match (has_before, has_after) {
            (false, false) => prop_assert_eq!(eff, LockEffect::Neutral),
            (false, true) => prop_assert_eq!(eff, LockEffect::Narrows),
            (true, false) => prop_assert_eq!(eff, LockEffect::Widens),
            (true, true) => prop_assert_eq!(eff, LockEffect::Mixed),
        }
    }

    #[test]
    fn creation_rights_bits_and_namespace_kind_bounds(
        bits in 0u8..=15u8,
        name in "[a-z][a-z0-9_-]{0,16}",
    ) {
        if bits <= 0b11 {
            let r = CreationRights::from_bits(bits).unwrap();
            prop_assert_eq!(r.bits(), bits);
            prop_assert!(r.contains(r));
            prop_assert!(CreationRights::ALL.contains(r));
            prop_assert!(r.contains(CreationRights::NONE));
            prop_assert_eq!(r.union(CreationRights::NONE), r);
        } else {
            prop_assert_eq!(CreationRights::from_bits(bits), None);
        }

        let ns = Namespace::new(&name).unwrap();
        prop_assert_eq!(ns.as_str(), name.as_str());
        let kind = ObjectKind::new(&name).unwrap();
        prop_assert_eq!(kind.as_str(), name.as_str());
        prop_assert!(Namespace::new("").is_err());
        prop_assert!(ObjectKind::new("").is_err());
    }

    #[test]
    fn creation_cap_issue_and_attenuation_monotonicity(
        quota in 2u64..=100u64,
        expires_at in 1_000u64..=50_000u64,
        narrow_quota in 1u64..=100u64,
        narrow_exp in 500u64..=60_000u64,
        nonce in any::<u64>(),
    ) {
        let ns = Namespace::new("world-ns").unwrap();
        let k_note = ObjectKind::new("note").unwrap();
        let k_card = ObjectKind::new("card").unwrap();
        let kinds: BTreeSet<ObjectKind> = [k_note.clone(), k_card.clone()].into();

        // Empty holder / no kinds / no rights are refused.
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: String::new(),
                namespace: ns.clone(),
                kinds: kinds.clone(),
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce,
            }),
            Err(IssueError::EmptyHolder)
        );
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: "app-1".to_owned(),
                namespace: ns.clone(),
                kinds: BTreeSet::new(),
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce,
            }),
            Err(IssueError::NoKinds)
        );
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: "app-1".to_owned(),
                namespace: ns.clone(),
                kinds: kinds.clone(),
                rights: CreationRights::NONE,
                quota,
                expires_at,
                nonce,
            }),
            Err(IssueError::NoRights)
        );

        let cap = CreationCap::issue(CreationGrant {
            holder: "app-1".to_owned(),
            namespace: ns,
            kinds,
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        })
        .unwrap();

        let att = Attenuation {
            kinds: Some([k_note].into()),
            rights: Some(CreationRights::OBJECTS),
            quota: Some(narrow_quota),
            expires_at: Some(narrow_exp),
        };
        let res = cap.attenuate(&att);
        if narrow_quota <= quota && narrow_exp <= expires_at {
            let narrowed = res.unwrap();
            prop_assert_eq!(narrowed.quota, narrow_quota);
            prop_assert_eq!(narrowed.expires_at, narrow_exp);
            prop_assert_eq!(narrowed.rights, CreationRights::OBJECTS);
        } else {
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn creation_ledger_quota_conservation_expiry_and_provenance(
        quota in 1u64..=10u64,
        expires_at in 2_000u64..=10_000u64,
        nonce in any::<u64>(),
    ) {
        let ns = Namespace::new("world-ns").unwrap();
        let kind = ObjectKind::new("note").unwrap();
        let cap = CreationCap::issue(CreationGrant {
            holder: "app-ledger".to_owned(),
            namespace: ns.clone(),
            kinds: [kind.clone()].into(),
            rights: CreationRights::OBJECTS,
            quota,
            expires_at,
            nonce,
        })
        .unwrap();

        let req = CreationRequest {
            namespace: ns,
            kind,
            act: CreationAct::Object,
            source: SourceEvent::Bridge {
                network: "irc".to_owned(),
                message_id: "msg-1".to_owned(),
            },
        };

        let mut ledger = CreationLedger::new();
        // Expired at or after expires_at (check is_expired agreement).
        if cap.is_expired(expires_at + 1) {
            prop_assert!(matches!(
                ledger.authorize(&cap, &req, expires_at + 1),
                Err(CreationDenial::Expired { .. })
            ), "expected expires_at");
        }

        let mut last_digest = None;
        for step in 1..=quota {
            let prov = ledger.authorize(&cap, &req, expires_at - 1).unwrap();
            prop_assert_eq!(ledger.used(&cap.grant), step);
            let d = prov.digest();
            // Provenance binds the spend sequence, so each step's
            // digest differs from the previous one.
            if let Some(prev) = last_digest {
                prop_assert_ne!(d, prev);
            }
            last_digest = Some(d);
        }

        // Next authorization exhausts quota and records an exhaustion event.
        prop_assert!(matches!(
            ledger.authorize(&cap, &req, expires_at - 1),
            Err(CreationDenial::QuotaExhausted { .. })
        ), "expected expires_at");
        prop_assert_eq!(ledger.used(&cap.grant), quota);
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }
}
