//! `WANTS_PROTOCOL.md` vs `id_caps::quota_cap::token` drift-check contract suite.
//!
//! Pins the public wire, cryptographic, sign-time validation (`#6487`),
//! closed canonical-CBOR decoding, attenuation monotonicity, and full chain
//! verification contracts of `pkgs/id/crates/id-caps/src/quota_cap/token.rs`
//! (`IDEA-0639`, `#15577`, `#6487`; `Refs #20792`, `Refs #20785`, `Refs #28216`).
//!
//! Currently `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` has 0 mentions of
//! `QuotaCapToken`, `verify_chain`, `QUOTA_CAP_SIGNING_DOMAIN`, or any
//! `QuotaCapError::code()` wire string.

use ed25519_dalek::SigningKey;
use id_caps::account_quota::AccountQuotas;
use id_caps::quota_cap::{
    MAX_QUOTA_CHAIN_DEPTH, MAX_QUOTA_SCOPE_BYTES, MAX_QUOTA_TOKEN_ID_BYTES,
    QUOTA_CAP_DIGEST_DOMAIN, QUOTA_CAP_SIGNING_DOMAIN, QUOTA_CAP_VERSION, QuotaCapError,
    QuotaCapToken, ResourceDimension, ResourceVector, is_valid_subscope, verify_chain,
};
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
};

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

const fn vec6(
    compute_fuel: u64,
    memory_bytes: u64,
    storage_bytes: u64,
    ingress_bandwidth_bps: u64,
    egress_bandwidth_bps: u64,
    concurrent_slots: u64,
) -> ResourceVector {
    ResourceVector {
        compute_fuel,
        memory_bytes,
        storage_bytes,
        ingress_bandwidth_bps,
        egress_bandwidth_bps,
        concurrent_slots,
    }
}

fn mint_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Result<LeaseToken, String> {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "hub", nonce);
    let digest_byte = u8::try_from((nonce % 250) + 1).unwrap_or(1);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [digest_byte; 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).map_err(|err| format!("LeaseToken::sign failed: {err}"))
}

#[test]
fn constants_signing_and_digest_domain_separation_contract() -> Result<(), String> {
    assert_eq!(QUOTA_CAP_VERSION, 1);
    assert_eq!(QUOTA_CAP_SIGNING_DOMAIN, b"id.quota_cap.v1\0");
    assert_eq!(QUOTA_CAP_DIGEST_DOMAIN, b"id.quota_cap.digest.v1\0");
    assert_ne!(QUOTA_CAP_SIGNING_DOMAIN, QUOTA_CAP_DIGEST_DOMAIN);
    assert_eq!(MAX_QUOTA_CHAIN_DEPTH, 8);
    assert_eq!(MAX_QUOTA_TOKEN_ID_BYTES, 128);
    assert_eq!(MAX_QUOTA_SCOPE_BYTES, 256);

    let grantor = key_from_seed(11);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(12);
    let holder = key_from_seed(13);
    let holder_pk = holder.verifying_key().to_bytes();

    let lease = mint_lease(&grantor, holder_pk, 30_000, 1, 101)?;
    let limits = vec6(10_000, 64 * 1024 * 1024, 128 * 1024 * 1024, 1_000, 2_000, 4);
    let root = QuotaCapToken::issue_root(
        "tok-domain-0",
        "org/team-a",
        limits,
        &lease,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    let payload_cbor = root
        .canonical_payload_cbor()
        .map_err(|err| format!("canonical_payload_cbor failed: {err}"))?;
    let preimage = root
        .signing_preimage()
        .map_err(|err| format!("signing_preimage failed: {err}"))?;
    assert!(preimage.starts_with(QUOTA_CAP_SIGNING_DOMAIN));
    assert_eq!(
        &preimage[QUOTA_CAP_SIGNING_DOMAIN.len()..],
        payload_cbor.as_slice()
    );

    let encoded = root
        .encode_canonical_cbor()
        .map_err(|err| format!("encode_canonical_cbor failed: {err}"))?;
    let mut expected_hasher = blake3::Hasher::new();
    expected_hasher.update(QUOTA_CAP_DIGEST_DOMAIN);
    expected_hasher.update(&encoded);
    let expected_digest = *expected_hasher.finalize().as_bytes();
    let actual_digest = root
        .digest()
        .map_err(|err| format!("digest failed: {err}"))?;
    assert_eq!(actual_digest, expected_digest);

    Ok(())
}

#[test]
fn issue_root_sign_time_validation_and_error_codes() -> Result<(), String> {
    let grantor = key_from_seed(21);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let wrong_grantor = key_from_seed(22);
    let wrong_grantor_pk = wrong_grantor.verifying_key().to_bytes();
    let issuer = key_from_seed(23);
    let holder = key_from_seed(24);
    let holder_pk = holder.verifying_key().to_bytes();

    let lease = mint_lease(&grantor, holder_pk, 10_000, 1, 202)?;
    let limits = vec6(1_000, 2_000, 3_000, 4_000, 5_000, 2);

    // Invalid token_id: empty, whitespace, over-length, and ASCII control byte.
    let long_id = "x".repeat(MAX_QUOTA_TOKEN_ID_BYTES + 1);
    for bad_id in [
        "",
        "   ",
        long_id.as_str(),
        "tok\x00nul",
        "tok\x1fctl",
        "tok\x7fdel",
    ] {
        let res = QuotaCapToken::issue_root(
            bad_id,
            "tenant-a",
            limits,
            &lease,
            &grantor_pk,
            10_000,
            &issuer,
            holder_pk,
        );
        match res {
            Err(
                err @ QuotaCapError::InvalidField {
                    field: "token_id", ..
                },
            ) => {
                assert_eq!(err.code(), "invalid_field");
            }
            other => {
                return Err(format!(
                    "expected InvalidField(token_id) for {bad_id:?}, got {other:?}"
                ));
            }
        }
    }

    // Invalid scope: empty, over-length, control byte.
    let long_scope = "s".repeat(MAX_QUOTA_SCOPE_BYTES + 1);
    for bad_scope in ["", "\t ", long_scope.as_str(), "scope\nnewline"] {
        let res = QuotaCapToken::issue_root(
            "tok-ok",
            bad_scope,
            limits,
            &lease,
            &grantor_pk,
            10_000,
            &issuer,
            holder_pk,
        );
        match res {
            Err(err @ QuotaCapError::InvalidField { field: "scope", .. }) => {
                assert_eq!(err.code(), "invalid_field");
            }
            other => {
                return Err(format!(
                    "expected InvalidField(scope) for {bad_scope:?}, got {other:?}"
                ));
            }
        }
    }

    // All-zero limits.
    let zero_lim = QuotaCapToken::issue_root(
        "tok-zero",
        "tenant-a",
        ResourceVector::default(),
        &lease,
        &grantor_pk,
        10_000,
        &issuer,
        holder_pk,
    );
    match zero_lim {
        Err(err @ QuotaCapError::ZeroLimits) => assert_eq!(err.code(), "zero_limits"),
        other => return Err(format!("expected ZeroLimits, got {other:?}")),
    }

    // Zero TTL.
    let zero_ttl = QuotaCapToken::issue_root(
        "tok-zero-ttl",
        "tenant-a",
        limits,
        &lease,
        &grantor_pk,
        0,
        &issuer,
        holder_pk,
    );
    match zero_ttl {
        Err(err @ QuotaCapError::ZeroTtl) => assert_eq!(err.code(), "zero_ttl"),
        other => return Err(format!("expected ZeroTtl, got {other:?}")),
    }

    // TTL exceeding lease TTL.
    let over_ttl = QuotaCapToken::issue_root(
        "tok-over-ttl",
        "tenant-a",
        limits,
        &lease,
        &grantor_pk,
        10_001,
        &issuer,
        holder_pk,
    );
    match over_ttl {
        Err(
            err @ QuotaCapError::TtlExceedsLease {
                token_ttl_ms: 10_001,
                lease_ttl_ms: 10_000,
            },
        ) => assert_eq!(err.code(), "ttl_exceeds_lease"),
        other => return Err(format!("expected TtlExceedsLease, got {other:?}")),
    }

    // Unverified lease (wrong grantor).
    let bad_lease = QuotaCapToken::issue_root(
        "tok-bad-lease",
        "tenant-a",
        limits,
        &lease,
        &wrong_grantor_pk,
        10_000,
        &issuer,
        holder_pk,
    );
    match bad_lease {
        Err(err @ QuotaCapError::InvalidLease(_)) => assert_eq!(err.code(), "invalid_lease"),
        other => return Err(format!("expected InvalidLease, got {other:?}")),
    }

    // Weak/small-order public key (all-zero Ed25519 point).
    let weak_holder = QuotaCapToken::issue_root(
        "tok-weak-holder",
        "tenant-a",
        limits,
        &lease,
        &grantor_pk,
        10_000,
        &issuer,
        [0u8; 32],
    );
    match weak_holder {
        Err(err @ QuotaCapError::WeakPublicKey { field: "holder_pk" }) => {
            assert_eq!(err.code(), "weak_public_key");
        }
        other => return Err(format!("expected WeakPublicKey(holder_pk), got {other:?}")),
    }

    Ok(())
}

#[test]
fn canonical_cbor_closed_schema_and_strict_decode_rejection() -> Result<(), String> {
    let grantor = key_from_seed(31);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(32);
    let holder_a = key_from_seed(33);
    let holder_a_pk = holder_a.verifying_key().to_bytes();
    let holder_b = key_from_seed(34);
    let holder_b_pk = holder_b.verifying_key().to_bytes();

    let lease = mint_lease(&grantor, holder_a_pk, 20_000, 1, 303)?;
    let limits = vec6(5_000, 10_000, 20_000, 30_000, 40_000, 4);
    let root = QuotaCapToken::issue_root(
        "tok-cbor-root",
        "tenant-cbor",
        limits,
        &lease,
        &grantor_pk,
        20_000,
        &root_issuer,
        holder_a_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    let root_bytes = root
        .encode_canonical_cbor()
        .map_err(|err| format!("encode_canonical_cbor failed: {err}"))?;
    let decoded_root = QuotaCapToken::decode_canonical_cbor(&root_bytes)
        .map_err(|err| format!("decode_canonical_cbor failed: {err}"))?;
    assert_eq!(decoded_root, root);

    // Depth-0 root omits `parent_digest` -> 12 top-level keys; `limits` has 6 keys.
    let root_val =
        decode_canonical(&root_bytes).map_err(|err| format!("decode_canonical failed: {err}"))?;
    let Value::Map(root_entries) = root_val else {
        return Err("expected root CBOR map".to_owned());
    };
    assert_eq!(root_entries.len(), 12);
    assert!(
        !root_entries
            .iter()
            .any(|(k, _)| matches!(k, Value::Text(name) if name == "parent_digest"))
    );

    // Depth-1 child includes `parent_digest` -> 13 top-level keys.
    let child = root
        .attenuate(
            "tok-cbor-child",
            "tenant-cbor/sub",
            vec6(2_500, 5_000, 10_000, 15_000, 20_000, 2),
            10_000,
            &holder_a,
            holder_b_pk,
        )
        .map_err(|err| format!("attenuate failed: {err}"))?;
    let child_bytes = child
        .encode_canonical_cbor()
        .map_err(|err| format!("child encode failed: {err}"))?;
    let child_val = decode_canonical(&child_bytes)
        .map_err(|err| format!("child decode_canonical failed: {err}"))?;
    let Value::Map(child_entries) = child_val else {
        return Err("expected child CBOR map".to_owned());
    };
    assert_eq!(child_entries.len(), 13);

    // 1. Non-map root rejected.
    let non_map =
        encode_canonical(&Value::UInt(7)).map_err(|err| format!("encode non-map failed: {err}"))?;
    match QuotaCapToken::decode_canonical_cbor(&non_map) {
        Err(err @ QuotaCapError::InvalidField { field: "root", .. }) => {
            assert_eq!(err.code(), "invalid_field");
        }
        other => return Err(format!("expected InvalidField(root), got {other:?}")),
    }

    // 2. Unknown top-level key rejected.
    let mut with_extra = root_entries.clone();
    with_extra.push((Value::Text("unexpected_field".to_owned()), Value::UInt(1)));
    let extra_bytes = encode_canonical(&Value::Map(with_extra))
        .map_err(|err| format!("encode extra failed: {err}"))?;
    match QuotaCapToken::decode_canonical_cbor(&extra_bytes) {
        Err(ref err @ QuotaCapError::UnknownField { ref field })
            if *field == "unexpected_field" =>
        {
            assert_eq!(err.code(), "unknown_field");
        }
        other => {
            return Err(format!(
                "expected UnknownField(unexpected_field), got {other:?}"
            ));
        }
    }

    // 3. Explicit CBOR null for `parent_digest` rejected.
    let mut with_null_parent = root_entries.clone();
    with_null_parent.push((Value::Text("parent_digest".to_owned()), Value::Null));
    let null_bytes = encode_canonical(&Value::Map(with_null_parent))
        .map_err(|err| format!("encode null parent failed: {err}"))?;
    match QuotaCapToken::decode_canonical_cbor(&null_bytes) {
        Err(
            err @ QuotaCapError::InvalidField {
                field: "parent_digest",
                ..
            },
        ) => {
            assert_eq!(err.code(), "invalid_field");
        }
        other => {
            return Err(format!(
                "expected InvalidField(parent_digest), got {other:?}"
            ));
        }
    }

    // 4. Missing required field (`signature`) rejected.
    let without_sig: Vec<(Value, Value)> = root_entries
        .iter()
        .filter(|(k, _)| !matches!(k, Value::Text(name) if name == "signature"))
        .cloned()
        .collect();
    let missing_sig_bytes = encode_canonical(&Value::Map(without_sig))
        .map_err(|err| format!("encode missing sig failed: {err}"))?;
    match QuotaCapToken::decode_canonical_cbor(&missing_sig_bytes) {
        Err(err @ QuotaCapError::MissingField { field: "signature" }) => {
            assert_eq!(err.code(), "missing_field");
        }
        other => return Err(format!("expected MissingField(signature), got {other:?}")),
    }

    // 5. Wrong byte length for `signature` (63 instead of 64) rejected.
    let mut short_sig_entries = root_entries;
    for (k, v) in &mut short_sig_entries {
        if matches!(k, Value::Text(name) if name == "signature") {
            *v = Value::Bytes(vec![0xAA; 63]);
        }
    }
    let short_sig_bytes = encode_canonical(&Value::Map(short_sig_entries))
        .map_err(|err| format!("encode short sig failed: {err}"))?;
    match QuotaCapToken::decode_canonical_cbor(&short_sig_bytes) {
        Err(
            err @ QuotaCapError::InvalidField {
                field: "signature", ..
            },
        ) => {
            assert_eq!(err.code(), "invalid_field");
        }
        other => return Err(format!("expected InvalidField(signature), got {other:?}")),
    }

    // 6. Trailing bytes rejected as CBOR error.
    let mut trailing = root_bytes;
    trailing.push(0x00);
    match QuotaCapToken::decode_canonical_cbor(&trailing) {
        Err(err @ QuotaCapError::Cbor(_)) => assert_eq!(err.code(), "cbor_error"),
        other => {
            return Err(format!(
                "expected Cbor error on trailing byte, got {other:?}"
            ));
        }
    }

    Ok(())
}

#[test]
fn verify_self_intrinsic_invariants_and_signature_tamper() -> Result<(), String> {
    let grantor = key_from_seed(41);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(42);
    let holder_a = key_from_seed(43);
    let holder_a_pk = holder_a.verifying_key().to_bytes();
    let holder_b = key_from_seed(44);
    let holder_b_pk = holder_b.verifying_key().to_bytes();

    let lease = mint_lease(&grantor, holder_a_pk, 15_000, 2, 404)?;
    let limits = vec6(1_000, 2_000, 3_000, 4_000, 5_000, 2);
    let root = QuotaCapToken::issue_root(
        "tok-self-root",
        "tenant-self",
        limits,
        &lease,
        &grantor_pk,
        15_000,
        &root_issuer,
        holder_a_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;
    root.verify_self()
        .map_err(|err| format!("root.verify_self failed: {err}"))?;

    let mut bad_ver = root.clone();
    bad_ver.version = QUOTA_CAP_VERSION + 1;
    match bad_ver.verify_self() {
        Err(err @ QuotaCapError::UnsupportedVersion { found: 2 }) => {
            assert_eq!(err.code(), "unsupported_version");
        }
        other => return Err(format!("expected UnsupportedVersion(2), got {other:?}")),
    }

    let mut zero_lease_id = root.clone();
    zero_lease_id.lease_id = LeaseId::new([0u8; 16]);
    match zero_lease_id.verify_self() {
        Err(
            err @ QuotaCapError::InvalidField {
                field: "lease_id", ..
            },
        ) => {
            assert_eq!(err.code(), "invalid_field");
        }
        other => return Err(format!("expected InvalidField(lease_id), got {other:?}")),
    }

    let mut zero_epoch = root.clone();
    zero_epoch.lease_epoch = 0;
    match zero_epoch.verify_self() {
        Err(
            err @ QuotaCapError::InvalidField {
                field: "lease_epoch",
                ..
            },
        ) => {
            assert_eq!(err.code(), "invalid_field");
        }
        other => return Err(format!("expected InvalidField(lease_epoch), got {other:?}")),
    }

    let mut over_depth = root.clone();
    over_depth.chain_depth = MAX_QUOTA_CHAIN_DEPTH + 1;
    match over_depth.verify_self() {
        Err(
            err @ QuotaCapError::ChainDepthExceeded {
                depth: 9,
                max_depth: 8,
            },
        ) => assert_eq!(err.code(), "chain_depth_exceeded"),
        other => return Err(format!("expected ChainDepthExceeded, got {other:?}")),
    }

    let mut root_with_parent = root.clone();
    root_with_parent.parent_digest = Some([0x55; 32]);
    match root_with_parent.verify_self() {
        Err(err @ QuotaCapError::RootHasParentDigest) => {
            assert_eq!(err.code(), "root_has_parent_digest");
        }
        other => return Err(format!("expected RootHasParentDigest, got {other:?}")),
    }

    let child = root
        .attenuate(
            "tok-self-child",
            "tenant-self:leaf",
            limits,
            10_000,
            &holder_a,
            holder_b_pk,
        )
        .map_err(|err| format!("attenuate failed: {err}"))?;
    let mut child_no_parent = child;
    child_no_parent.parent_digest = None;
    match child_no_parent.verify_self() {
        Err(err @ QuotaCapError::ParentDigestMismatch { depth: 1 }) => {
            assert_eq!(err.code(), "parent_digest_mismatch");
        }
        other => return Err(format!("expected ParentDigestMismatch(1), got {other:?}")),
    }

    let mut tampered = root;
    tampered.signature[0] ^= 0x01;
    match tampered.verify_self() {
        Err(err @ QuotaCapError::InvalidSignature { depth: 0 }) => {
            assert_eq!(err.code(), "invalid_signature");
        }
        other => return Err(format!("expected InvalidSignature(0), got {other:?}")),
    }

    Ok(())
}

#[test]
fn attenuate_monotonicity_subscope_and_max_depth_boundary() -> Result<(), String> {
    // Subscope delimiter-guard checks.
    assert!(!is_valid_subscope("", "a"));
    assert!(!is_valid_subscope("a", ""));
    assert!(is_valid_subscope("tenant-a", "tenant-a"));
    assert!(is_valid_subscope("tenant-a", "tenant-a/world-1"));
    assert!(is_valid_subscope("tenant-a", "tenant-a:world-1"));
    assert!(!is_valid_subscope("tenant-a", "tenant-a/"));
    assert!(!is_valid_subscope("tenant-a", "tenant-a:"));
    assert!(!is_valid_subscope("tenant-a", "tenant-admin"));
    assert!(!is_valid_subscope("tenant-a/sub", "tenant-a"));

    let grantor = key_from_seed(51);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(52);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let wrong_signer = key_from_seed(99);

    let holders: Vec<SigningKey> = (0u8..=MAX_QUOTA_CHAIN_DEPTH + 1)
        .map(|i| key_from_seed(60 + i))
        .collect();

    let lease = mint_lease(
        &grantor,
        holders[0].verifying_key().to_bytes(),
        50_000,
        1,
        505,
    )?;
    let window = lease
        .anchor_local(2_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let fence = LeaseFence::new(1);

    let root_limits = vec6(10_000, 20_000, 30_000, 40_000, 50_000, 10);
    let root = QuotaCapToken::issue_root(
        "tok-depth-0",
        "org",
        root_limits,
        &lease,
        &grantor_pk,
        50_000,
        &root_issuer,
        holders[0].verifying_key().to_bytes(),
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    // Wrong signer rejected.
    match root.attenuate(
        "tok-wrong-signer",
        "org/a",
        root_limits,
        40_000,
        &wrong_signer,
        holders[1].verifying_key().to_bytes(),
    ) {
        Err(err @ QuotaCapError::SignerNotParentHolder) => {
            assert_eq!(err.code(), "signer_not_parent_holder");
        }
        other => return Err(format!("expected SignerNotParentHolder, got {other:?}")),
    }

    // Scope widening rejected.
    match root.attenuate(
        "tok-wide-scope",
        "org-evil",
        root_limits,
        40_000,
        &holders[0],
        holders[1].verifying_key().to_bytes(),
    ) {
        Err(err @ QuotaCapError::ScopeWidening { .. }) => {
            assert_eq!(err.code(), "scope_widening");
        }
        other => return Err(format!("expected ScopeWidening, got {other:?}")),
    }

    // Limit widening rejected on egress_bandwidth_bps.
    let wide_limits = vec6(10_000, 20_000, 30_000, 40_000, 50_001, 10);
    match root.attenuate(
        "tok-wide-limit",
        "org/a",
        wide_limits,
        40_000,
        &holders[0],
        holders[1].verifying_key().to_bytes(),
    ) {
        Err(
            err @ QuotaCapError::LimitWidening {
                dimension: ResourceDimension::EgressBandwidthBps,
                parent: 50_000,
                child: 50_001,
            },
        ) => assert_eq!(err.code(), "limit_widening"),
        other => return Err(format!("expected LimitWidening, got {other:?}")),
    }

    // TTL widening rejected.
    match root.attenuate(
        "tok-wide-ttl",
        "org/a",
        root_limits,
        50_001,
        &holders[0],
        holders[1].verifying_key().to_bytes(),
    ) {
        Err(
            err @ QuotaCapError::TtlWidening {
                parent_ttl_ms: 50_000,
                child_ttl_ms: 50_001,
            },
        ) => assert_eq!(err.code(), "ttl_widening"),
        other => return Err(format!("expected TtlWidening, got {other:?}")),
    }

    // Build full depth-8 chain (9 tokens total: depths 0..=8).
    let mut chain = vec![root];
    let mut scope = "org".to_owned();
    for depth in 1u8..=MAX_QUOTA_CHAIN_DEPTH {
        let idx = usize::from(depth);
        scope = format!("{scope}/d{depth}");
        let ttl = 50_000 - u64::from(depth) * 1_000;
        let next = chain[idx - 1]
            .attenuate(
                format!("tok-depth-{depth}"),
                scope.clone(),
                root_limits,
                ttl,
                &holders[idx - 1],
                holders[idx].verifying_key().to_bytes(),
            )
            .map_err(|err| format!("attenuate depth {depth} failed: {err}"))?;
        assert_eq!(next.chain_depth, depth);
        chain.push(next);
    }
    assert_eq!(chain.len(), usize::from(MAX_QUOTA_CHAIN_DEPTH) + 1);

    let verified_leaf = verify_chain(
        &chain,
        &root_issuer_pk,
        &lease,
        &grantor_pk,
        &window,
        &fence,
        |_| false,
        2_500,
    )
    .map_err(|err| format!("verify_chain on depth-8 chain failed: {err}"))?;
    assert_eq!(verified_leaf.chain_depth, MAX_QUOTA_CHAIN_DEPTH);

    // 10th attenuation (depth 8 -> 9) rejected at sign time.
    let last_idx = usize::from(MAX_QUOTA_CHAIN_DEPTH);
    match chain[last_idx].attenuate(
        "tok-depth-9",
        format!("{scope}/d9"),
        root_limits,
        1_000,
        &holders[last_idx],
        holders[last_idx + 1].verifying_key().to_bytes(),
    ) {
        Err(
            err @ QuotaCapError::ChainDepthExceeded {
                depth: 9,
                max_depth: 8,
            },
        ) => assert_eq!(err.code(), "chain_depth_exceeded"),
        other => return Err(format!("expected ChainDepthExceeded(9/8), got {other:?}")),
    }

    Ok(())
}

#[test]
fn verify_chain_full_error_matrix_and_account_quotas_bridge() -> Result<(), String> {
    let grantor = key_from_seed(71);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(72);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let other_root_pk = key_from_seed(73).verifying_key().to_bytes();
    let holder_a = key_from_seed(74);
    let holder_a_pk = holder_a.verifying_key().to_bytes();
    let holder_b = key_from_seed(75);
    let holder_b_pk = holder_b.verifying_key().to_bytes();

    let lease_a = mint_lease(&grantor, holder_a_pk, 60_000, 1, 701)?;
    let lease_b = mint_lease(&grantor, holder_a_pk, 60_000, 1, 702)?;
    let window_a = lease_a
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(a) failed: {err}"))?;
    let window_b = lease_b
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(b) failed: {err}"))?;
    let fence = LeaseFence::new(1);

    let quotas = AccountQuotas::default();
    let exact_limits = vec6(
        quotas.max_fuel_per_second,
        64 * 1024 * 1024,
        quotas.max_storage_bytes,
        1_024,
        1_024,
        u64::from(quotas.max_worlds),
    );
    let root = QuotaCapToken::issue_root(
        "tok-matrix-root",
        "tenant-m",
        exact_limits,
        &lease_a,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_a_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;
    assert!(root.fits_account_quotas(&quotas));

    let mut over_fuel = root.clone();
    over_fuel.limits.compute_fuel = quotas.max_fuel_per_second.saturating_add(1);
    assert!(!over_fuel.fits_account_quotas(&quotas));

    let mut over_storage = root.clone();
    over_storage.limits.storage_bytes = quotas.max_storage_bytes.saturating_add(1);
    assert!(!over_storage.fits_account_quotas(&quotas));

    let mut over_slots = root.clone();
    over_slots.limits.concurrent_slots = u64::from(quotas.max_worlds).saturating_add(1);
    assert!(!over_slots.fits_account_quotas(&quotas));

    let child = root
        .attenuate(
            "tok-matrix-child",
            "tenant-m/worker",
            vec6(1_000, 1_024, 1_024, 512, 512, 1),
            5_000,
            &holder_a,
            holder_b_pk,
        )
        .map_err(|err| format!("attenuate failed: {err}"))?;

    // 1. Empty chain.
    match verify_chain(
        &[],
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        &window_a,
        &fence,
        |_| false,
        1_500,
    ) {
        Err(err @ QuotaCapError::EmptyChain) => assert_eq!(err.code(), "empty_chain"),
        other => return Err(format!("expected EmptyChain, got {other:?}")),
    }

    // 2. Untrusted root issuer.
    match verify_chain(
        &[root.clone()],
        &other_root_pk,
        &lease_a,
        &grantor_pk,
        &window_a,
        &fence,
        |_| false,
        1_500,
    ) {
        Err(err @ QuotaCapError::UntrustedRootIssuer) => {
            assert_eq!(err.code(), "untrusted_root_issuer");
        }
        other => return Err(format!("expected UntrustedRootIssuer, got {other:?}")),
    }

    // 3. Revoked lease.
    match verify_chain(
        &[root.clone()],
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        &window_a,
        &fence,
        |_| true,
        1_500,
    ) {
        Err(err @ QuotaCapError::LeaseRevoked { .. }) => assert_eq!(err.code(), "lease_revoked"),
        other => return Err(format!("expected LeaseRevoked, got {other:?}")),
    }

    // 4. Stale lease epoch.
    match verify_chain(
        &[root.clone()],
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        &window_a,
        &LeaseFence::new(2),
        |_| false,
        1_500,
    ) {
        Err(
            err @ QuotaCapError::StaleLeaseEpoch {
                presented: 1,
                active: 2,
            },
        ) => {
            assert_eq!(err.code(), "stale_lease_epoch");
        }
        other => return Err(format!("expected StaleLeaseEpoch, got {other:?}")),
    }

    // 5. Clock before window anchor.
    match verify_chain(
        &[root.clone()],
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        &window_a,
        &fence,
        |_| false,
        999,
    ) {
        Err(
            err @ QuotaCapError::ClockBeforeWindowAnchor {
                anchor_mono_ms: 1_000,
                now_mono_ms: 999,
            },
        ) => {
            assert_eq!(err.code(), "clock_before_window_anchor");
        }
        other => return Err(format!("expected ClockBeforeWindowAnchor, got {other:?}")),
    }

    // 6. Effective leaf deadline: anchor 1_000 + leaf ttl 5_000 = 6_000 (far before lease deadline 61_000).
    let leaf_chain = [root.clone(), child.clone()];
    let leaf_ok = verify_chain(
        &leaf_chain,
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        &window_a,
        &fence,
        |_| false,
        5_999,
    )
    .map_err(|err| format!("expected leaf valid at 5_999: {err}"))?;
    assert_eq!(leaf_ok.token_id, "tok-matrix-child");

    match verify_chain(
        &[root.clone(), child.clone()],
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        &window_a,
        &fence,
        |_| false,
        6_000,
    ) {
        Err(
            err @ QuotaCapError::LeaseExpired {
                now_mono_ms: 6_000,
                deadline_mono_ms: 6_000,
            },
        ) => {
            assert_eq!(err.code(), "lease_expired");
        }
        other => return Err(format!("expected LeaseExpired at 6_000, got {other:?}")),
    }

    // 7. Chain depth mismatch (swapped order).
    match verify_chain(
        &[child, root.clone()],
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        &window_a,
        &fence,
        |_| false,
        1_500,
    ) {
        Err(
            err @ QuotaCapError::ChainDepthMismatch {
                expected: 0,
                actual: 1,
            },
        ) => {
            assert_eq!(err.code(), "chain_depth_mismatch");
        }
        other => return Err(format!("expected ChainDepthMismatch, got {other:?}")),
    }

    // 8. Lease binding mismatch (root bound to lease_a verified against lease_b).
    match verify_chain(
        &[root],
        &root_issuer_pk,
        &lease_b,
        &grantor_pk,
        &window_b,
        &fence,
        |_| false,
        1_500,
    ) {
        Err(
            err @ QuotaCapError::LeaseMismatch {
                field: "lease_id",
                depth: 0,
            },
        ) => {
            assert_eq!(err.code(), "lease_mismatch");
        }
        other => return Err(format!("expected LeaseMismatch(lease_id), got {other:?}")),
    }

    Ok(())
}

// ---- fix-forward r11 content-compare union (published/wants-protocol-drift-20261225-130142-quota-cap-token-contract-v3) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn constants_signing_and_digest_domain_separation_contract_cc11() -> Result<(), String> {
    assert_eq!(QUOTA_CAP_VERSION, 1);
    assert_eq!(QUOTA_CAP_SIGNING_DOMAIN, b"id.quota_cap.v1\0");
    assert_eq!(QUOTA_CAP_DIGEST_DOMAIN, b"id.quota_cap.digest.v1\0");
    assert_ne!(QUOTA_CAP_SIGNING_DOMAIN, QUOTA_CAP_DIGEST_DOMAIN);
    assert_eq!(MAX_QUOTA_CHAIN_DEPTH, 8);
    assert_eq!(MAX_QUOTA_TOKEN_ID_BYTES, 128);
    assert_eq!(MAX_QUOTA_SCOPE_BYTES, 256);

    let grantor = key_from_seed(11);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(12);
    let holder = key_from_seed(13);
    let holder_pk = holder.verifying_key().to_bytes();

    let lease = mint_lease(&grantor, holder_pk, 30_000, 1, 101)?;
    let limits = vec6(10_000, 64 * 1024 * 1024, 128 * 1024 * 1024, 1_000, 2_000, 4);
    let root = QuotaCapToken::issue_root(
        "tok-domain-0",
        "org/team-a",
        limits,
        &lease,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    let payload_cbor = root
        .canonical_payload_cbor()
        .map_err(|err| format!("canonical_payload_cbor failed: {err}"))?;
    let preimage = root
        .signing_preimage()
        .map_err(|err| format!("signing_preimage failed: {err}"))?;
    assert!(preimage.starts_with(QUOTA_CAP_SIGNING_DOMAIN));
    assert_eq!(
        &preimage[QUOTA_CAP_SIGNING_DOMAIN.len()..],
        payload_cbor.as_slice()
    );

    let encoded = root
        .encode_canonical_cbor()
        .map_err(|err| format!("encode_canonical_cbor failed: {err}"))?;
    let mut expected_hasher = blake3::Hasher::new();
    expected_hasher.update(QUOTA_CAP_DIGEST_DOMAIN);
    expected_hasher.update(&encoded);
    let expected_digest = *expected_hasher.finalize().as_bytes();
    let actual_digest = root
        .digest()
        .map_err(|err| format!("digest failed: {err}"))?;
    assert_eq!(actual_digest, expected_digest);

    Ok(())
}
