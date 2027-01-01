//! Round-2 property-based audit tests for [`id_sync::announcement`].
//!
//! Focuses on complementary invariants beyond basic sign/verify round-trips:
//! - Multi-byte UTF-8 char-cap vs. CBOR packet-budget enforcement
//! - Canonical CBOR omission and exact byte-delta of optional `facts_hash`
//! - Full `u64` expiry and clock-skew boundaries in `validate_at` / `verify_at`
//! - CBOR wire corruption, truncation, trailing bytes, and byte-string lengths
//! - Relay URL host/scheme validation matrix
//! - Strict `deny_unknown_fields` across `Subject`, `Announcement`, and `SignedAnnouncement`
//! - Algebraic partial-order laws for `Announcement::accepts_after`

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_RELAY_CHARS, MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

fn arb_safe_ascii(max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 0..=max_len)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect::<String>())
}

fn arb_valid_relay_opt() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        (
            prop_oneof![Just("https"), Just("http"), Just("wss"), Just("iroh")],
            "[a-z][a-z0-9]{1,10}",
            prop_oneof![Just("example.net"), Just("relay.local"), Just("sync.test")],
            prop_oneof![
                Just(""),
                Just(":8443"),
                Just("/v1/relay"),
                Just("/r?x=1#top")
            ],
        )
            .prop_map(|(scheme, sub, domain, suffix)| {
                Some(format!("{scheme}://{sub}.{domain}{suffix}"))
            }),
    ]
}

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), arb_valid_relay_opt())
            .prop_map(|(node_id, relay)| { Subject::Endpoint { node_id, relay } }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn arb_valid_key_and_announcement() -> impl Strategy<Value = (SigningKey, Announcement)> {
    (
        any::<[u8; 32]>(),
        arb_safe_ascii(24),
        arb_safe_ascii(48),
        arb_subject(),
        arb_occupancy(),
        proptest::collection::vec(arb_safe_ascii(12), 0..=4),
        arb_visibility(),
        0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS),
        1_u64..=MAX_LIFETIME_SECONDS,
        any::<u64>(),
        any::<Option<[u8; 32]>>(),
    )
        .prop_map(
            |(
                secret,
                name,
                description,
                subject,
                occupancy,
                tags,
                visibility,
                issued_at,
                lifetime,
                seq,
                facts_hash,
            )| {
                let key = SigningKey::from_bytes(&secret);
                let ann = Announcement {
                    world_id: key.verifying_key().to_bytes(),
                    name,
                    description,
                    subject,
                    occupancy,
                    tags,
                    visibility,
                    issued_at,
                    expires_at: issued_at + lifetime,
                    seq,
                    facts_hash,
                };
                (key, ann)
            },
        )
}

fn make_minimal_announcement(key: &SigningKey) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "world".to_owned(),
        description: "desc".to_owned(),
        subject: Subject::Program {
            content_hash: [0x11_u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Unlisted,
        issued_at: 1_763_500_000,
        expires_at: 1_763_586_400,
        seq: 1,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Multi-byte UTF-8 scalars are bounded by `.chars().count()` in `validate()`,
    /// while `SignedAnnouncement::to_bytes()` strictly enforces `MAX_PACKET_BYTES`.
    #[test]
    fn prop_multibyte_utf8_char_caps_vs_packet_budget(
        secret in any::<[u8; 32]>(),
        scalar in prop_oneof![Just('\u{00E9}'), Just('\u{754C}'), Just('\u{1F30D}')],
        name_chars in 0_usize..=MAX_NAME_CHARS,
        desc_chars in 0_usize..=MAX_DESCRIPTION_CHARS,
        tag_count in 0_usize..=MAX_TAGS,
        tag_chars in 0_usize..=MAX_TAG_CHARS,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let mut ann = make_minimal_announcement(&key);
        ann.name = std::iter::repeat_n(scalar, name_chars).collect();
        ann.description = std::iter::repeat_n(scalar, desc_chars).collect();
        let single_tag: String = std::iter::repeat_n(scalar, tag_chars).collect();
        ann.tags = vec![single_tag; tag_count];

        prop_assert!(ann.validate().is_ok());

        let signed_res = SignedAnnouncement::sign(&key, ann.clone());
        prop_assert!(signed_res.is_ok());
        if let Ok(signed) = signed_res {
            prop_assert!(signed.verify().is_ok());
            match signed.to_bytes() {
                Ok(packet) => {
                    prop_assert!(packet.len() <= MAX_PACKET_BYTES);
                    let decoded_res = SignedAnnouncement::from_bytes(&packet);
                    prop_assert!(decoded_res.is_ok());
                    if let Ok(decoded) = decoded_res {
                        prop_assert_eq!(decoded, signed);
                    }
                }
                Err(_) => {
                    // When rejected at encode time, the raw CBOR packet must exceed MAX_PACKET_BYTES.
                    let raw_len = cbor_core::Value::serialized(&signed)
                        .map(|v| v.encode().len())
                        .unwrap_or(0);
                    prop_assert!(raw_len > MAX_PACKET_BYTES);
                }
            }
        }

        // Exceeding any single char cap by 1 multi-byte scalar must fail validation.
        let mut over_name = ann.clone();
        over_name.name = std::iter::repeat_n(scalar, MAX_NAME_CHARS + 1).collect();
        prop_assert!(over_name.validate().is_err());

        let mut over_desc = ann.clone();
        over_desc.description = std::iter::repeat_n(scalar, MAX_DESCRIPTION_CHARS + 1).collect();
        prop_assert!(over_desc.validate().is_err());

        let mut over_tag = ann;
        over_tag.tags = vec![std::iter::repeat_n(scalar, MAX_TAG_CHARS + 1).collect()];
        prop_assert!(over_tag.validate().is_err());
    }

    /// Optional `facts_hash` is omitted from canonical CBOR when `None`, adds
    /// exactly 45 bytes (`"facts_hash"` 11B key + 34B bstr) when `Some`, and is
    /// strictly covered by the Ed25519 signature.
    #[test]
    fn prop_facts_hash_none_omitted_and_some_delta_exact(
        (key, mut ann) in arb_valid_key_and_announcement(),
        hash_bytes in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        ann.facts_hash = None;
        let body_none_res = ann.encode_body();
        prop_assert!(body_none_res.is_ok());

        let json_none_res = serde_json::to_value(&ann);
        prop_assert!(json_none_res.is_ok());
        if let Ok(val) = json_none_res {
            if let Some(obj) = val.as_object() {
                prop_assert!(!obj.contains_key("facts_hash"));
            }
        }

        let mut ann_some = ann.clone();
        ann_some.facts_hash = Some(hash_bytes);
        let body_some_res = ann_some.encode_body();
        prop_assert!(body_some_res.is_ok());

        if let (Ok(body_none), Ok(body_some)) = (body_none_res, body_some_res) {
            // Map header remains 1 byte (10 -> 11 entries):
            // key "facts_hash" (1 + 10 = 11 bytes) + 32-byte bstr (2 + 32 = 34 bytes) = 45 bytes.
            prop_assert_eq!(body_some.len(), body_none.len() + 45);
        }

        let signed_some_res = SignedAnnouncement::sign(&key, ann_some);
        prop_assert!(signed_some_res.is_ok());
        if let Ok(signed_some) = signed_some_res {
            prop_assert!(signed_some.verify().is_ok());

            let mut flipped = signed_some.clone();
            let mut bad_hash = hash_bytes;
            bad_hash[flip_idx] ^= flip_mask;
            flipped.announcement.facts_hash = Some(bad_hash);
            prop_assert!(flipped.verify().is_err());

            let mut stripped = signed_some;
            stripped.announcement.facts_hash = None;
            prop_assert!(stripped.verify().is_err());
        }
    }

    /// `validate_at` and `verify_at` enforce exact `now < expires_at` across
    /// the entire `u64` range (including `expires_at == u64::MAX`) without overflow.
    #[test]
    fn prop_verify_at_and_validate_at_u64_extremes(
        secret in any::<[u8; 32]>(),
        issued_at in 0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS),
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let mut ann = make_minimal_announcement(&key);
        ann.issued_at = issued_at;
        ann.expires_at = issued_at + lifetime;

        let signed_res = SignedAnnouncement::sign(&key, ann.clone());
        prop_assert!(signed_res.is_ok());
        if let Ok(signed) = signed_res {
            // Strictly before expiry (including clock skew before issued_at) is accepted.
            prop_assert!(signed.verify_at(0).is_ok());
            prop_assert!(signed.verify_at(issued_at).is_ok());
            prop_assert!(signed.verify_at(ann.expires_at - 1).is_ok());
            // At or after expiry is void.
            prop_assert!(signed.verify_at(ann.expires_at).is_err());
            prop_assert!(signed.verify_at(u64::MAX).is_err());
        }

        // Zero lifetime is rejected without underflow.
        let mut zero_life = ann.clone();
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());
        prop_assert!(zero_life.validate_at(0).is_err());

        // Negative lifetime (expires_at < issued_at) is rejected cleanly.
        if issued_at > 0 {
            let mut neg_life = ann;
            neg_life.expires_at = issued_at - 1;
            prop_assert!(neg_life.validate().is_err());
        }
    }

    /// Truncated packets, trailing garbage bytes, and oversized buffers are
    /// rejected cleanly by `SignedAnnouncement::from_bytes`.
    #[test]
    fn prop_from_bytes_rejects_truncation_trailing_and_oversized(
        (key, ann) in arb_valid_key_and_announcement(),
        trailing in proptest::collection::vec(any::<u8>(), 1..=32),
        trunc_divisor in 1_usize..=16,
    ) {
        let signed_res = SignedAnnouncement::sign(&key, ann);
        prop_assert!(signed_res.is_ok());
        if let Ok(signed) = signed_res {
            if let Ok(packet) = signed.to_bytes() {
                // Any strict prefix is incomplete CBOR and must fail decoding.
                let cut = packet.len() / (trunc_divisor + 1);
                if cut < packet.len() {
                    prop_assert!(SignedAnnouncement::from_bytes(&packet[..cut]).is_err());
                }

                // Appending trailing bytes after a complete CBOR value must fail decoding.
                let mut with_trailing = packet.clone();
                with_trailing.extend_from_slice(&trailing);
                prop_assert!(SignedAnnouncement::from_bytes(&with_trailing).is_err());

                // Oversized payload (> MAX_PACKET_BYTES) always fails even if prefix is valid.
                let mut oversized = packet;
                oversized.resize(MAX_PACKET_BYTES + 1, 0x00);
                prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
            }
        }
    }

    /// Relay URL validation enforces length caps, scheme separator, non-empty
    /// host, and raw IPv4 rejection.
    #[test]
    fn prop_relay_hint_validation_matrix(
        secret in any::<[u8; 32]>(),
        a in any::<u8>(),
        b in any::<u8>(),
        c in any::<u8>(),
        d in any::<u8>(),
        port in 1_u16..=65535,
        label in "[a-z][a-z0-9]{1,12}",
    ) {
        let key = SigningKey::from_bytes(&secret);
        let mut ann = make_minimal_announcement(&key);

        // Valid DNS host with port and path passes.
        ann.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(format!("https://{label}.example.net:{port}/relay")),
        };
        prop_assert!(ann.validate().is_ok());

        // Raw IPv4 literal with or without port fails.
        ann.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(format!("https://{a}.{b}.{c}.{d}:{port}/")),
        };
        prop_assert!(ann.validate().is_err());

        ann.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(format!("https://{a}.{b}.{c}.{d}")),
        };
        prop_assert!(ann.validate().is_err());

        // Missing scheme separator fails.
        ann.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(format!("{label}.example.net:{port}")),
        };
        prop_assert!(ann.validate().is_err());

        // Empty host before '/', ':', '?', or '#' fails.
        for empty_host in ["https:///path", "https://:8443", "https://?q=1", "https://#frag"] {
            ann.subject = Subject::Endpoint {
                node_id: [2_u8; 32],
                relay: Some(empty_host.to_owned()),
            };
            prop_assert!(ann.validate().is_err());
        }

        // Exact MAX_RELAY_CHARS passes; MAX_RELAY_CHARS + 1 fails.
        let prefix = "https://";
        let suffix = ".example.net";
        let pad_len = MAX_RELAY_CHARS - prefix.len() - suffix.len();
        let exact_relay = format!("{prefix}{}{suffix}", "a".repeat(pad_len));
        prop_assert_eq!(exact_relay.chars().count(), MAX_RELAY_CHARS);
        ann.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(exact_relay),
        };
        prop_assert!(ann.validate().is_ok());

        let over_relay = format!("{prefix}{}{suffix}", "a".repeat(pad_len + 1));
        prop_assert_eq!(over_relay.chars().count(), MAX_RELAY_CHARS + 1);
        ann.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(over_relay),
        };
        prop_assert!(ann.validate().is_err());
    }

    /// `deny_unknown_fields` rejects arbitrary unknown keys on `SignedAnnouncement`,
    /// `Announcement`, and `Subject` variants, and short byte arrays fail decoding.
    #[test]
    fn prop_deny_unknown_fields_and_short_byte_arrays(
        (key, ann) in arb_valid_key_and_announcement(),
        extra_key in "[a-z]{3,12}_extra",
        short_len in 0_usize..32,
    ) {
        let signed_res = SignedAnnouncement::sign(&key, ann);
        prop_assert!(signed_res.is_ok());
        if let Ok(signed) = signed_res {
            // Extra key on SignedAnnouncement must fail deserialization.
            if let Ok(mut val) = serde_json::to_value(&signed) {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert(extra_key.clone(), serde_json::json!(true));
                }
                prop_assert!(serde_json::from_value::<SignedAnnouncement>(val).is_err());
            }

            // Extra key on Announcement must fail deserialization.
            if let Ok(mut val) = serde_json::to_value(&signed.announcement) {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert(extra_key.clone(), serde_json::json!("smuggled"));
                }
                prop_assert!(serde_json::from_value::<Announcement>(val).is_err());
            }

            // Extra key on Subject inner map must fail deserialization.
            if let Ok(mut val) = serde_json::to_value(&signed.announcement.subject) {
                if let Some(outer) = val.as_object_mut() {
                    for inner in outer.values_mut() {
                        if let Some(inner_obj) = inner.as_object_mut() {
                            inner_obj.insert(extra_key.clone(), serde_json::json!(1));
                        }
                    }
                }
                prop_assert!(serde_json::from_value::<Subject>(val).is_err());
            }

            // Short world_id array (< 32 elements) must fail deserialization.
            if let Ok(mut val) = serde_json::to_value(&signed.announcement) {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("world_id".to_owned(), serde_json::json!(vec![1_u8; short_len]));
                }
                prop_assert!(serde_json::from_value::<Announcement>(val).is_err());
            }
        }
    }

    /// `Announcement::accepts_after` forms a strict partial order per `world_id`:
    /// irreflexive, asymmetric, transitive, isolated across worlds, and accepts
    /// any sequence number when `previous` is `None`.
    #[test]
    fn prop_accepts_after_strict_partial_order(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        s1 in any::<u64>(),
        s2 in any::<u64>(),
        s3 in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&secret_a);
        let key_b = SigningKey::from_bytes(&secret_b);

        let mut a1 = make_minimal_announcement(&key_a);
        let mut a2 = a1.clone();
        let mut a3 = a1.clone();
        a1.seq = s1;
        a2.seq = s2;
        a3.seq = s3;

        // Genesis (no previous) always succeeds for any seq (including 0 and u64::MAX).
        prop_assert!(a1.accepts_after(None).is_ok());
        // Irreflexive.
        prop_assert!(a1.accepts_after(Some(&a1)).is_err());

        // Exact characterization and asymmetry.
        let a2_after_a1 = a2.accepts_after(Some(&a1)).is_ok();
        let a1_after_a2 = a1.accepts_after(Some(&a2)).is_ok();
        prop_assert_eq!(a2_after_a1, s2 > s1);
        prop_assert!(!(a2_after_a1 && a1_after_a2));

        // Transitivity.
        if a2_after_a1 && a3.accepts_after(Some(&a2)).is_ok() {
            prop_assert!(a3.accepts_after(Some(&a1)).is_ok());
        }

        // Cross-world isolation.
        if key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes() {
            let mut other = make_minimal_announcement(&key_b);
            other.seq = u64::MAX;
            a1.seq = 0;
            prop_assert!(other.accepts_after(Some(&a1)).is_err());
        }
    }
}
