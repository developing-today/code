//! Property-based tests for `platform_declaration` and `portal` invariants.
//!
//! Run tag: `224100z` | Refs #4403, Refs #25105.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PlatformRefusal, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PortalGrantState,
    PortalGrants, PortalRateWindow, PortalRefusal, audit_for_refusal, audit_for_send,
    check_portal_message,
};
use proptest::prelude::*;

fn arb_world() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn platform_declaration_sign_verify_and_epoch_monotonicity(
        key_seed in any::<[u8; 32]>(),
        epoch in 1u64..10_000u64,
        issued_at in 1_000_000u64..2_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let id = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let gem = gemini_platform_declaration(id, epoch, issued_at);
        let roc = roc_world_platform_declaration(id, epoch, issued_at);

        // Distinct platforms never collide on content-addressed digest.
        prop_assert_ne!(gem.digest(), roc.digest());
        prop_assert_eq!(gem.digest().len(), 64);
        prop_assert_eq!(roc.digest().len(), 64);

        let signed_gem = SignedPlatformDeclaration::sign(gem, &key);
        prop_assert_eq!(signed_gem.verify_and_validate(None), Ok(()));
        prop_assert_eq!(signed_gem.verify_and_validate(Some(epoch - 1)), Ok(()));

        // Non-advancing epoch is refused with EpochNotForward.
        prop_assert_eq!(
            signed_gem.verify_and_validate(Some(epoch)),
            Err(PlatformRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Tampering with signature fails verification.
        let mut tampered = signed_gem;
        tampered.signature[0] ^= 0xff;
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));
    }

    #[test]
    fn portal_mutual_grants_bounds_and_rate_window_invariants(
        world_a in arb_world(),
        world_b in arb_world(),
        msg_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 256),
        start_ms in 1_000u64..1_000_000u64,
    ) {
        prop_assume!(world_a != world_b);

        let mut grants_a = PortalGrants::new();
        let mut grants_b = PortalGrants::new();

        // Off-by-default: sender not granted refuses first.
        prop_assert_eq!(
            check_portal_message(&grants_a, &grants_b, &world_a, &world_b, 16),
            Err(PortalRefusal::SenderNotGranted {
                peer: world_b.clone(),
            })
        );

        // Self-send is always refused.
        grants_a.grant(&world_a);
        prop_assert!(check_portal_message(&grants_a, &grants_a, &world_a, &world_a, 16).is_err());

        // One-sided grant still refuses as PeerNotGranted.
        grants_a.grant(&world_b);
        prop_assert_eq!(grants_a.state(&world_b), Some(PortalGrantState::Granted));
        prop_assert_eq!(
            check_portal_message(&grants_a, &grants_b, &world_a, &world_b, 16),
            Err(PortalRefusal::PeerNotGranted {
                peer: world_a.clone(),
            })
        );

        // Mutual grant admits up to MAX_PORTAL_MESSAGE_BYTES and refuses larger.
        grants_b.grant(&world_a);
        let check = check_portal_message(&grants_a, &grants_b, &world_a, &world_b, msg_bytes);
        if msg_bytes <= MAX_PORTAL_MESSAGE_BYTES {
            prop_assert_eq!(check, Ok(()));
            let audit = audit_for_send(&world_a, &world_b, msg_bytes);
            prop_assert_eq!(audit.from_world.as_str(), world_a.as_str());
        } else {
            let expected = PortalRefusal::MessageTooLarge {
                bytes: msg_bytes,
                max: MAX_PORTAL_MESSAGE_BYTES,
            };
            prop_assert_eq!(check, Err(expected.clone()));
            let audit = audit_for_refusal(&world_a, &world_b, &expected);
            prop_assert_eq!(audit.refusal_code, Some(expected.code()));
        }

        // Revoking sender distinguishes SenderRevoked from SenderNotGranted.
        prop_assert!(grants_a.revoke(&world_b));
        prop_assert!(!grants_a.revoke(&world_b));
        prop_assert_eq!(
            check_portal_message(&grants_a, &grants_b, &world_a, &world_b, 16),
            Err(PortalRefusal::SenderRevoked {
                peer: world_b,
            })
        );

        // PortalRateWindow admits exactly PORTAL_RATE_LIMIT messages per window, then resets.
        let mut window = PortalRateWindow::new();
        for _ in 0..PORTAL_RATE_LIMIT {
            prop_assert_eq!(window.admit(start_ms), Ok(()));
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        prop_assert_eq!(
            window.admit(start_ms),
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        prop_assert_eq!(window.admit(start_ms.saturating_add(PORTAL_RATE_WINDOW_MS)), Ok(()));
        prop_assert_eq!(window.admitted(), 1);
    }
}
