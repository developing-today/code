//! Property-based tests for `ceiling_audit` and `platform_declaration` invariants.
//!
//! Covers:
//! - `audit_default_registry` and `audit_default_registry_with_purity_ceiling`
//!   monotonicity: tightening `max_default_purity` never decreases purity findings,
//!   and `effective_default_purity_level()` upper-bounds every `in_default_ceiling()`
//!   entry's `min_purity_level`.
//! - `PlatformDeclaration` (`gemini_platform_declaration`, `roc_world_platform_declaration`)
//!   canonical byte determinism, expiry semantics (`is_expired_at`), and
//!   `SignedPlatformDeclaration` Ed25519 signature verification, tamper rejection,
//!   and forward-only epoch monotonicity.
//!
//! Run tag: `014629z` (`Refs #4403`, `Refs #25105`).

use ed25519_dalek::SigningKey;
use id_caps::ceiling_audit::{
    audit_default_registry, audit_default_registry_with_purity_ceiling,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PlatformRefusal, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration,
};
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::Pure),
        Just(PurityLevel::ReadOnly),
        Just(PurityLevel::Effectful),
        Just(PurityLevel::Network),
    ]
}

proptest! {
    /// Every entry in `audit_default_registry().in_default_ceiling()` has
    /// `min_purity_level <= effective_default_purity_level()`, and lowering
    /// `max_default_purity` monotonically increases (or preserves) purity findings.
    #[test]
    fn ceiling_audit_purity_monotonicity(
        p1 in arb_purity_level(),
        p2 in arb_purity_level(),
    ) {
        let base = audit_default_registry();
        let eff = base.effective_default_purity_level();
        for entry in base.in_default_ceiling() {
            prop_assert!(entry.in_default_ceiling);
            prop_assert!(entry.min_purity_level <= eff);
        }

        let (lo, hi) = if p1 <= p2 { (p1, p2) } else { (p2, p1) };
        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        let count_lo = audit_lo.purity_findings().count();
        let count_hi = audit_hi.purity_findings().count();
        prop_assert!(count_lo >= count_hi);

        for finding in audit_lo.purity_findings() {
            prop_assert!(finding.is_purity_finding());
        }
    }

    /// `SignedPlatformDeclaration` for both `gemini` and `roc-world` platforms
    /// verifies cleanly, rejects single-bit signature tampering, enforces strictly
    /// forward epochs, and respects `is_expired_at` boundaries.
    #[test]
    fn platform_declaration_sign_verify_tamper_and_epoch(
        use_gemini in any::<bool>(),
        seed in prop::array::uniform32(any::<u8>()),
        epoch in 2_u64..100_000_u64,
        issued_at in 1_700_000_000_u64..1_800_000_000_u64,
        ttl in 1_u64..86_400_u64,
        flip_idx in 0_usize..64_usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let mut decl = if use_gemini {
            gemini_platform_declaration(identity, epoch, issued_at)
        } else {
            roc_world_platform_declaration(identity, epoch, issued_at)
        };
        let expires_at = issued_at.saturating_add(ttl);
        decl.expires_at = Some(expires_at);

        // Expiry boundary: not expired before `expires_at`, expired at `expires_at`.
        prop_assert!(!decl.is_expired_at(expires_at.saturating_sub(1)));
        prop_assert!(decl.is_expired_at(expires_at));
        prop_assert!(decl.is_expired_at(expires_at.saturating_add(1)));

        // Canonical bytes and digest are deterministic.
        let bytes1 = decl.canonical_bytes();
        let bytes2 = decl.canonical_bytes();
        prop_assert_eq!(bytes1, bytes2);
        let digest = decl.digest();
        prop_assert!(!digest.is_empty());

        let signed = SignedPlatformDeclaration::sign(decl, &key);
        prop_assert_eq!(signed.digest(), digest);
        prop_assert_eq!(signed.verify_signature(), Ok(()));
        prop_assert_eq!(signed.verify_and_validate(Some(epoch.saturating_sub(1))), Ok(()));

        // Equal or higher previous epoch must be refused.
        let stale = signed.verify_and_validate(Some(epoch));
        prop_assert!(matches!(stale, Err(PlatformRefusal::EpochNotForward { .. })));

        // Single-bit signature flip must fail verification.
        let mut tampered = signed;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert!(tampered.verify_signature().is_err());
    }
}
