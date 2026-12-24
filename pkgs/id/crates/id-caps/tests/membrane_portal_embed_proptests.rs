//! Cross-module property-based tests for `membrane`, `portal`, and `embed_coupling`.
//!
//! Covers:
//! - `Membrane` handle derivation trees across `Boundary` variants, transitive revocation,
//!   idempotent re-revocation, refusal to derive from dead/unknown handles, and metadata
//!   preservation after revocation.
//! - `PortalGrants`, `check_portal_message`, `PortalRateWindow`, and `PortalAuditShape`:
//!   grant-before-bounds precedence, revoked vs never-granted distinction, `restore_state`
//!   tombstones, fixed-window rate admission without consuming quota on refusal, and
//!   non-secret audit shapes.
//! - `evaluate_embed` and `unannotated_names`: `ViewportOnly` vs `DataCoupled` disclosure
//!   shapes, exfiltration warnings when host data reaches egress-capable children, uncertified
//!   scan refusal, and unannotated-provider refusal vs waiver.

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

fn arb_direction() -> impl Strategy<Value = CouplingDirection> {
    prop_oneof![
        Just(CouplingDirection::HostToChild),
        Just(CouplingDirection::ChildToHost),
        Just(CouplingDirection::Both),
    ]
}

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

proptest! {
    #[test]
    fn membrane_transitive_revocation_and_subtree_isolation(
        b1 in arb_boundary(),
        b2 in arb_boundary(),
        b3 in arb_boundary(),
        cap_root in "[a-z]{2,8}\\.[a-z]{2,8}",
        cap_child in "[a-z]{2,8}\\.[a-z]{2,8}",
    ) {
        let mut m = Membrane::new();
        let root_a = m.grant(&cap_root);
        let root_b = m.grant(&cap_root);
        let Ok(c1) = m.derive(root_a, b1, &cap_child) else {
            prop_assert!(false, "derive from live root_a must succeed");
            return Ok(());
        };
        let Ok(c2) = m.derive(c1, b2, &cap_child) else {
            prop_assert!(false, "derive from live c1 must succeed");
            return Ok(());
        };
        let Ok(sibling_b) = m.derive(root_b, b3, &cap_child) else {
            prop_assert!(false, "derive from live root_b must succeed");
            return Ok(());
        };

        prop_assert_eq!(m.boundary(root_a), None);
        prop_assert_eq!(m.boundary(c1), Some(b1));
        prop_assert_eq!(m.capability(c2), Some(cap_child.as_str()));
        prop_assert_eq!(m.live_handles().len(), 5);

        // Revoking c1 invalidates {c1, c2} and leaves root_a, root_b, sibling_b live.
        let Ok(invalidated) = m.revoke(c1) else {
            prop_assert!(false, "revoke of minted c1 must succeed");
            return Ok(());
        };
        let expected: BTreeSet<HandleId> = [c1, c2].into_iter().collect();
        prop_assert_eq!(invalidated, expected);
        prop_assert!(m.is_live(root_a));
        prop_assert!(m.is_live(root_b));
        prop_assert!(m.is_live(sibling_b));
        prop_assert!(!m.is_live(c1));
        prop_assert!(!m.is_live(c2));

        // Metadata remains readable after revocation; deriving from dead handle fails closed.
        prop_assert_eq!(m.capability(c2), Some(cap_child.as_str()));
        prop_assert!(matches!(m.derive(c2, b1, &cap_child), Err(MembraneError::Revoked(_))));

        // Re-revoking an already revoked handle is an empty no-op.
        prop_assert_eq!(m.revoke(c1), Ok(BTreeSet::new()));
        // Unknown handle is refused.
        prop_assert_eq!(m.revoke(HandleId(9999)), Err(MembraneError::UnknownHandle(HandleId(9999))));
    }

    #[test]
    fn portal_grant_precedence_and_tombstone_auditability(
        sender in arb_world_name(),
        receiver in arb_world_name(),
        msg_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 4096),
    ) {
        prop_assume!(sender != receiver);
        let mut s_grants = PortalGrants::new();
        let mut r_grants = PortalGrants::new();

        // Neither granted => SenderNotGranted even if message is oversized.
        let res0 = check_portal_message(&s_grants, &r_grants, &sender, &receiver, msg_bytes);
        prop_assert_eq!(res0, Err(PortalRefusal::SenderNotGranted { peer: receiver.clone() }));

        // Only sender granted => PeerNotGranted.
        s_grants.grant(&receiver);
        let res1 = check_portal_message(&s_grants, &r_grants, &sender, &receiver, msg_bytes);
        prop_assert_eq!(res1, Err(PortalRefusal::PeerNotGranted { peer: sender.clone() }));

        // Both granted => bounds check governs.
        r_grants.grant(&sender);
        let res2 = check_portal_message(&s_grants, &r_grants, &sender, &receiver, msg_bytes);
        if msg_bytes > MAX_PORTAL_MESSAGE_BYTES {
            let expected = PortalRefusal::MessageTooLarge {
                bytes: msg_bytes,
                max: MAX_PORTAL_MESSAGE_BYTES,
            };
            prop_assert_eq!(res2, Err(expected.clone()));
            let audit = audit_for_refusal(PORTAL_SEND_ACTION, &expected, &sender, &receiver, msg_bytes);
            prop_assert_eq!(audit.outcome, "refused");
            prop_assert_eq!(audit.parameters["refusal"].clone(), serde_json::json!(expected.code()));
        } else {
            prop_assert_eq!(res2, Ok(()));
            let send_audit = audit_for_send(&sender, &receiver, msg_bytes);
            let deliver_audit = audit_for_deliver(&sender, &receiver, msg_bytes);
            prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
            prop_assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);
            prop_assert_eq!(send_audit.parameters, deliver_audit.parameters);
        }

        // Revoking receiver produces PeerRevoked tombstone (distinct from PeerNotGranted).
        prop_assert!(r_grants.revoke(&sender));
        prop_assert!(!r_grants.revoke(&sender));
        prop_assert_eq!(r_grants.state(&sender), Some(PortalGrantState::Revoked));
        prop_assert_eq!(
            check_portal_message(&s_grants, &r_grants, &sender, &receiver, 16),
            Err(PortalRefusal::PeerRevoked { peer: sender.clone() })
        );

        // restore_state(None) clears the tombstone completely.
        r_grants.restore_state(&sender, None);
        prop_assert_eq!(r_grants.state(&sender), None);
    }

    #[test]
    fn portal_rate_window_enforces_limit_and_resets_after_window(
        start_ms in 100_000u64..10_000_000,
        step_ms in 0u64..1_000,
    ) {
        let mut window = PortalRateWindow::new();
        for i in 0..PORTAL_RATE_LIMIT {
            let t = start_ms + (u64::from(i) * step_ms).min(PORTAL_RATE_WINDOW_MS - 1);
            prop_assert_eq!(window.admit(t), Ok(()));
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        // Next message inside the same window is refused without changing admitted count.
        let inside = start_ms + PORTAL_RATE_WINDOW_MS - 1;
        prop_assert_eq!(
            window.admit(inside),
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        // Once the window expires, admission resets to 1.
        let after = start_ms + PORTAL_RATE_WINDOW_MS;
        prop_assert_eq!(window.admit(after), Ok(()));
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn embed_coupling_disclosure_exfiltration_and_waiver_laws(
        channel_name in "[a-z][a-z0-9._]{1,12}",
        direction in arb_direction(),
        host_certified in any::<bool>(),
        child_certified in any::<bool>(),
        child_has_egress in any::<bool>(),
        waive_unannotated in any::<bool>(),
    ) {
        let mut host_names = BTreeSet::new();
        host_names.insert("time.now".to_owned());
        let mut host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_names);
        host.certified = host_certified;

        let mut child_names = BTreeSet::new();
        child_names.insert("time.now".to_owned());
        if child_has_egress {
            child_names.insert("http.fetch".to_owned());
        }
        let unannotated_cap = "custom.unannotated.cap".to_owned();
        child_names.insert(unannotated_cap.clone());
        let mut child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        child.certified = child_certified;

        let mut waived = BTreeSet::new();
        if waive_unannotated {
            waived.insert(unannotated_cap.clone());
        }

        // Viewport-only (no channels).
        let vp = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(vp.kind, EmbedKind::ViewportOnly);
        prop_assert!(matches!(vp.disclosure, EmbedDisclosure::Separate { .. }), "expected EmbedDisclosure");
        prop_assert!(vp.exfiltration_warnings.is_empty());

        // Data-coupled with one named channel.
        let channels = [EmbedChannel::new(&channel_name, direction)];
        let dc = evaluate_embed(&host, &child, &channels, &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(dc.kind, EmbedKind::DataCoupled);
        prop_assert!(matches!(dc.disclosure, EmbedDisclosure::Union { .. }), "expected EmbedDisclosure");
        prop_assert!(unannotated_names(&child, &PROVIDER_REGISTRY).contains(&unannotated_cap));
        prop_assert!(dc.unannotated.contains(&unannotated_cap));

        // Exfiltration warning appears iff direction carries host data AND child has egress
        // (note: unannotated cap fails closed to top purity >= L5FetchImpure, so egress is always non-empty here).
        prop_assert_eq!(
            !dc.exfiltration_warnings.is_empty(),
            direction.carries_host_data()
        );

        // Admission requires both scans certified AND all unannotated caps waived.
        prop_assert_eq!(dc.admitted(), host_certified && child_certified && waive_unannotated);
        if !host_certified {
            prop_assert!(dc.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "host".to_owned(),
            }), "condition must hold");
        }
        if !child_certified {
            prop_assert!(dc.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "child".to_owned(),
            }), "condition must hold");
        }
        if !waive_unannotated {
            let mut expected = BTreeSet::new();
            expected.insert(unannotated_cap);
            prop_assert!(dc.refusals.contains(&EmbedRefusal::UnannotatedProviders {
                names: expected,
            }), "condition must hold");
        }
    }
}

#[test]
fn membrane_boundary_from_composition_mode_maps_cleanly() {
    assert_eq!(Boundary::from(CompositionMode::Embed), Boundary::Embed);
    assert_eq!(
        Boundary::from(CompositionMode::Integrate),
        Boundary::Integrate
    );
}
