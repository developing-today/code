//! Property-based tests for federation slice `b02_key_revocation`.

use id_sync::federation::slices::b02_key_revocation::{
    Decision, RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn revocation_record_covers_half_open_interval(
        key in any::<[u8; 32]>(),
        effective_from in any::<u64>(),
        effective_until in prop::option::of(any::<u64>()),
        recorded_at in any::<u64>(),
        at in any::<u64>(),
    ) {
        let rec = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from,
            effective_until,
            reason: RevocationReason::KeyCompromise,
            recorded_at,
        };
        let expected_valid = match effective_until {
            None => true,
            Some(until) => effective_from < until,
        };
        prop_assert_eq!(rec.interval_valid(), expected_valid);

        let expected_covers = at >= effective_from
            && effective_until.is_none_or(|until| at < until);
        prop_assert_eq!(rec.covers(at), expected_covers);
    }

    #[test]
    fn empty_registry_allows_all_admissions_and_relays(
        key in any::<[u8; 32]>(),
        peer_id in "[a-z0-9_-]{1,24}",
        at in any::<u64>(),
    ) {
        let reg = RevocationRegistry::new();
        prop_assert!(!reg.is_key_blocked_at(&key, at));
        prop_assert!(!reg.is_peer_blocked_at(&peer_id, at));
        prop_assert_eq!(reg.admission_decision(&key, &peer_id, at), Decision::Allow);
        prop_assert_eq!(reg.relay_decision(&key, &peer_id, at), Decision::Allow);
        prop_assert_eq!(reg.active_revocations_at(at), 0);
    }
}

#[test]
fn revocation_reason_display_strings_are_non_empty_and_distinct() {
    let a = RevocationReason::KeyCompromise.to_string();
    let b = RevocationReason::PeerCompromise.to_string();
    let c = RevocationReason::AdministrativeDisable.to_string();
    assert!(!a.is_empty() && !b.is_empty() && !c.is_empty());
    assert_ne!(a, b);
    assert_ne!(b, c);
    assert_ne!(a, c);
}
