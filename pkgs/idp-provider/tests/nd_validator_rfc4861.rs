//! RFC 4861 Neighbor Discovery conformance tests (code#25266).
//!
//! Oracles: the RFC text itself — Hop Limit "MUST be 255" reception
//! checks (§6.1.1/§7.1.1/§8.1), the source-address rules of the same
//! sections, and the NUD state machine of §7.3.2/§7.3.3 including
//! the half-link failure walk REACHABLE -> STALE -> DELAY -> PROBE
//! -> deleted.

use idp_provider::nd_validator::{
    DELAY_FIRST_PROBE_TIME_SECS, MAX_MULTICAST_SOLICIT, MAX_UNICAST_SOLICIT, ND_REQUIRED_HOP_LIMIT,
    NdKind, NdPacket, NdRejection, NdSource, NeighborEntry, NudEvent, NudState, RETRANS_TIMER_MS,
    validate_nd_packet,
};

const ALL_KINDS: [NdKind; 5] = [
    NdKind::RouterSolicitation,
    NdKind::RouterAdvertisement,
    NdKind::NeighborSolicitation,
    NdKind::NeighborAdvertisement,
    NdKind::Redirect,
];

fn packet(kind: NdKind, hop_limit: u8, source: NdSource) -> NdPacket {
    NdPacket {
        kind,
        hop_limit,
        source,
    }
}

#[test]
fn icmpv6_type_numbers_match_rfc4861() {
    assert_eq!(NdKind::RouterSolicitation.icmpv6_type(), 133);
    assert_eq!(NdKind::RouterAdvertisement.icmpv6_type(), 134);
    assert_eq!(NdKind::NeighborSolicitation.icmpv6_type(), 135);
    assert_eq!(NdKind::NeighborAdvertisement.icmpv6_type(), 136);
    assert_eq!(NdKind::Redirect.icmpv6_type(), 137);
}

#[test]
fn hop_limit_255_is_accepted_for_every_kind() {
    for kind in ALL_KINDS {
        assert_eq!(
            validate_nd_packet(&packet(kind, ND_REQUIRED_HOP_LIMIT, NdSource::LinkLocal)),
            Ok(()),
            "{kind:?} at hop limit 255 from a link-local source must be accepted"
        );
    }
}

#[test]
fn any_other_hop_limit_is_rejected_for_every_kind() {
    // 254 is the off-by-one a forwarded packet presents; 0/1/64/128
    // are the values a routed or crafted packet would actually carry.
    for kind in ALL_KINDS {
        for hop_limit in [0u8, 1, 64, 128, 254] {
            assert_eq!(
                validate_nd_packet(&packet(kind, hop_limit, NdSource::LinkLocal)),
                Err(NdRejection::HopLimitNot255 { got: hop_limit }),
                "{kind:?} at hop limit {hop_limit} must be discarded"
            );
        }
    }
}

#[test]
fn hop_limit_is_judged_before_the_source() {
    // A packet failing the on-link proof is discarded without its
    // other fields being trusted — even a multicast source reports
    // as the hop-limit rejection.
    assert_eq!(
        validate_nd_packet(&packet(
            NdKind::Redirect,
            254,
            NdSource::Multicast
        )),
        Err(NdRejection::HopLimitNot255 { got: 254 })
    );
}

#[test]
fn multicast_source_is_always_rejected() {
    for kind in ALL_KINDS {
        assert_eq!(
            validate_nd_packet(&packet(kind, 255, NdSource::Multicast)),
            Err(NdRejection::MulticastSource),
            "{kind:?} from a multicast source must be discarded"
        );
    }
}

#[test]
fn advertisements_and_redirects_require_a_link_local_source() {
    for kind in [
        NdKind::RouterAdvertisement,
        NdKind::NeighborAdvertisement,
        NdKind::Redirect,
    ] {
        assert_eq!(
            validate_nd_packet(&packet(kind, 255, NdSource::Global)),
            Err(NdRejection::NonLinkLocalSource { kind }),
            "{kind:?} from a global source must be discarded"
        );
        assert_eq!(
            validate_nd_packet(&packet(kind, 255, NdSource::Unspecified)),
            Err(NdRejection::UnspecifiedSource { kind }),
            "{kind:?} from the unspecified address must be discarded"
        );
    }
}

#[test]
fn solicitations_may_use_the_unspecified_address() {
    // DAD probes and requests from unconfigured nodes (RFC 4861
    // §7.1.1 / §6.1.1): source :: is legal for solicitations only.
    for kind in [NdKind::RouterSolicitation, NdKind::NeighborSolicitation] {
        assert_eq!(
            validate_nd_packet(&packet(kind, 255, NdSource::Unspecified)),
            Ok(()),
            "{kind:?} from the unspecified address must be accepted"
        );
        assert_eq!(
            validate_nd_packet(&packet(kind, 255, NdSource::Global)),
            Ok(()),
            "{kind:?} from a global unicast source must be accepted"
        );
    }
}

#[test]
fn rfc4861_protocol_constants() {
    assert_eq!(ND_REQUIRED_HOP_LIMIT, 255);
    assert_eq!(DELAY_FIRST_PROBE_TIME_SECS, 5);
    assert_eq!(MAX_UNICAST_SOLICIT, 3);
    assert_eq!(MAX_MULTICAST_SOLICIT, 3);
    assert_eq!(RETRANS_TIMER_MS, 1_000);
}

fn reachable_entry() -> NeighborEntry {
    let mut entry = NeighborEntry::new();
    assert_eq!(entry.state(), NudState::Incomplete);
    entry.on_event(NudEvent::ResolutionConfirmed).unwrap();
    assert_eq!(entry.state(), NudState::Reachable);
    entry
}

#[test]
fn nud_happy_path_reachable_stale_delay_probe_reachable() {
    let mut entry = reachable_entry();
    assert!(entry.is_reachable());
    // Confirmation while REACHABLE keeps it REACHABLE.
    entry.on_event(NudEvent::ReachabilityConfirmation).unwrap();
    assert_eq!(entry.state(), NudState::Reachable);
    // Window lapses -> STALE; first use -> DELAY; a confirmation in
    // DELAY restores REACHABLE without ever probing.
    entry.on_event(NudEvent::ReachableTimeExpired).unwrap();
    assert_eq!(entry.state(), NudState::Stale);
    assert!(!entry.is_reachable());
    entry.on_event(NudEvent::PacketSent).unwrap();
    assert_eq!(entry.state(), NudState::Delay);
    entry.on_event(NudEvent::ReachabilityConfirmation).unwrap();
    assert_eq!(entry.state(), NudState::Reachable);
    // Through PROBE this time; the first answered probe restores it.
    entry.on_event(NudEvent::ReachableTimeExpired).unwrap();
    entry.on_event(NudEvent::PacketSent).unwrap();
    entry.on_event(NudEvent::DelayExpired).unwrap();
    assert_eq!(entry.state(), NudState::Probe);
    entry.on_event(NudEvent::ProbeAnswered).unwrap();
    assert_eq!(entry.state(), NudState::Reachable);
    assert!(entry.is_reachable());
}

#[test]
fn nud_half_link_failure_walks_to_deleted() {
    // Simulated half-link failure: our frames leave, no reply of any
    // kind ever returns. The entry must walk the full chain and be
    // deleted after MAX_UNICAST_SOLICIT unanswered probes — never
    // bounce back to REACHABLE on stale evidence.
    let mut entry = reachable_entry();
    entry.on_event(NudEvent::ReachableTimeExpired).unwrap();
    assert_eq!(entry.state(), NudState::Stale);
    entry.on_event(NudEvent::PacketSent).unwrap();
    assert_eq!(entry.state(), NudState::Delay);
    entry.on_event(NudEvent::DelayExpired).unwrap();
    assert_eq!(entry.state(), NudState::Probe);
    for expected_probes in 1..MAX_UNICAST_SOLICIT {
        entry.on_event(NudEvent::ProbeUnanswered).unwrap();
        assert_eq!(entry.state(), NudState::Probe);
        assert_eq!(entry.probes_sent(), expected_probes);
    }
    entry.on_event(NudEvent::ProbeUnanswered).unwrap();
    assert_eq!(entry.state(), NudState::Deleted);
    assert!(!entry.is_reachable());
}

#[test]
fn nud_unconfirmed_resolution_enters_stale_not_reachable() {
    let mut entry = NeighborEntry::new();
    entry.on_event(NudEvent::ResolutionUnconfirmed).unwrap();
    assert_eq!(entry.state(), NudState::Stale);
    assert!(!entry.is_reachable());
    // And failed resolution deletes the entry.
    let mut entry = NeighborEntry::new();
    entry.on_event(NudEvent::ResolutionFailed).unwrap();
    assert_eq!(entry.state(), NudState::Deleted);
}

#[test]
fn nud_probe_budget_resets_on_a_fresh_probe_visit() {
    let mut entry = reachable_entry();
    entry.on_event(NudEvent::ReachableTimeExpired).unwrap();
    entry.on_event(NudEvent::PacketSent).unwrap();
    entry.on_event(NudEvent::DelayExpired).unwrap();
    entry.on_event(NudEvent::ProbeUnanswered).unwrap();
    assert_eq!(entry.probes_sent(), 1);
    entry.on_event(NudEvent::ProbeAnswered).unwrap();
    assert_eq!(entry.probes_sent(), 0);
}

#[test]
fn nud_invalid_transitions_are_rejected_without_moving() {
    let mut entry = NeighborEntry::new();
    // No probing before resolution even starts.
    let err = entry.on_event(NudEvent::ProbeUnanswered).unwrap_err();
    assert_eq!(err.state, NudState::Incomplete);
    assert_eq!(err.event, NudEvent::ProbeUnanswered);
    assert_eq!(entry.state(), NudState::Incomplete);
    // A deleted entry accepts no further events.
    entry.on_event(NudEvent::ResolutionFailed).unwrap();
    assert!(entry.on_event(NudEvent::PacketSent).is_err());
    assert_eq!(entry.state(), NudState::Deleted);
}
