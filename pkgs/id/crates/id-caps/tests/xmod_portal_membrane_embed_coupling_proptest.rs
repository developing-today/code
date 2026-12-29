//! Cross-module property-based tests for `portal`, `membrane`, and `embed_coupling`.
//!
//! Covers:
//! - `portal` bilateral grant/revocation state machine, size limits, audit refusal codes, and
//!   `PortalRateWindow` saturation.
//! - `membrane` `CompositionMode -> Boundary` mapping, monotonic handle minting, and cascading
//!   descendant revocation without revoking ancestors.
//! - `embed_coupling` viewport-only vs data-coupled classification, `PurityLevel::join` envelope
//!   preservation, directional exfiltration warnings, and unannotated provider refusal/waiver.

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
};
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_SEND_ACTION, PortalGrantState,
    PortalGrants, PortalRateWindow, PortalRefusal, audit_for_refusal, check_portal_message,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #[test]
    fn portal_bilateral_grant_size_and_rate_window_invariants(
        from_world in "[a-z][a-z0-9-]{1,16}",
        to_world in "[a-z][a-z0-9-]{1,16}",
        valid_bytes in 0_usize..=MAX_PORTAL_MESSAGE_BYTES,
        extra_bytes in 1_usize..4096,
        now_ms in 0_u64..1_000_000_000,
    ) {
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        let err_sender = check_portal_message(&sender, &receiver, &from_world, &to_world, valid_bytes);
        prop_assert!(matches!(err_sender, Err(PortalRefusal::SenderNotGranted { .. })));

        sender.grant(&to_world);
        let err_peer = check_portal_message(&sender, &receiver, &from_world, &to_world, valid_bytes);
        prop_assert!(matches!(err_peer, Err(PortalRefusal::PeerNotGranted { .. })));

        receiver.grant(&from_world);
        prop_assert!(check_portal_message(&sender, &receiver, &from_world, &to_world, valid_bytes).is_ok());

        let too_big = MAX_PORTAL_MESSAGE_BYTES.saturating_add(extra_bytes);
        let big_err = check_portal_message(&sender, &receiver, &from_world, &to_world, too_big);
        match big_err {
            Err(ref refusal @ PortalRefusal::MessageTooLarge { bytes, max }) => {
                prop_assert_eq!(bytes, too_big);
                prop_assert_eq!(max, MAX_PORTAL_MESSAGE_BYTES);
                let audit = audit_for_refusal(PORTAL_SEND_ACTION, refusal, &from_world, &to_world, too_big);
                prop_assert_eq!(audit.action, PORTAL_SEND_ACTION);
            }
            other => {
                return Err(TestCaseError::fail(format!("expected MessageTooLarge, got {other:?}")));
            }
        }

        prop_assert!(receiver.revoke(&from_world));
        prop_assert_eq!(receiver.state(&from_world), Some(PortalGrantState::Revoked));
        prop_assert!(matches!(
            check_portal_message(&sender, &receiver, &from_world, &to_world, valid_bytes),
            Err(PortalRefusal::PeerRevoked { .. })
        ));

        let mut window = PortalRateWindow::new();
        for _ in 0..PORTAL_RATE_LIMIT {
            prop_assert!(window.admit(now_ms).is_ok());
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        prop_assert!(matches!(
            window.admit(now_ms),
            Err(PortalRefusal::RateLimited { limit, .. }) if limit == PORTAL_RATE_LIMIT
        ));
    }

    #[test]
    fn membrane_cascading_revocation_and_boundary_invariants(
        depth in 1_usize..8,
        revoke_at in 0_usize..8,
        cap_suffix in "[a-z]{1,10}",
    ) {
        prop_assert_eq!(Boundary::from(CompositionMode::Embed), Boundary::Embed);
        prop_assert_eq!(Boundary::from(CompositionMode::Integrate), Boundary::Integrate);

        let mut membrane = Membrane::new();
        let root_cap = format!("cap.{cap_suffix}");
        let mut chain = Vec::with_capacity(depth + 1);
        let root = membrane.grant(&root_cap);
        chain.push(root);

        for i in 0..depth {
            let boundary = match i % 3 {
                0 => Boundary::Embed,
                1 => Boundary::Integrate,
                _ => Boundary::ExternalBridge,
            };
            let child = membrane
                .derive(chain[i], boundary, &root_cap)
                .map_err(|err| TestCaseError::fail(format!("derive failed: {err}")))?;
            prop_assert_eq!(membrane.boundary(child), Some(boundary));
            prop_assert_eq!(membrane.capability(child), Some(root_cap.as_str()));
            chain.push(child);
        }

        let target_idx = revoke_at % chain.len();
        let target = chain[target_idx];
        let revoked = membrane
            .revoke(target)
            .map_err(|err| TestCaseError::fail(format!("revoke failed: {err}")))?;

        for (idx, &handle) in chain.iter().enumerate() {
            if idx >= target_idx {
                prop_assert!(revoked.contains(&handle));
                prop_assert!(!membrane.is_live(handle));
                prop_assert_eq!(membrane.check(handle), Err(MembraneError::Revoked(handle)));
            } else {
                prop_assert!(!revoked.contains(&handle));
                prop_assert!(membrane.is_live(handle));
                prop_assert!(membrane.check(handle).is_ok());
            }
        }

        let unknown = HandleId(u64::MAX);
        prop_assert_eq!(membrane.check(unknown), Err(MembraneError::UnknownHandle(unknown)));
    }

    #[test]
    fn embed_coupling_viewport_data_coupled_and_unannotated_invariants(
        dir_idx in 0_usize..3,
        channel_name in "[a-z][a-z0-9_.]{1,16}",
        unknown_cap in "custom_unannotated_[a-z]{2,8}",
        waive_unknown in any::<bool>(),
    ) {
        let host_names: BTreeSet<String> = ["layout.self", "embed.slot"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let child_names: BTreeSet<String> = ["http.fetch", "Ui"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        let empty = BTreeSet::new();

        let vp = evaluate_embed(&host, &child, &[], &empty, &PROVIDER_REGISTRY);
        prop_assert_eq!(vp.kind, EmbedKind::ViewportOnly);
        prop_assert!(matches!(vp.disclosure, EmbedDisclosure::Separate { .. }));
        prop_assert!(vp.exfiltration_warnings.is_empty());
        prop_assert!(vp.admitted());

        let direction = match dir_idx {
            0 => CouplingDirection::HostToChild,
            1 => CouplingDirection::ChildToHost,
            _ => CouplingDirection::Both,
        };
        let channel = EmbedChannel::new(&channel_name, direction);
        let coupled = evaluate_embed(&host, &child, &[channel], &empty, &PROVIDER_REGISTRY);
        prop_assert_eq!(coupled.kind, EmbedKind::DataCoupled);
        prop_assert!(matches!(coupled.disclosure, EmbedDisclosure::Union { .. }));
        prop_assert_eq!(coupled.host_reducer_level, coupled.envelope_level);
        prop_assert_eq!(
            !coupled.exfiltration_warnings.is_empty(),
            direction.carries_host_data()
        );

        let mut child_with_unknown = child_names;
        child_with_unknown.insert(unknown_cap.clone());
        let child_u = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_with_unknown);
        let mut waived = BTreeSet::new();
        if waive_unknown {
            waived.insert(unknown_cap.clone());
        }
        let eval_u = evaluate_embed(&host, &child_u, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert!(eval_u.unannotated.contains(&unknown_cap));
        if waive_unknown {
            prop_assert!(eval_u.admitted());
        } else {
            prop_assert!(!eval_u.admitted());
            prop_assert!(eval_u.refusals.iter().any(|r| matches!(
                r,
                EmbedRefusal::UnannotatedProviders { names } if names.contains(&unknown_cap)
            )));
        }
    }
}
