//! Cross-module property-based integration tests for `id_store::chain`,
//! `id_store::numeric_registry`, and `id_store::replay_graph` (`Refs #4405`).
//!
//! Validates cross-module invariants across:
//! 1. `chain::{ChainExt, sign, decode}` canonical CBOR sign/decode round-trips,
//!    sequence/backlink enforcement, `MAX_AFTER` / `MAX_KIND_BYTES` / duplicate-`after`
//!    boundaries, and single-bit tamper rejection.
//! 2. `numeric_registry::{NumericNamespacePolicy, NumericRegistry}` kind-mask
//!    precedence before comparator resource-budget checks and `POLICY_VERSION` /
//!    `ALL_KINDS` defaults.
//! 3. `replay_graph::{check_id, ReplayGraph, Trust}` lowercase-hex ID validation
//!    and `Pinned` / `Unpinned` / `Unsigned` / `Invalid` trust classification over
//!    base64-encoded signed `chain::Event` payloads.
//! 4. `ReplayGraph` predecessor-chain verification, `put` idempotence, `expected`
//!    ID mismatch rejection, and redb reopen inventory reconstruction.
//! 5. `ReplayGraph::page` strict lexicographic ordering and exclusive cursor
//!    progression across multi-object pinned sets.

use std::collections::BTreeSet;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey as DalekSigningKey};
use id_core::numeric_value::{BigInt, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue};
use id_store::chain::{
    ChainError, ChainExt, MAX_AFTER, MAX_KIND_BYTES, decode as decode_chain_event,
    sign as sign_chain_event,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use id_store::replay_graph::{PAGE, ReplayGraph, Trust, check_id};
use p2panda_core::{Hash, SigningKey as PandaSigningKey};
use proptest::prelude::*;
use serde::Serialize;
use tempfile::tempdir;

/// Builds a baseline `ChainExt` for arbitrary non-specialized kinds.
fn plain_chain_ext(kind: String, group: Option<Hash>, after: Vec<Hash>) -> ChainExt {
    ChainExt {
        kind,
        group,
        after,
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

/// Exact canonical wire order matching `replay_graph::Envelope`.
#[derive(Serialize)]
struct ReplayEnvelope<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: Option<&'a str>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
}

/// Exact signed message order matching `replay_graph::Envelope::verify`.
#[derive(Serialize)]
struct ReplaySignedMessage<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: Option<&'a str>,
    issuer: &'a str,
    payload: &'a str,
}

/// Encodes a canonical `id.replay.public/v1` envelope, optionally signed.
fn encode_replay_envelope(
    kind: &str,
    previous: Option<&str>,
    payload_bytes: &[u8],
    signer: Option<&DalekSigningKey>,
    corrupt_signature: bool,
) -> Result<Vec<u8>, String> {
    let payload = STANDARD.encode(payload_bytes);
    let (issuer, signature) = if let Some(key) = signer {
        let issuer_hex = hex::encode(key.verifying_key().to_bytes());
        let msg = ReplaySignedMessage {
            schema: "id.replay.public/v1",
            namespace: "public/replays",
            kind,
            previous,
            issuer: &issuer_hex,
            payload: &payload,
        };
        let msg_bytes =
            serde_json::to_vec(&msg).map_err(|err| format!("serialize message: {err}"))?;
        let mut sig_bytes = key.sign(&msg_bytes).to_bytes();
        if corrupt_signature {
            sig_bytes[0] ^= 0xff;
        }
        (Some(issuer_hex), Some(hex::encode(sig_bytes)))
    } else {
        (None, None)
    };

    let envelope = ReplayEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer,
        payload,
        signature,
    };
    serde_json::to_vec(&envelope).map_err(|err| format!("serialize envelope: {err}"))
}

fn arb_plain_kind() -> impl Strategy<Value = String> {
    "custom\\.[a-z0-9_]{1,24}"
}

fn arb_replay_kind() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("run"),
        Just("receipt"),
        Just("artifact"),
        Just("encrypted"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_chain_sign_decode_roundtrip_and_tamper_rejection(
        key_seed in 1u8..=250u8,
        kind in arb_plain_kind(),
        group_bytes in prop::option::of(any::<[u8; 32]>()),
        after_raw in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        body in prop::option::of(prop::collection::vec(any::<u8>(), 0..64)),
        flip_index in any::<usize>(),
    ) {
        let signer = PandaSigningKey::from_bytes(&[key_seed; 32]);
        let group = group_bytes.map(Hash::from_bytes);

        // Deduplicate `after` hashes while preserving deterministic order.
        let mut seen = BTreeSet::new();
        let after: Vec<Hash> = after_raw
            .into_iter()
            .filter(|raw| seen.insert(*raw))
            .map(Hash::from_bytes)
            .collect();

        // Sequence 0 rejects any backlink.
        let bad_seq0 = sign_chain_event(
            &signer,
            0,
            Some(Hash::from_bytes([0xaa; 32])),
            body.as_deref(),
            plain_chain_ext(kind.clone(), group, after.clone()),
        );
        { let __pa = matches!(bad_seq0, Err(ChainError::UnexpectedBacklink)); prop_assert!(__pa); };

        // Sequence 1 rejects missing backlink.
        let bad_seq1 = sign_chain_event(
            &signer,
            1,
            None,
            body.as_deref(),
            plain_chain_ext(kind.clone(), group, after.clone()),
        );
        { let __pa = matches!(bad_seq1, Err(ChainError::MissingBacklink(1))); prop_assert!(__pa); };

        // Valid 2-event chain round-trips cleanly through `chain::decode`.
        let ev0 = match sign_chain_event(
            &signer,
            0,
            None,
            body.as_deref(),
            plain_chain_ext(kind.clone(), group, after.clone()),
        ) {
            Ok(ev) => ev,
            Err(err) => {
                prop_assert!(false, "sign seq 0 failed: {err}");
                return Ok(());
            }
        };
        let decoded0 = match decode_chain_event(&ev0.bytes) {
            Ok(ev) => ev,
            Err(err) => {
                prop_assert!(false, "decode seq 0 failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&decoded0, &ev0);

        let ev1 = match sign_chain_event(
            &signer,
            1,
            Some(ev0.id),
            None,
            plain_chain_ext(kind, group, vec![ev0.id]),
        ) {
            Ok(ev) => ev,
            Err(err) => {
                prop_assert!(false, "sign seq 1 failed: {err}");
                return Ok(());
            }
        };
        let decoded1 = match decode_chain_event(&ev1.bytes) {
            Ok(ev) => ev,
            Err(err) => {
                prop_assert!(false, "decode seq 1 failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&decoded1, &ev1);

        // Single-bit flip in encoded signed header must fail strict decode/signature check.
        let mut tampered = ev0.bytes.clone();
        if !tampered.is_empty() {
            let idx = flip_index % tampered.len();
            tampered[idx] ^= 0x01;
            prop_assert!(decode_chain_event(&tampered).is_err());
        }

        // Validation boundaries: empty kind, overlong kind, duplicate after, too many after.
        let empty_kind = plain_chain_ext(String::new(), None, Vec::new());
        { let __pa = matches!(empty_kind.validate(), Err(ChainError::KindLength(0))); prop_assert!(__pa); };

        let long_kind = plain_chain_ext("a".repeat(MAX_KIND_BYTES + 1), None, Vec::new());
        { let __pa = matches!(
            long_kind.validate(),
            Err(ChainError::KindLength(len)) if len == MAX_KIND_BYTES + 1
        ); prop_assert!(__pa); };

        let dup_hash = Hash::from_bytes([0x11; 32]);
        let dup_after = plain_chain_ext(String::from("custom.dup"), None, vec![dup_hash, dup_hash]);
        { let __pa = matches!(dup_after.validate(), Err(ChainError::DuplicateAfter)); prop_assert!(__pa); };

        let too_many: Vec<Hash> = (0..=MAX_AFTER)
            .map(|i| {
                let mut b = [0u8; 32];
                b[..8].copy_from_slice(&(i as u64).to_be_bytes());
                Hash::from_bytes(b)
            })
            .collect();
        let over_after = plain_chain_ext(String::from("custom.many"), None, too_many);
        { let __pa = matches!(
            over_after.validate(),
            Err(ChainError::TooManyAfter(n)) if n == MAX_AFTER + 1
        ); prop_assert!(__pa); };
    }

    #[test]
    fn prop_numeric_registry_kind_mask_and_magnitude_budget_invariants(
        allowed_kinds in 0u8..=ALL_KINDS,
        max_magnitude_bytes in 1usize..=12usize,
        negative in any::<bool>(),
        mag_len in 1usize..=16usize,
        lead_byte in 1u8..=255u8,
        fill_byte in any::<u8>(),
    ) {
        let ordered = NumericNamespacePolicy::ordered();
        prop_assert_eq!(ordered.version, POLICY_VERSION);
        prop_assert_eq!(ordered.allowed_kinds, ALL_KINDS);

        let policy = NumericNamespacePolicy::with_limits(
            allowed_kinds,
            NumericLimits {
                max_magnitude_bytes,
            },
        );
        let registry = NumericRegistry::new(policy);
        prop_assert_eq!(registry.policy(), policy);

        let mut mag = vec![fill_byte; mag_len];
        mag[0] = lead_byte; // Guarantees exact minimal big-endian byte length `mag_len`.
        let int_val = NumericValue::integer(BigInt::from_be_magnitude(negative, &mag));
        let int_allowed = (allowed_kinds & (1 << KIND_INTEGER)) != 0;

        match registry.admit(int_val.clone()) {
            Ok(admitted) => {
                prop_assert!(int_allowed);
                prop_assert!(mag_len <= max_magnitude_bytes);
                prop_assert_eq!(admitted.value(), &int_val);
            }
            Err(NumericRegistryError::KindNotAllowed { kind }) => {
                prop_assert!(!int_allowed);
                prop_assert_eq!(kind, KIND_INTEGER);
                prop_assert_eq!(
                    NumericRegistryError::KindNotAllowed { kind }.code(),
                    "kind_not_allowed"
                );
            }
            Err(err @ NumericRegistryError::Numeric(_)) => {
                // Kind check must occur before comparator budget checks.
                prop_assert!(int_allowed);
                prop_assert!(mag_len > max_magnitude_bytes);
                prop_assert_eq!(err.code(), "resource_limit");
            }
        }

        // Verify decimal kind-mask gating independently.
        let dec_val = NumericValue::decimal(&BigInt::from_i64(42), &BigInt::zero());
        let dec_allowed = (allowed_kinds & (1 << KIND_DECIMAL)) != 0;
        let dec_res = registry.admit(dec_val);
        if dec_allowed {
            prop_assert!(dec_res.is_ok());
        } else {
            prop_assert_eq!(
                dec_res,
                Err(NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL })
            );
        }
    }

    #[test]
    fn prop_replay_graph_check_id_hex_boundaries_and_signed_vs_unsigned_trust(
        id_bytes in any::<[u8; 32]>(),
        pinned_seed in 1u8..=120u8,
        unpinned_seed in 121u8..=240u8,
        replay_kind in arb_replay_kind(),
        body in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let lower_hex = hex::encode(id_bytes);
        prop_assert!(check_id(&lower_hex).is_ok());
        // Shortened or extended IDs fail.
        prop_assert!(check_id(&lower_hex[..63]).is_err());
        { let __pa = check_id(&format!("{lower_hex}0")).is_err(); prop_assert!(__pa); };
        // Any uppercase hex digit fails canonical ID check.
        let upper_hex = lower_hex.to_ascii_uppercase();
        if upper_hex != lower_hex {
            prop_assert!(check_id(&upper_hex).is_err());
        }

        let pinned_key = DalekSigningKey::from_bytes(&[pinned_seed; 32]);
        let unpinned_key = DalekSigningKey::from_bytes(&[unpinned_seed; 32]);
        let pinned_hex = hex::encode(pinned_key.verifying_key().to_bytes());

        // Embed a real signed chain::Event inside the replay payload.
        let panda_signer = PandaSigningKey::from_bytes(&[pinned_seed; 32]);
        let chain_ev = match sign_chain_event(
            &panda_signer,
            0,
            None,
            Some(&body),
            plain_chain_ext(String::from("custom.replay_payload"), None, Vec::new()),
        ) {
            Ok(ev) => ev,
            Err(err) => {
                prop_assert!(false, "chain sign failed: {err}");
                return Ok(());
            }
        };

        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let graph = match ReplayGraph::open(dir.path(), &[pinned_hex]) {
            Ok(g) => g,
            Err(err) => {
                prop_assert!(false, "ReplayGraph::open failed: {err}");
                return Ok(());
            }
        };

        // 1. Pinned signed envelope.
        let pinned_bytes = match encode_replay_envelope(
            replay_kind,
            None,
            &chain_ev.bytes,
            Some(&pinned_key),
            false,
        ) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "{err}");
                return Ok(());
            }
        };
        let ev_pinned = match graph.put(&pinned_bytes, None) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "put pinned failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(ev_pinned.trust, Trust::Pinned);
        prop_assert_eq!(ev_pinned.size, pinned_bytes.len());
        prop_assert_eq!(graph.contains(&ev_pinned.id).ok(), Some(true));
        let fetched = graph.get(&ev_pinned.id, false).ok();
        prop_assert!(fetched.is_some());
        if let Some((meta, raw)) = fetched {
            prop_assert_eq!(meta.trust, Trust::Pinned);
            prop_assert_eq!(raw, pinned_bytes);
        }

        // 2. Unpinned signed envelope: quarantined unless include_untrusted == true.
        let unpinned_bytes = match encode_replay_envelope(
            replay_kind,
            None,
            &chain_ev.bytes,
            Some(&unpinned_key),
            false,
        ) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "{err}");
                return Ok(());
            }
        };
        let ev_unpinned = match graph.put(&unpinned_bytes, None) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "put unpinned failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(ev_unpinned.trust, Trust::Unpinned);
        prop_assert!(graph.get(&ev_unpinned.id, false).is_err());
        prop_assert!(graph.get(&ev_unpinned.id, true).is_ok());

        // 3. Unsigned envelope.
        let unsigned_bytes = match encode_replay_envelope(
            replay_kind,
            None,
            &chain_ev.bytes,
            None,
            false,
        ) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "{err}");
                return Ok(());
            }
        };
        let ev_unsigned = match graph.put(&unsigned_bytes, None) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "put unsigned failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(ev_unsigned.trust, Trust::Unsigned);
        prop_assert!(graph.get(&ev_unsigned.id, false).is_err());
        prop_assert!(graph.get(&ev_unsigned.id, true).is_ok());

        // 4. Invalid signature envelope.
        let invalid_bytes = match encode_replay_envelope(
            replay_kind,
            None,
            &chain_ev.bytes,
            Some(&pinned_key),
            true,
        ) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "{err}");
                return Ok(());
            }
        };
        let ev_invalid = match graph.put(&invalid_bytes, None) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "put invalid failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(ev_invalid.trust, Trust::Invalid);
        prop_assert!(graph.get(&ev_invalid.id, false).is_err());
        prop_assert!(graph.get(&ev_invalid.id, true).is_ok());

        // Default page lists only pinned entries; untrusted page lists all 4.
        let pinned_page = graph.page(None, false).ok().unwrap_or_default();
        let all_page = graph.page(None, true).ok().unwrap_or_default();
        prop_assert_eq!(pinned_page, vec![ev_pinned.id.clone()]);
        prop_assert_eq!(all_page.len(), 4);
    }

    #[test]
    fn prop_replay_graph_predecessor_chain_idempotence_and_reopen_parity(
        key_seed in 1u8..=250u8,
        val_i64 in any::<i64>(),
        extra_byte in any::<u8>(),
    ) {
        // Admit a numeric key first, then embed its bytes alongside a chain event in ReplayGraph.
        let registry = NumericRegistry::new(NumericNamespacePolicy::ordered());
        let admitted = match registry.admit(NumericValue::integer(BigInt::from_i64(val_i64))) {
            Ok(k) => k,
            Err(err) => {
                prop_assert!(false, "numeric admit failed: {err}");
                return Ok(());
            }
        };
        let payload_root = format!("{:?}", admitted.value()).into_bytes();
        let mut payload_child = payload_root.clone();
        payload_child.push(extra_byte);

        let key = DalekSigningKey::from_bytes(&[key_seed; 32]);
        let pin = hex::encode(key.verifying_key().to_bytes());
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };

        let root_bytes = match encode_replay_envelope("run", None, &payload_root, Some(&key), false) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "{err}");
                return Ok(());
            }
        };

        let (root_id, child_id) = {
            let graph = match ReplayGraph::open(dir.path(), std::slice::from_ref(&pin)) {
                Ok(g) => g,
                Err(err) => {
                    prop_assert!(false, "open 1 failed: {err}");
                    return Ok(());
                }
            };

            // Wrong expected ID is refused before write.
            let wrong_id = hex::encode([0x00u8; 32]);
            prop_assert!(graph.put(&root_bytes, Some(&wrong_id)).is_err());

            let root_ev = match graph.put(&root_bytes, None) {
                Ok(e) => e,
                Err(err) => {
                    prop_assert!(false, "put root failed: {err}");
                    return Ok(());
                }
            };
            // Duplicate put is idempotent.
            let root_dup = match graph.put(&root_bytes, Some(&root_ev.id)) {
                Ok(e) => e,
                Err(err) => {
                    prop_assert!(false, "dup put root failed: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(root_dup.id, root_ev.id.clone());
            prop_assert_eq!(root_dup.trust, Trust::Pinned);

            let child_bytes = match encode_replay_envelope(
                "receipt",
                Some(&root_ev.id),
                &payload_child,
                Some(&key),
                false,
            ) {
                Ok(b) => b,
                Err(err) => {
                    prop_assert!(false, "{err}");
                    return Ok(());
                }
            };
            let child_ev = match graph.put(&child_bytes, None) {
                Ok(e) => e,
                Err(err) => {
                    prop_assert!(false, "put child failed: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(child_ev.trust, Trust::Pinned);
            prop_assert!(graph.predecessor(&root_ev.id).ok().flatten().is_none());
            prop_assert!(graph.predecessor(&child_ev.id).ok().flatten().is_some());
            (root_ev.id, child_ev.id)
        };

        // Reopen database and verify inventory + predecessor parity.
        let reopened = match ReplayGraph::open(dir.path(), &[pin]) {
            Ok(g) => g,
            Err(err) => {
                prop_assert!(false, "open 2 failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(reopened.contains(&root_id).ok(), Some(true));
        prop_assert_eq!(reopened.contains(&child_id).ok(), Some(true));
        prop_assert!(reopened.predecessor(&root_id).ok().flatten().is_none());
        prop_assert!(reopened.predecessor(&child_id).ok().flatten().is_some());
    }

    #[test]
    fn prop_replay_graph_pagination_lexicographic_order_and_exclusive_cursor(
        key_seed in 1u8..=250u8,
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..24), 2..=8),
    ) {
        let key = DalekSigningKey::from_bytes(&[key_seed; 32]);
        let pin = hex::encode(key.verifying_key().to_bytes());
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let graph = match ReplayGraph::open(dir.path(), &[pin]) {
            Ok(g) => g,
            Err(err) => {
                prop_assert!(false, "open failed: {err}");
                return Ok(());
            }
        };

        let mut expected_ids = BTreeSet::new();
        for (idx, payload) in payloads.iter().enumerate() {
            let mut tagged = vec![idx as u8];
            tagged.extend_from_slice(payload);
            let env = match encode_replay_envelope("artifact", None, &tagged, Some(&key), false) {
                Ok(b) => b,
                Err(err) => {
                    prop_assert!(false, "{err}");
                    return Ok(());
                }
            };
            let ev = match graph.put(&env, None) {
                Ok(e) => e,
                Err(err) => {
                    prop_assert!(false, "put failed: {err}");
                    return Ok(());
                }
            };
            expected_ids.insert(ev.id);
        }

        // Walk page(None, false), then test exclusive cursor from every returned ID.
        let page = match graph.page(None, false) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "page failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(page.len() <= PAGE);
        let expected_vec: Vec<String> = expected_ids.iter().cloned().collect();
        prop_assert_eq!(&page, &expected_vec);

        for (i, cursor) in page.iter().enumerate() {
            let tail = match graph.page(Some(cursor.as_str()), false) {
                Ok(t) => t,
                Err(err) => {
                    prop_assert!(false, "cursor page failed: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(tail, page[i + 1..].to_vec());
        }
    }
}
