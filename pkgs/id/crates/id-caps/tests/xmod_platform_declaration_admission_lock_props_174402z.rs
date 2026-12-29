#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `platform_declaration` and `admission_lock` (`id-caps`, 174402z).
//! Refs #4403, #25105.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn hex_of_32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

proptest! {
    #[test]
    fn platform_declaration_sign_verify_and_forward_epoch(
        seed in any::<[u8; 32]>(),
        epoch in 1u64..=1_000_000u64,
        issued_at in 1u64..=10_000_000u64,
        ttl in 1u64..=100_000u64,
        use_roc in any::<bool>(),
    ) {
        let sk = key_from_seed(seed);
        let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());
        let mut decl = if use_roc {
            roc_world_platform_declaration(id, epoch, issued_at)
        } else {
            gemini_platform_declaration(id, epoch, issued_at)
        };
        decl.expires_at = Some(issued_at.saturating_add(ttl));

        // Canonical bytes and digest are deterministic and 64 lowercase hex chars.
        let c1 = decl.canonical_bytes();
        let c2 = decl.canonical_bytes();
        prop_assert_eq!(c1, c2);
        let d = decl.digest();
        prop_assert_eq!(d.len(), 64);
        prop_assert!(d.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')), "matches assertion failed");

        // Expiry boundary: not expired before expires_at, expired at/after expires_at.
        let exp = decl.expires_at.unwrap();
        prop_assert!(!decl.is_expired_at(issued_at));
        prop_assert!(!decl.is_expired_at(exp - 1));
        prop_assert!(decl.is_expired_at(exp));

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &sk);
        prop_assert_eq!(signed.digest(), d);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch - 1)).is_ok());

        // Non-forward epoch is rejected.
        let err = signed.verify_and_validate(Some(epoch)).unwrap_err();
        prop_assert_eq!(err.clone(), PlatformRefusal::EpochNotForward { previous: epoch, offered: epoch });
        prop_assert_eq!(err.code(), "epoch_not_forward");

        // Tampering signature fails verification.
        let mut tampered = signed;
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));
    }

    #[test]
    fn platform_declaration_rejects_bad_format_expiry_and_extensions(
        seed in any::<[u8; 32]>(),
        bad_fmt in 2u32..=100u32,
        issued_at in 10u64..=10_000u64,
    ) {
        let sk = key_from_seed(seed);
        let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());

        let mut bad_format_decl = gemini_platform_declaration(id, 1, issued_at);
        bad_format_decl.format_version = bad_fmt;
        prop_assert_eq!(
            validate_platform_declaration(&bad_format_decl, None),
            Err(PlatformRefusal::UnsupportedFormat(bad_fmt))
        );

        let mut bad_expiry = gemini_platform_declaration(id, 1, issued_at);
        bad_expiry.expires_at = Some(issued_at);
        prop_assert_eq!(
            validate_platform_declaration(&bad_expiry, None),
            Err(PlatformRefusal::ExpiryNotAfterIssue)
        );

        let mut bad_ext = gemini_platform_declaration(id, 1, issued_at);
        bad_ext.reserved_extensions.pop();
        prop_assert_eq!(
            validate_platform_declaration(&bad_ext, None),
            Err(PlatformRefusal::ReservedExtensionsMismatch)
        );
        prop_assert_eq!(PLATFORM_FORMAT_VERSION, 1);
        prop_assert!(!RESERVED_EXTENSIONS.is_empty());
    }

    #[test]
    fn admission_lock_hex_key_roundtrip_and_malformed_rejection(
        bytes in any::<[u8; 32]>(),
        bad_len in 0usize..64usize,
    ) {
        let hex = hex_of_32(&bytes);
        prop_assert_eq!(decode_key_hex(&hex), Some(bytes));
        prop_assert_eq!(decode_key_hex(&hex.to_uppercase()), Some(bytes));
        prop_assert_eq!(decode_key_hex(&hex[..bad_len]), None);
    }

    #[test]
    fn admission_lock_verb_bijection_and_eval_invariants(
        agent in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        role_name in "[a-z][a-z0-9_]{0,15}",
        tag_name in "[a-z][a-z0-9_]{0,15}",
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
    ) {
        for v in Verb::ALL {
            prop_assert_eq!(Verb::from_name(v.name()), Some(v));
            prop_assert_eq!(v.to_string(), v.name());
            prop_assert!(!v.scope().is_empty());
        }
        prop_assert_eq!(Verb::from_name("unknown_verb"), None);
        prop_assert_eq!(scope_by_name("join"), Some(WorldScopes::JOIN));
        prop_assert_eq!(scope_by_name("nonexistent_scope"), None);

        let mut roles = BTreeSet::new();
        if has_role {
            roles.insert(role_name.clone());
        }
        let mut tags = BTreeSet::new();
        if has_tag {
            tags.insert(tag_name.clone());
        }
        let facts = AdmissionFacts {
            agent,
            keys: BTreeSet::from([agent]),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: Some(WorldScopes::JOIN),
        };

        let expr = LockExpr::AllOf(vec![
            LockExpr::Role(role_name.clone()),
            LockExpr::Not(Box::new(LockExpr::Tag(tag_name.clone()))),
        ]);
        prop_assert!(validate_lock(&expr).is_ok());
        prop_assert!(validate_stored_lock(&expr).is_ok());
        let decision = evaluate(&expr, &facts, &NoLocks);
        prop_assert_eq!(decision.admitted, has_role && !has_tag);

        let key_expr = LockExpr::Key(hex_of_32(&other));
        prop_assert!(validate_lock(&key_expr).is_ok());
        prop_assert_eq!(evaluate(&key_expr, &facts, &NoLocks).admitted, agent == other);
    }

    #[test]
    fn admission_lock_validation_limits_and_negation_rules(
        extra_nodes in 1usize..=8usize,
    ) {
        // Negated presented facts (Scope, Lock) are forbidden.
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let target = LockRef {
            domain: "room:stage".to_owned(),
            verb: Verb::Speak,
        };
        let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(target.clone())));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));

        // Exceeding MAX_LOCK_NODES is refused.
        let children = vec![LockExpr::Const(true); MAX_LOCK_NODES + extra_nodes];
        let wide = LockExpr::AllOf(children);
        prop_assert!(wide.node_count() > MAX_LOCK_NODES);
        prop_assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));

        // Exceeding MAX_LOCK_DEPTH is refused.
        let mut deep = LockExpr::Const(true);
        for _ in 0..=MAX_LOCK_DEPTH {
            deep = LockExpr::AllOf(vec![deep]);
        }
        prop_assert!(deep.depth() > MAX_LOCK_DEPTH);
        prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

        // Direct self-cycle in validate_references is refused.
        let mut map = BTreeMap::new();
        map.insert(target.clone(), LockExpr::Lock(target.clone()));
        prop_assert_eq!(
            validate_references(&target, &LockExpr::Lock(target.clone()), &map),
            Err(LockError::Cycle(target))
        );

        // Oversized lock doc is rejected before TOML parsing.
        let big_doc = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&big_doc), Err(LockError::TooLarge));

        // Overlong name is rejected.
        let long_name = "a".repeat(MAX_NAME_BYTES + 1);
        prop_assert_eq!(validate_lock(&LockExpr::Role(long_name)), Err(LockError::BadName));
        prop_assert!(MAX_INDIRECT_HOPS >= 1);
    }
}
