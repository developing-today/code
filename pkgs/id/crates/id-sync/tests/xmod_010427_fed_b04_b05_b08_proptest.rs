//! Cross-module property-based tests coupling:
//! - `id_sync::federation::slices::b04_signature_suites`
//! - `id_sync::federation::slices::b05_signer_binding`
//! - `id_sync::federation::slices::b08_sync_scope`
//!
//! Verifies canonical CBOR suite verification (`b04::SuiteRegistry`) coupled to
//! bound signer verification (`b05::BindingRegistry` / `verify_bound_signature`)
//! and `b08::SyncScopeConfig` exclusion/crossing rules (including fail-closed
//! suite disallowance, retired identity rejection, and tombstone vs. content
//! handling).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, key_fingerprint, verify_bound_signature,
};
use id_sync::federation::slices::b08_sync_scope::{
    Crossing, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, crossing, exclusion,
    within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn cbor_key_cmp(a: &(Value, Value), b: &(Value, Value)) -> std::cmp::Ordering {
    match (&a.0, &b.0) {
        (Value::Text(sa), Value::Text(sb)) => sa.len().cmp(&sb.len()).then_with(|| sa.cmp(sb)),
        _ => std::cmp::Ordering::Equal,
    }
}

fn build_signed_cbor_envelope(
    key: &SigningKey,
    key_id: &str,
    event_id: &[u8; 32],
    object_id: &[u8; 32],
    payload_digest: &[u8; 32],
    payload_len: u64,
    issued_at: u64,
    scope: &str,
) -> (Vec<u8>, Vec<u8>, [u8; 64]) {
    let mut entries = vec![
        (
            Value::Text("suite".to_owned()),
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
        ),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(key_id.to_owned()),
        ),
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(payload_digest.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
    ];
    entries.sort_by(cbor_key_cmp);
    let body_bytes = encode_canonical(&Value::Map(entries.clone())).expect("encode body");
    let preimage = signing_preimage(&body_bytes);
    let sig = key.sign(&preimage).to_bytes();

    entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_vec()),
    ));
    entries.sort_by(cbor_key_cmp);
    let env_bytes = encode_canonical(&Value::Map(entries)).expect("encode envelope");
    (body_bytes, env_bytes, sig)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A canonical CBOR envelope verified by `b04::SuiteRegistry::v1()` and
    /// bound in `b05::BindingRegistry` authorizes `b08::crossing` for a
    /// matching live `ScopedRecord`; disallowing the suite or retiring the
    /// identity fails closed and withholds crossing even for `FullyTrusted`.
    #[test]
    fn b04_b05_verification_controls_b08_crossing_and_fails_closed(
        seed in 1u8..=200,
        event_id in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        payload_len in 1u64..4096,
        issued_at in 1_000u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let pk = key.verifying_key().to_bytes();
        let scope = "sync/alpha";
        let (body_bytes, env_bytes, sig) = build_signed_cbor_envelope(
            &key,
            "k1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            scope,
        );

        let v1 = SuiteRegistry::v1();
        let verified_env = v1.verify(&env_bytes, &pk).expect("v1 verifies envelope");
        prop_assert_eq!(verified_env.suite, SUITE_ED25519_DET_CBOR_V1);

        // Disallowing suite fails closed with DisallowedSuite.
        let empty_registry = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty_registry.verify(&env_bytes, &pk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Bind identity in b05 and verify bound signature over the same preimage.
        let mut bindings = BindingRegistry::new();
        bindings.bind("node-alpha", pk).expect("bind succeeds");
        let preimage = signing_preimage(&body_bytes);
        let id = verify_bound_signature(&bindings, "node-alpha", &pk, &preimage, &sig)
            .expect("bound signature verifies");
        prop_assert_eq!(id.identity, "node-alpha");
        prop_assert_eq!(id.key_fingerprint, key_fingerprint(&pk));

        let cfg = SyncScopeConfig::new(scope, "tenant-a").with_retention(600);
        let rec = ScopedRecord::live("rec-1", scope, "tenant-a", "sha256:abc", issued_at);
        let mut ops = BTreeSet::new();
        ops.insert(Operation::AcceptData);
        let policy = PeerPolicy {
            peer_id: "node-alpha".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: ops,
            relay_granted: false,
            scope: scope.to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        prop_assert_eq!(exclusion(&rec, ObjectKind::Content, &cfg, issued_at + 10), None);
        prop_assert_eq!(
            crossing(
                &rec,
                ObjectKind::Content,
                &cfg,
                Some(&policy),
                Direction::Inbound,
                &GateEvidence::all_pass(),
                issued_at + 10,
            ),
            Crossing::Cross
        );

        // Retiring the identity causes b05 verification to fail with UnknownIdentity,
        // and failing GateEvidence withholds b08 crossing even for FullyTrusted.
        prop_assert_eq!(bindings.retire_identity("node-alpha"), 1);
        // Production verify_bound_signature resolves the KEY's binding first
        // (b05:231); retiring the identity unbinds the key, so the failure is
        // UnboundKey, not UnknownIdentity.
        prop_assert_eq!(
            verify_bound_signature(&bindings, "node-alpha", &pk, &preimage, &sig),
            Err(BindingError::UnboundKey { key_fingerprint: key_fingerprint(&pk) })
        );
        let failed_gate = GateEvidence {
            signer_authorized: false,
            ..GateEvidence::all_pass()
        };
        prop_assert!(matches!(
            crossing(
                &rec,
                ObjectKind::Content,
                &cfg,
                Some(&policy),
                Direction::Inbound,
                &failed_gate,
                issued_at + 10,
            ),
            Crossing::Withhold(_)
        ));
    }

    /// `b08::exclusion` enforces strict precedence (`OutsideScope` >
    /// `TenantBoundary` > `NotAuthorized` > `DeletedByPolicy` > `ExpiredRetention`),
    /// allows `ObjectKind::Tombstone` on tombstones while excluding `Content`,
    /// and `within_capacity` caps the returned slice at `config.capacity`.
    #[test]
    fn b08_exclusion_precedence_tombstones_and_capacity_bounds(
        admitted_at in 1_000u64..10_000,
        retention in 10u64..500,
        cap in 1usize..6,
        count in 1usize..12,
    ) {
        let cfg = SyncScopeConfig::new("scope/a", "tenant-1")
            .with_retention(retention)
            .with_capacity(cap);

        let tomb = ScopedRecord::tombstone("r-tomb", "scope/a", "tenant-1", admitted_at);
        prop_assert!(tomb.is_tombstone());
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &cfg, admitted_at + 1),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Tombstone, &cfg, admitted_at + 1),
            None
        );

        // Expired retention on live record.
        let live = ScopedRecord::live("r-live", "scope/a", "tenant-1", "d1", admitted_at);
        prop_assert_eq!(
            exclusion(&live, ObjectKind::Content, &cfg, admitted_at + retention + 1),
            Some(Exclusion::ExpiredRetention)
        );

        // OutsideScope takes precedence over TenantBoundary and ExpiredRetention.
        let wrong_both = ScopedRecord::live("r-bad", "scope/other", "tenant-other", "d2", admitted_at);
        prop_assert_eq!(
            exclusion(&wrong_both, ObjectKind::Content, &cfg, admitted_at + retention + 1),
            Some(Exclusion::OutsideScope)
        );

        // Capacity bound on eligible records.
        let records: Vec<ScopedRecord> = (0..count)
            .map(|i| ScopedRecord::live(format!("rec-{i:02}"), "scope/a", "tenant-1", "d", admitted_at))
            .collect();
        let (kept, overflow) = within_capacity(&records, &cfg, admitted_at + 1);
        prop_assert!(kept.len() <= cap);
        prop_assert_eq!(kept.len() + overflow.len(), count);
    }
}
