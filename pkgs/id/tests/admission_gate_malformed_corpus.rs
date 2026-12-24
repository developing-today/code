//! Malformed-input corpus for the ID admission gate (issue #20789).
//!
//! Oracle: the gate's own documented contract —
//! `crates/id-core/src/admission_gate.rs` module docs (the five gate
//! stages run in order; stage 1 is semantic validation: the envelope
//! must survive a canonical decode/encode round trip, and "malformed
//! encodings and unknown critical fields reject") and
//! `crates/id-core/src/canonical_cbor.rs` (the canonical profile:
//! shortest forms only, definite lengths only, unique sorted map
//! keys, closed value model, strict decoding), plus
//! `crates/id-core/src/signed_envelope.rs` (every V1 field is
//! critical; absent optional fields are omitted, never null).
//!
//! Each corpus entry names a mutation class, a recipe that produces
//! the exact input bytes from one valid signed envelope, the refusal
//! stage that must own the rejection, and the stable failure class
//! (`AdmissionRejection::class`) the gate must report. No production
//! code is touched; expectations derive from the contract text, not
//! from running the gate.
//!
//! Coverage (per #20789's acceptance criteria): truncation (a sweep
//! over every prefix length plus named classes), payload-length
//! mismatch, bad encodings, wrong magic/version bytes, and mutated
//! optional-field encodings, plus the named combinations — a valid
//! signature over a semantically invalid body, and a body whose
//! payload commitment is wrong although its signature is valid
//! (stage order decides: length is checked before the signature).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519, signature_preimage};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/gate-corpus/a";
const TENANT: &str = "tenant-a";
const PAYLOAD: &[u8] = b"hello corpus";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn base_body(signer: &str, k: &SigningKey, payload: &[u8]) -> Body {
    Body {
        domain: DOMAIN.to_string(),
        context: TENANT.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    }
}

fn base_envelope() -> Envelope {
    let alice = key(11);
    Envelope::sign(
        base_body("alice", &alice, PAYLOAD),
        PAYLOAD.to_vec(),
        &alice,
    )
    .unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn context() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT, "admission:write").unwrap()
}

fn find(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("needle must occur in the base envelope bytes")
}

/// One corpus entry: a named mutation of the base envelope's
/// canonical bytes, the mutation class it belongs to, and the
/// refusal the contract assigns to it.
struct CorpusEntry {
    name: &'static str,
    class_tag: &'static str,
    bytes: Vec<u8>,
    expected_class: &'static str,
    display_part: Option<&'static str>,
    contract: &'static str,
}

fn entry(
    name: &'static str,
    class_tag: &'static str,
    bytes: Vec<u8>,
    expected_class: &'static str,
    display_part: Option<&'static str>,
    contract: &'static str,
) -> CorpusEntry {
    CorpusEntry {
        name,
        class_tag,
        bytes,
        expected_class,
        display_part,
        contract,
    }
}

/// Mutates the decoded envelope value and re-encodes it canonically;
/// the resulting bytes are the corpus input.
fn value_mutation(base: &[u8], mutate: impl FnOnce(&mut Vec<(Value, Value)>)) -> Vec<u8> {
    let Value::Map(mut entries) = decode_canonical(base).unwrap() else {
        panic!("base envelope must decode to a map");
    };
    mutate(&mut entries);
    encode_canonical(&Value::Map(entries)).unwrap()
}

fn body_mutation(base: &[u8], mutate: impl FnOnce(&mut Vec<(Value, Value)>)) -> Vec<u8> {
    value_mutation(base, |entries| {
        let body = entries
            .iter_mut()
            .find(|(k, _)| *k == Value::Text("body".to_string()))
            .map(|(_, v)| v)
            .expect("envelope carries a body");
        let Value::Map(body_entries) = body else {
            panic!("body must be a map");
        };
        mutate(body_entries);
    })
}

fn corpus() -> Vec<CorpusEntry> {
    let base = base_envelope().canonical_bytes().unwrap();
    let alice_key = key(11).verifying_key().to_bytes();
    let bob_key = key(22).verifying_key().to_bytes();
    let mut entries = Vec::new();

    // --- Truncation -------------------------------------------------
    entries.push(entry(
        "empty-input",
        "truncation",
        Vec::new(),
        "malformed",
        Some("unexpected end of input"),
        "canonical_cbor.rs: input ended before a complete item is UnexpectedEof; admission_gate.rs admit_canonical maps decode failure to Malformed",
    ));
    entries.push(entry(
        "first-byte-only",
        "truncation",
        base[..1].to_vec(),
        "malformed",
        Some("unexpected end of input"),
        "canonical_cbor.rs: a map header without its entries is UnexpectedEof",
    ));
    entries.push(entry(
        "half-length-prefix",
        "truncation",
        base[..base.len() / 2].to_vec(),
        "malformed",
        Some("unexpected end of input"),
        "canonical_cbor.rs: any strict prefix of the single envelope item is incomplete",
    ));
    entries.push(entry(
        "one-byte-short",
        "truncation",
        base[..base.len() - 1].to_vec(),
        "malformed",
        Some("unexpected end of input"),
        "canonical_cbor.rs: the signature byte string is cut short, UnexpectedEof",
    ));
    let mut count_lie = base.clone();
    count_lie[0] = 0xa4; // envelope map claims a fourth entry that is absent
    entries.push(entry(
        "envelope-entry-count-lie",
        "truncation",
        count_lie,
        "malformed",
        Some("unexpected end of input"),
        "canonical_cbor.rs: a declared entry count beyond the input is UnexpectedEof",
    ));

    // --- Bad encodings ----------------------------------------------
    let mut trailing = base.clone();
    trailing.push(0x00);
    entries.push(entry(
        "trailing-garbage-byte",
        "bad-encoding",
        trailing,
        "malformed",
        Some("trailing bytes after the first item"),
        "canonical_cbor.rs decode_canonical: bytes after the first complete item are TrailingBytes",
    ));
    let mut indefinite = base.clone();
    indefinite[0] = 0xbf; // indefinite-length map header
    entries.push(entry(
        "indefinite-length-map",
        "bad-encoding",
        indefinite,
        "malformed",
        Some("indefinite-length items are not canonical"),
        "canonical_cbor.rs profile: definite lengths only; additional 31 is IndefiniteLength",
    ));
    // Payload byte-string header 0x4c (12 bytes) rewritten in the
    // two-byte length form 0x58 0x0c.
    let payload_at = find(&base, PAYLOAD);
    assert_eq!(base[payload_at - 1], 0x4c);
    let mut non_shortest_len = base[..payload_at - 1].to_vec();
    non_shortest_len.extend_from_slice(&[0x58, PAYLOAD.len() as u8]);
    non_shortest_len.extend_from_slice(&base[payload_at..]);
    entries.push(entry(
        "non-shortest-length-form",
        "bad-encoding",
        non_shortest_len,
        "malformed",
        Some("not in shortest form"),
        "canonical_cbor.rs profile: integers and length arguments use the shortest form; a longer form is NonShortestForm",
    ));
    // payload_length (12, encoded 0x0c) rewritten as 0x18 0x0c.
    let plen_key_at = find(&base, b"payload_length");
    let plen_value_at = plen_key_at + b"payload_length".len();
    assert_eq!(base[plen_value_at], PAYLOAD.len() as u8);
    let mut non_shortest_int = base[..plen_value_at].to_vec();
    non_shortest_int.extend_from_slice(&[0x18, PAYLOAD.len() as u8]);
    non_shortest_int.extend_from_slice(&base[plen_value_at + 1..]);
    entries.push(entry(
        "non-shortest-integer-form",
        "bad-encoding",
        non_shortest_int,
        "malformed",
        Some("not in shortest form"),
        "canonical_cbor.rs argument reader: a value below 24 in the one-byte form is NonShortestForm",
    ));
    // Domain text with an invalid UTF-8 byte.
    let domain_at = find(&base, DOMAIN.as_bytes());
    let mut bad_utf8 = base.clone();
    bad_utf8[domain_at] = 0xff;
    entries.push(entry(
        "invalid-utf8-in-domain",
        "bad-encoding",
        bad_utf8,
        "malformed",
        Some("not valid UTF-8"),
        "canonical_cbor.rs: text strings are always valid UTF-8; invalid bytes are InvalidUtf8",
    ));
    // Duplicate map key, hand-assembled from the decoded entries.
    let Value::Map(top) = decode_canonical(&base).unwrap() else {
        panic!("base envelope must decode to a map");
    };
    let mut dup = vec![0xa4u8];
    for (k, v) in [&top[0], &top[0], &top[1], &top[2]] {
        dup.extend_from_slice(&encode_canonical(k).unwrap());
        dup.extend_from_slice(&encode_canonical(v).unwrap());
    }
    entries.push(entry(
        "duplicate-envelope-key",
        "bad-encoding",
        dup,
        "malformed",
        Some("duplicate map key"),
        "canonical_cbor.rs profile: map keys are unique; a repeat is DuplicateKey",
    ));
    // Same entries, payload before body: keys out of canonical order.
    let mut out_of_order = vec![0xa3u8];
    for (k, v) in [&top[1], &top[0], &top[2]] {
        out_of_order.extend_from_slice(&encode_canonical(k).unwrap());
        out_of_order.extend_from_slice(&encode_canonical(v).unwrap());
    }
    entries.push(entry(
        "map-keys-out-of-order",
        "bad-encoding",
        out_of_order,
        "malformed",
        Some("not in canonical order"),
        "canonical_cbor.rs profile: map keys are sorted by their encoded bytes; out-of-order is KeysOutOfOrder",
    ));
    // Nesting bomb: 100 nested one-element arrays.
    let mut nesting = vec![0x81u8; 100];
    nesting.push(0x00);
    entries.push(entry(
        "nesting-depth-bomb",
        "bad-encoding",
        nesting,
        "malformed",
        Some("nesting exceeds"),
        "canonical_cbor.rs: nesting past MAX_NESTING_DEPTH is TooDeeplyNested, a typed error instead of a crash",
    ));
    // A CBOR tag as the whole input: outside the closed value model.
    entries.push(entry(
        "tag-form-as-envelope",
        "wrong-magic-version",
        vec![0xc0],
        "malformed",
        Some("unsupported CBOR form"),
        "canonical_cbor.rs closed value model: floats, tags and other major/additional forms are UnsupportedType",
    ));

    // --- Wrong magic / version --------------------------------------
    // Body "v": 1 -> 2 (the signature was valid over the v1 body;
    // decode refuses before any signature check runs).
    let version_at = find(&base, &[0x61, b'v', 0x01]);
    let mut wrong_version = base.clone();
    wrong_version[version_at + 2] = 0x02;
    entries.push(entry(
        "unsupported-body-version",
        "wrong-magic-version",
        wrong_version,
        "unsupported",
        Some("unsupported body version 2"),
        "signed_envelope.rs Body::from_value: a version other than BODY_VERSION is UnsupportedVersion; admission_gate.rs unsupported_envelope_feature maps it to Unsupported (stage 1, before signature verification)",
    ));
    // Suite text "ed25519" -> "ed25518": decodes, round-trips, then
    // stage 2 refuses the suite.
    let suite_at = find(&base, SUITE_ED25519.as_bytes());
    let mut wrong_suite = base.clone();
    let last = suite_at + SUITE_ED25519.len() - 1;
    wrong_suite[last] = b'8';
    entries.push(entry(
        "unsupported-suite",
        "wrong-magic-version",
        wrong_suite,
        "unsupported",
        Some("unsupported signature suite"),
        "signed_envelope.rs check_suite: a suite other than SUITE_ED25519 is UnsupportedSuite; admission_gate.rs map_verify_error maps it to Unsupported (stage 2)",
    ));
    // Payload-ID profile token "raw-blake3-256" -> "raw-blake3-257".
    let profile_at = find(&base, b"raw-blake3-256");
    let mut wrong_profile = base.clone();
    let last = profile_at + b"raw-blake3-256".len() - 1;
    wrong_profile[last] = b'7';
    entries.push(entry(
        "unknown-payload-profile-token",
        "wrong-magic-version",
        wrong_profile,
        "unsupported",
        None,
        "signed_envelope.rs content_id_from: an unknown profile token is IdShapeError::UnsupportedProfile at decode; admission_gate.rs unsupported_envelope_feature maps it to Unsupported",
    ));

    // --- Length mismatch --------------------------------------------
    // Payload byte-string header claims 2^40 bytes.
    let mut oversized = base[..payload_at - 1].to_vec();
    oversized.push(0x5b);
    oversized.extend_from_slice(&(1u64 << 40).to_be_bytes());
    oversized.extend_from_slice(&base[payload_at..]);
    entries.push(entry(
        "oversized-length-field",
        "length-mismatch",
        oversized,
        "malformed",
        Some("unexpected end of input"),
        "canonical_cbor.rs Reader::take: a length beyond the remaining input is UnexpectedEof",
    ));
    // Declared payload_length one larger than the carried payload,
    // edited in the raw bytes after signing: stage 2 checks length
    // before the signature, so the payload stage owns the refusal.
    let mut declared_longer = base.clone();
    declared_longer[plen_value_at] = PAYLOAD.len() as u8 + 1;
    entries.push(entry(
        "declared-length-exceeds-payload",
        "length-mismatch",
        declared_longer,
        "payload",
        Some("body commits"),
        "signed_envelope.rs check_payload: length is compared before the digest and before signature verification in Envelope::verify; admission_gate.rs maps PayloadLength to Payload (stage 2)",
    ));
    // A body committing 17 bytes for a 12-byte payload, signed
    // correctly over that body: the signature is valid, the length
    // commitment is not, and the payload stage still refuses first.
    let alice = key(11);
    let mut lying_body = base_body("alice", &alice, PAYLOAD);
    lying_body.payload_length = PAYLOAD.len() as u64 + 5;
    let signature = alice
        .sign(&signature_preimage(&lying_body).unwrap())
        .to_bytes();
    let lying = Envelope {
        body: lying_body,
        payload: PAYLOAD.to_vec(),
        signature,
    };
    entries.push(entry(
        "valid-signature-over-length-lying-body",
        "length-mismatch",
        lying.canonical_bytes().unwrap(),
        "payload",
        Some("body commits 17"),
        "admission_gate.rs stage order: signature and payload verification is one stage and check_payload compares length first, so a valid signature cannot rescue a false length commitment",
    ));
    // One payload byte flipped: length still matches, digest does not.
    let mut flipped_payload = base.clone();
    flipped_payload[payload_at] ^= 0x01;
    entries.push(entry(
        "payload-byte-flip-digest-mismatch",
        "length-mismatch",
        flipped_payload,
        "payload",
        None,
        "signed_envelope.rs check_payload: the payload is verified against the committed payload ID; admission_gate.rs maps DigestMismatch to Payload (stage 2)",
    ));

    // --- Mutated optional fields ------------------------------------
    entries.push(entry(
        "unknown-envelope-field",
        "mutated-optional-fields",
        value_mutation(&base, |entries| {
            entries.push((Value::Text("zz_unknown".to_string()), Value::UInt(0)));
        }),
        "malformed",
        Some("unknown critical field"),
        "signed_envelope.rs: every V1 field is critical, a reader rejects any field it does not know (UnknownCriticalField)",
    ));
    entries.push(entry(
        "unknown-body-field",
        "mutated-optional-fields",
        body_mutation(&base, |entries| {
            entries.push((Value::Text("zz_unknown".to_string()), Value::UInt(0)));
        }),
        "malformed",
        Some("unknown critical field"),
        "signed_envelope.rs Fields::new: unknown body fields reject as UnknownCriticalField (invariant 7 in admission_gate.rs stage 1)",
    ));
    entries.push(entry(
        "subject-with-short-digest",
        "mutated-optional-fields",
        body_mutation(&base, |entries| {
            entries.push((
                Value::Text("subject".to_string()),
                Value::Map(vec![
                    (Value::Text("digest".to_string()), Value::Bytes(vec![0u8; 31])),
                    (
                        Value::Text("profile".to_string()),
                        Value::Text("raw-blake3-256".to_string()),
                    ),
                ]),
            ));
        }),
        "malformed",
        Some("field subject: has the wrong length"),
        "signed_envelope.rs fixed_bytes: a digest that is not 32 bytes is a Field error at decode (stage 1)",
    ));
    entries.push(entry(
        "graph-with-short-bytes",
        "mutated-optional-fields",
        body_mutation(&base, |entries| {
            entries.push((Value::Text("graph".to_string()), Value::Bytes(vec![0u8; 31])));
        }),
        "malformed",
        Some("field graph: has the wrong length"),
        "signed_envelope.rs: graph is a LogicalGraphId over exactly DIGEST_BYTES; any other length is a Field error at decode (stage 1)",
    ));
    entries.push(entry(
        "subject-encoded-as-null",
        "mutated-optional-fields",
        body_mutation(&base, |entries| {
            entries.push((Value::Text("subject".to_string()), Value::Null));
        }),
        "malformed",
        Some("field subject: must be a map"),
        "signed_envelope.rs module docs: absent optional fields are omitted, never encoded as null, so each value has exactly one encoding",
    ));

    // --- Combinations ------------------------------------------------
    // One signature byte flipped: everything semantic passes, the
    // signature stage refuses.
    let mut flipped_signature = base.clone();
    let n = flipped_signature.len();
    flipped_signature[n - 1] ^= 0x01;
    entries.push(entry(
        "signature-byte-flip",
        "combination",
        flipped_signature,
        "bad_signature",
        Some("signature does not verify"),
        "admission_gate.rs stage 2: Envelope::verify ends in strict signature verification; a flipped signature byte is BadSignature",
    ));
    // Body key replaced by bob's registered key in the raw bytes;
    // alice's signature no longer verifies against the body key.
    let key_at = find(&base, &alice_key);
    let mut swapped_key = base.clone();
    swapped_key[key_at..key_at + 32].copy_from_slice(&bob_key);
    entries.push(entry(
        "body-key-substitution",
        "combination",
        swapped_key,
        "bad_signature",
        Some("signature does not verify"),
        "signed_envelope.rs Envelope::verify: the signature is verified against the body's key, so substituting the key is a signature failure (stage 2), reached before signer binding (stage 3)",
    ));
    // signer_id rewritten to an unregistered signer and the body
    // re-signed with the body key: stages 1-2 pass, stage 3 refuses.
    let carol = Envelope::sign(
        base_body("carol", &alice, PAYLOAD),
        PAYLOAD.to_vec(),
        &alice,
    )
    .unwrap();
    entries.push(entry(
        "unregistered-signer-resigned",
        "combination",
        carol.canonical_bytes().unwrap(),
        "signer_binding",
        Some("is not registered in the directory"),
        "admission_gate.rs stage 3: the gate refuses any signer the directory does not know (SignerBinding)",
    ));

    entries
}

#[test]
fn base_envelope_is_valid_and_round_trips() {
    let base = base_envelope();
    let bytes = base.canonical_bytes().unwrap();
    // The canonical profile is a fixed point: decode + re-encode is
    // the identity, which every mutation recipe relies on.
    let decoded = decode_canonical(&bytes).unwrap();
    assert_eq!(encode_canonical(&decoded).unwrap(), bytes);
    let receipt = gate().admit_canonical(&bytes, &context()).unwrap();
    assert_eq!(receipt.signer_id(), "alice");
    assert_eq!(receipt.payload_length(), PAYLOAD.len() as u64);
}

#[test]
fn every_strict_prefix_of_the_base_envelope_is_refused_as_malformed() {
    // Truncation sweep: every prefix length class, not samples. A
    // strict prefix can never complete the single envelope item, so
    // the canonical decoder refuses it and stage 1 owns the refusal.
    let base = base_envelope().canonical_bytes().unwrap();
    let g = gate();
    let ctx = context();
    for len in 0..base.len() {
        let err = match g.admit_canonical(&base[..len], &ctx) {
            Ok(receipt) => panic!("prefix of {len} bytes admitted: {receipt:?}"),
            Err(err) => err,
        };
        assert_eq!(err.class(), "malformed", "prefix length {len}");
    }
}

#[test]
fn malformed_corpus_entries_are_refused_with_their_contract_class() {
    let g = gate();
    let ctx = context();
    let entries = corpus();
    assert!(entries.len() >= 25, "corpus size {}", entries.len());
    for e in &entries {
        let err = match g.admit_canonical(&e.bytes, &ctx) {
            Ok(receipt) => panic!("corpus entry {:?} was admitted: {receipt:?}", e.name),
            Err(err) => err,
        };
        assert_eq!(
            err.class(),
            e.expected_class,
            "corpus entry {:?} (contract: {})",
            e.name,
            e.contract
        );
        if let Some(part) = e.display_part {
            let text = err.to_string();
            assert!(
                text.contains(part),
                "corpus entry {:?}: refusal {text:?} does not name {part:?} (contract: {})",
                e.name,
                e.contract
            );
        }
    }
}

#[test]
fn corpus_covers_the_five_required_mutation_classes() {
    let entries = corpus();
    for required in [
        "truncation",
        "length-mismatch",
        "bad-encoding",
        "wrong-magic-version",
        "mutated-optional-fields",
    ] {
        assert!(
            entries.iter().any(|e| e.class_tag == required),
            "corpus has no entry in class {required}"
        );
    }
}
