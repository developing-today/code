//! ID-ENV/1 first slice (#21548): the #5808 D6 golden frame vectors,
//! the canonical envelope's golden vector, the signed reply route, the
//! capability chain, receipt-time admission, and cross-carrier parity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CanonicalIngress, CapabilityChainV1, ENV_VERSION, EXT_REPLY_ROUTE, EnvelopeError,
    EnvelopeFieldsV1, IngressConsumer, IngressError, IngressOutcome, JournalBuffer,
    JournalBufferError, JournalLinkV1, PayloadV1, ReplyRouteV1, TransportIngress,
    check_carrier_floor, check_reply_route_floor, open_frame,
};
use id_sync::envelope_net::{Reply, reply_for_id_env_ingress};
use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{
    ErrorCode, FLAG_ENCRYPTED, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES,
};
use proptest::{prop_assert, prop_assert_eq};

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn frame(
    minor: u16,
    kind: u16,
    flags: u8,
    sender: u8,
    recipient: Option<u8>,
    stream: u64,
    seq: u64,
) -> FrameV1 {
    FrameV1 {
        major: 1,
        minor,
        kind,
        flags,
        sender: [sender; 32],
        recipient: recipient.map(|r| [r; 32]),
        stream_id: stream,
        sequence: seq,
        timestamp_ms: 0,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

const VECTOR_A: &str =
    "010000000000000000000000000000000000000000000000000000000000000000000000000000000000";
const VECTOR_B: &str = "01000202111111111111111111111111111111111111111111111111111111111111111101222222222222222222222222222222222222222222222222222222222222222201000000026869";
const VECTOR_C: &str = "01010304aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa01bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb092a00010102dead0200ff";
const VECTOR_D: &str =
    "01000500777777777777777777777777777777777777777777777777777777777777777700030300000101";

fn d6_vectors() -> Vec<(&'static str, FrameV1, usize)> {
    let a = frame(0, 0, 0x00, 0x00, None, 0, 0);
    let mut b = frame(0, 2, 0x02, 0x11, Some(0x22), 1, 0);
    b.payload = b"hi".to_vec();
    let mut c = frame(1, 3, 0x04, 0xAA, Some(0xBB), 9, 42);
    c.extensions = vec![(0x0001, vec![0xDE, 0xAD])];
    c.payload = vec![0x00, 0xFF];
    let mut d = frame(0, 5, 0x00, 0x77, None, 3, 3);
    d.payload = vec![0x01];
    vec![
        (VECTOR_A, a, 42),
        (VECTOR_B, b, 76),
        (VECTOR_C, c, 80),
        (VECTOR_D, d, 43),
    ]
}

#[test]
fn d6_golden_frame_vectors_are_reproduced_byte_for_byte() {
    for (vector, value, len) in d6_vectors() {
        let bytes = value.encode().unwrap();
        assert_eq!(hex(&bytes), vector);
        assert_eq!(bytes.len(), len);
        assert_eq!(FrameV1::decode(&unhex(vector)).unwrap(), value);
    }
}

#[test]
fn d6_negative_vectors_are_decode_errors() {
    let mut truncated = unhex(VECTOR_B);
    truncated.pop();
    assert_eq!(FrameV1::decode(&truncated), Err(FrameError::Truncated));
    assert_eq!(FrameError::Truncated.code(), ErrorCode::TruncatedFrame);

    let mut trailing = unhex(VECTOR_A);
    trailing.push(0);
    assert_eq!(FrameV1::decode(&trailing), Err(FrameError::Trailing(1)));

    // An unassigned kind decodes for a relay, which forwards it opaquely,
    // and is the unknown-type error at an endpoint.
    let mut unknown = unhex(VECTOR_A);
    unknown[2] = 0x7F;
    let relayed = FrameV1::decode(&unknown).unwrap();
    assert_eq!(relayed.encode().unwrap(), unknown);
    let err = relayed.endpoint_kind().unwrap_err();
    assert_eq!(err, FrameError::UnknownKind(0x7F));
    assert_eq!(err.code(), ErrorCode::UnknownType);

    let oversized = vec![0_u8; MAX_FRAME_BYTES + 1];
    let err = FrameV1::decode(&oversized).unwrap_err();
    assert_eq!(err, FrameError::Oversized(MAX_FRAME_BYTES + 1));
    assert_eq!(err.code(), ErrorCode::OversizedFrame);

    // A payload length prefix larger than the remaining bytes.
    let mut overrun = unhex(VECTOR_A);
    *overrun.last_mut().unwrap() = 0x05;
    assert!(FrameV1::decode(&overrun).is_err());

    // A second spelling of the major (non-minimal varint 0x81 0x00).
    let mut padded = unhex(VECTOR_A);
    padded.splice(0..1, [0x81, 0x00]);
    assert!(FrameV1::decode(&padded).is_err());

    let mut major_two = unhex(VECTOR_A);
    major_two[0] = 0x02;
    let err = FrameV1::decode(&major_two).unwrap_err();
    assert_eq!(err, FrameError::UnsupportedMajor(2));
    assert_eq!(err.code(), ErrorCode::UnsupportedVersion);

    let mut reserved = frame(0, 0, 0, 0, None, 0, 0);
    reserved.extensions.push((0, vec![]));
    assert_eq!(reserved.encode(), Err(FrameError::ReservedExtension));
}

#[test]
fn discriminants_are_pinned() {
    let kinds = [
        (FrameKind::CapabilityNegotiation, 0),
        (FrameKind::Handshake, 1),
        (FrameKind::Direct, 2),
        (FrameKind::Relayed, 3),
        (FrameKind::Control, 4),
        (FrameKind::Error, 5),
        (FrameKind::Diagnostic, 6),
    ];
    for (kind, value) in kinds {
        assert_eq!(kind.wire(), value);
        assert_eq!(FrameKind::from_wire(value), Some(kind));
    }
    assert_eq!(FrameKind::from_wire(7), None);

    let bodies = [
        BodyKindV1::WorldAction,
        BodyKindV1::JournalAppend,
        BodyKindV1::CapDelegate,
        BodyKindV1::CapRevoke,
        BodyKindV1::SyncRange,
        BodyKindV1::ReceiptAck,
    ];
    for (index, body) in bodies.into_iter().enumerate() {
        assert_eq!(
            postcard::to_allocvec(&body).unwrap(),
            vec![u8::try_from(index).unwrap()]
        );
    }
}

fn key(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

fn pubkey(byte: u8) -> [u8; 32] {
    key(byte).verifying_key().to_bytes()
}

/// root (key 1) -> delegate (key 2) -> issuer (key 3).
fn chain() -> CapabilityChainV1 {
    let mut chain = CapabilityChainV1 {
        root_issuer: pubkey(1),
        root_scope: vec!["world.move".to_owned(), "world.read".to_owned()],
        root_expires_at_ms: 2_000_000,
        links: Vec::new(),
    };
    chain
        .delegate(
            &key(1),
            pubkey(2),
            vec!["world.move".to_owned(), "world.read".to_owned()],
            1_900_000,
        )
        .unwrap();
    chain
        .delegate(&key(2), pubkey(3), vec!["world.move".to_owned()], 1_800_000)
        .unwrap();
    chain
}

fn route() -> ReplyRouteV1 {
    ReplyRouteV1 {
        adapter: "https-sse".to_owned(),
        address: b"/id/session/42/stream".to_vec(),
        min_security_tier: 2,
        correlation: Some(vec![0x42]),
    }
}

fn fields(nonce: u64, id: u8, payload: &[u8]) -> EnvelopeFieldsV1 {
    EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id: [id; 16],
        issuer: pubkey(3),
        audience: AudienceV1::World([0x57; 32]),
        reply_route_hash: Some(route().hash().unwrap()),
        capability_proof: chain(),
        body_kind: BodyKindV1::WorldAction,
        journal_link: None,
        not_before_ms: 1_000_000,
        expires_at_ms: 1_700_000,
        replay_nonce: nonce,
        payload: PayloadV1::Inline(payload.to_vec()),
    }
}

fn envelope() -> CanonicalEnvelopeV1 {
    fields(1, 0xE1, b"e2e4").sign(&key(3)).unwrap()
}

fn carrier_frame() -> FrameV1 {
    let mut frame = frame(0, 2, 0x00, 0x33, Some(0x44), 7, 0);
    frame.timestamp_ms = 1_234_567;
    frame
}

/// The envelope's golden bytes: Ed25519 is deterministic, so fixed keys
/// and fields pin one exact byte string. A change here is a format
/// change and needs the major bump of #5809 D1.
const GOLDEN_ENVELOPE_BLAKE3: &str =
    "16976a3a5b1a4ed46ea0468c4513c98674241ddf9556ed42033629dc9821c932";
/// The golden frame carrying that envelope and its signed reply route.
const GOLDEN_FRAME_BLAKE3: &str =
    "f789cb236ec26a736a07cd9378416e1f46c0aef8d6126d01d1359ef81603e1ee";

#[test]
fn golden_envelope_and_frame_are_pinned() {
    let envelope = envelope();
    let bytes = envelope.encode().unwrap();
    let frame = envelope.to_frame(carrier_frame(), Some(&route())).unwrap();
    let envelope_digest = blake3::hash(&bytes).to_hex().to_string();
    let frame_digest = blake3::hash(&frame).to_hex().to_string();
    println!(
        "GOLDEN envelope len={} blake3={envelope_digest}",
        bytes.len()
    );
    println!("GOLDEN envelope hex={}", hex(&bytes));
    println!("GOLDEN frame len={} blake3={frame_digest}", frame.len());
    assert_eq!(envelope_digest, GOLDEN_ENVELOPE_BLAKE3);
    assert_eq!(frame_digest, GOLDEN_FRAME_BLAKE3);
}

#[test]
fn envelope_round_trips_exactly_and_verifies() {
    let envelope = envelope();
    envelope.verify().unwrap();
    let bytes = envelope.encode().unwrap();
    assert_eq!(CanonicalEnvelopeV1::decode(&bytes).unwrap(), envelope);
    // The signature is the last 64 bytes, after postcard(fields).
    assert_eq!(&bytes[bytes.len() - 64..], &envelope.signature.0);

    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(matches!(
        CanonicalEnvelopeV1::decode(&trailing),
        Err(EnvelopeError::Malformed(_))
    ));
    let mut truncated = bytes;
    truncated.pop();
    assert!(CanonicalEnvelopeV1::decode(&truncated).is_err());
}

#[test]
fn any_change_after_signing_breaks_the_signature() {
    let mut tampered = envelope();
    tampered.fields.replay_nonce += 1;
    assert_eq!(tampered.verify(), Err(EnvelopeError::BadSignature));

    let mut bad_sig = envelope();
    bad_sig.signature.0[0] ^= 1;
    assert_eq!(bad_sig.verify(), Err(EnvelopeError::BadSignature));

    // Signing as someone other than the issuer is refused up front.
    assert_eq!(
        fields(1, 1, b"x").sign(&key(9)).unwrap_err(),
        EnvelopeError::BadSignature
    );

    let mut version = fields(1, 1, b"x");
    version.env_version = 2;
    let signed = version.sign(&key(3)).unwrap();
    assert_eq!(signed.verify(), Err(EnvelopeError::UnsupportedVersion(2)));
}

#[test]
fn the_reply_route_is_bound_into_the_signature() {
    let envelope = envelope();
    let bytes = envelope.to_frame(carrier_frame(), Some(&route())).unwrap();
    let (opened, opened_route) = open_frame(&bytes).unwrap();
    assert_eq!(opened, envelope);
    assert_eq!(opened_route, Some(route()));

    // A relay redirects the reply to its own address.
    let mut hijacked = FrameV1::decode(&bytes).unwrap();
    let mut evil = route();
    evil.address = b"https://attacker.example/hook".to_vec();
    hijacked.extensions = vec![(EXT_REPLY_ROUTE, evil.encode().unwrap())];
    assert!(matches!(
        open_frame(&hijacked.encode().unwrap()),
        Err(EnvelopeError::ReplyRoute(_))
    ));

    // A relay strips the route.
    let mut stripped = FrameV1::decode(&bytes).unwrap();
    stripped.extensions.clear();
    assert!(matches!(
        open_frame(&stripped.encode().unwrap()),
        Err(EnvelopeError::ReplyRoute(_))
    ));

    // A relay adds a route to an envelope that signed none.
    let mut unrouted = fields(2, 2, b"x");
    unrouted.reply_route_hash = None;
    let unrouted = unrouted.sign(&key(3)).unwrap();
    let plain = unrouted.to_frame(carrier_frame(), None).unwrap();
    assert_eq!(open_frame(&plain).unwrap().1, None);
    let mut added = FrameV1::decode(&plain).unwrap();
    added
        .extensions
        .push((EXT_REPLY_ROUTE, route().encode().unwrap()));
    assert!(matches!(
        open_frame(&added.encode().unwrap()),
        Err(EnvelopeError::ReplyRoute(_))
    ));

    // Two route extensions have no single meaning.
    let mut doubled = FrameV1::decode(&bytes).unwrap();
    doubled
        .extensions
        .push((EXT_REPLY_ROUTE, route().encode().unwrap()));
    assert!(open_frame(&doubled.encode().unwrap()).is_err());

    // The sender cannot attach a route other than the one it signed.
    assert!(matches!(
        envelope.to_frame(carrier_frame(), Some(&evil)),
        Err(EnvelopeError::ReplyRoute(_))
    ));
    assert!(matches!(
        envelope.to_frame(carrier_frame(), None),
        Err(EnvelopeError::ReplyRoute(_))
    ));

    // Unrelated extensions ride along untouched.
    let mut extra = carrier_frame();
    extra.extensions.push((0x8001, vec![1, 2, 3]));
    let with_extra = envelope.to_frame(extra, Some(&route())).unwrap();
    assert!(open_frame(&with_extra).is_ok());
}

fn resign(mut fields: EnvelopeFieldsV1, chain: CapabilityChainV1) -> CanonicalEnvelopeV1 {
    fields.capability_proof = chain;
    fields.sign(&key(3)).unwrap()
}

#[test]
fn the_capability_chain_attenuates_monotonically() {
    chain().verify().unwrap();
    assert_eq!(chain().holder(), pubkey(3));
    assert_eq!(chain().effective_scope(), ["world.move".to_owned()]);

    // Widening the scope at a link.
    let mut wide = chain();
    wide.links[1].scope = vec!["world.admin".to_owned()];
    assert!(matches!(
        resign(fields(1, 1, b"x"), wide).verify(),
        Err(EnvelopeError::Chain(_))
    ));

    // A link that outlives its parent, re-signed by its real delegator.
    let mut long = CapabilityChainV1 {
        links: Vec::new(),
        ..chain()
    };
    long.delegate(&key(1), pubkey(3), vec!["world.move".to_owned()], 2_500_000)
        .unwrap();
    assert!(matches!(long.verify(), Err(EnvelopeError::Chain(_))));
    // An unbounded link under a bounded root also outlives it.
    let mut unbounded = CapabilityChainV1 {
        links: Vec::new(),
        ..chain()
    };
    unbounded
        .delegate(&key(1), pubkey(3), vec!["world.move".to_owned()], 0)
        .unwrap();
    assert!(matches!(unbounded.verify(), Err(EnvelopeError::Chain(_))));

    // A link forged by someone other than the holder.
    let mut forged = chain();
    assert!(forged.delegate(&key(9), pubkey(3), vec![], 1).is_err());
    forged.links[1].delegator = pubkey(9);
    assert!(matches!(forged.verify(), Err(EnvelopeError::Chain(_))));

    // A tampered link signature.
    let mut tampered = chain();
    tampered.links[0].signature.0[5] ^= 1;
    assert!(matches!(tampered.verify(), Err(EnvelopeError::Chain(_))));

    // A scope that is not sorted and unique.
    let mut unsorted = chain();
    unsorted.root_scope = vec!["world.read".to_owned(), "world.move".to_owned()];
    assert!(matches!(unsorted.verify(), Err(EnvelopeError::Chain(_))));

    // The issuer must hold the chain's final grant.
    let mut short = chain();
    short.links.pop();
    assert!(matches!(
        resign(fields(1, 1, b"x"), short).verify(),
        Err(EnvelopeError::Chain(_))
    ));
}

#[test]
fn admission_enforces_window_revocation_and_replay_at_receipt() {
    let never = |_: &[u8; 32]| false;
    let now = 1_500_000;
    let mut admission = Admission::new();
    let first = envelope();
    assert_eq!(admission.admit(&first, now, never), Ok(Admitted::Fresh));
    // The same envelope again (an at-least-once redelivery).
    assert_eq!(admission.admit(&first, now, never), Ok(Admitted::Duplicate));
    // A different envelope reusing the ID.
    let conflicting = fields(5, 0xE1, b"d2d4").sign(&key(3)).unwrap();
    assert_eq!(
        admission.admit(&conflicting, now, never),
        Err(AdmissionError::Conflict)
    );
    // A new ID with a nonce that does not advance.
    let stale = fields(1, 0xE2, b"x").sign(&key(3)).unwrap();
    assert_eq!(
        admission.admit(&stale, now, never),
        Err(AdmissionError::StaleNonce { nonce: 1, last: 1 })
    );
    let next = fields(2, 0xE3, b"x").sign(&key(3)).unwrap();
    assert_eq!(admission.admit(&next, now, never), Ok(Admitted::Fresh));
    // Another audience keeps its own nonce sequence.
    let mut other = fields(1, 0xE4, b"x");
    other.audience = AudienceV1::GraphNamespace("chess".to_owned());
    assert_eq!(
        admission.admit(&other.sign(&key(3)).unwrap(), now, never),
        Ok(Admitted::Fresh)
    );

    let mut fresh = Admission::new();
    assert_eq!(
        fresh.admit(&first, 999_999, never),
        Err(AdmissionError::NotYetValid(1_000_000))
    );
    assert_eq!(
        fresh.admit(&first, 1_700_001, never),
        Err(AdmissionError::Expired(1_700_000))
    );

    // The chain's earliest expiry bounds an envelope that claims longer.
    let mut outliving = fields(1, 0xE5, b"x");
    outliving.expires_at_ms = 0;
    let outliving = outliving.sign(&key(3)).unwrap();
    assert_eq!(
        fresh.admit(&outliving, 1_800_001, never),
        Err(AdmissionError::Expired(1_800_000))
    );

    // A link revoked while the envelope was in flight.
    let revoked_link = chain().cap_ids().unwrap()[2];
    assert_eq!(
        fresh.admit(&first, now, |cap| *cap == revoked_link),
        Err(AdmissionError::Revoked(revoked_link))
    );
    let root = chain().root_cap_id().unwrap();
    assert_eq!(
        fresh.admit(&first, now, |cap| *cap == root),
        Err(AdmissionError::Revoked(root))
    );

    // Nonce 0 is only for journal-ordered envelopes.
    let mut zero = fields(0, 0xE6, b"x");
    assert_eq!(
        fresh.admit(&zero.clone().sign(&key(3)).unwrap(), now, never),
        Err(AdmissionError::UnorderedZeroNonce)
    );
    zero.body_kind = BodyKindV1::JournalAppend;
    zero.journal_link = Some(JournalLinkV1 {
        start_id: [1; 32],
        prev_hash: [0; 32],
        seq: 0,
    });
    let journal = zero.sign(&key(3)).unwrap();
    assert_eq!(fresh.admit(&journal, now, never), Ok(Admitted::Fresh));
    assert_eq!(fresh.admit(&journal, now, never), Ok(Admitted::Duplicate));

    let first_hash = journal.content_hash().unwrap();
    let mut second_fields = fields(0, 0xE7, b"second");
    second_fields.body_kind = BodyKindV1::JournalAppend;
    second_fields.journal_link = Some(JournalLinkV1 {
        start_id: [1; 32],
        prev_hash: first_hash,
        seq: 1,
    });
    let second = second_fields.sign(&key(3)).unwrap();
    assert_eq!(fresh.admit(&second, now, never), Ok(Admitted::Fresh));

    let mut gap_fields = fields(0, 0xE8, b"gap");
    gap_fields.body_kind = BodyKindV1::JournalAppend;
    gap_fields.journal_link = Some(JournalLinkV1 {
        start_id: [1; 32],
        prev_hash: second.content_hash().unwrap(),
        seq: 3,
    });
    assert_eq!(
        fresh.admit(&gap_fields.sign(&key(3)).unwrap(), now, never),
        Err(AdmissionError::JournalGap {
            expected: 2,
            received: 3,
        })
    );

    let mut fork_fields = fields(0, 0xE9, b"fork");
    fork_fields.body_kind = BodyKindV1::JournalAppend;
    fork_fields.journal_link = Some(JournalLinkV1 {
        start_id: [1; 32],
        prev_hash: [0xFF; 32],
        seq: 2,
    });
    assert_eq!(
        fresh.admit(&fork_fields.sign(&key(3)).unwrap(), now, never),
        Err(AdmissionError::JournalFork(2))
    );

    let mut third_fields = fields(0, 0xEB, b"third");
    third_fields.body_kind = BodyKindV1::JournalAppend;
    third_fields.journal_link = Some(JournalLinkV1 {
        start_id: [1; 32],
        prev_hash: second.content_hash().unwrap(),
        seq: 2,
    });
    let third = third_fields.sign(&key(3)).unwrap();
    assert_eq!(fresh.admit(&third, now, never), Ok(Admitted::Fresh));

    let mut reused_seq_fields = fields(0, 0xEC, b"sequence reuse");
    reused_seq_fields.body_kind = BodyKindV1::JournalAppend;
    reused_seq_fields.journal_link = Some(JournalLinkV1 {
        start_id: [1; 32],
        prev_hash: second.content_hash().unwrap(),
        seq: 2,
    });
    assert_eq!(
        fresh.admit(&reused_seq_fields.sign(&key(3)).unwrap(), now, never),
        Err(AdmissionError::JournalConflict(2))
    );

    let mut genesis_fork = fields(0, 0xEA, b"bad genesis");
    genesis_fork.body_kind = BodyKindV1::JournalAppend;
    genesis_fork.journal_link = Some(JournalLinkV1 {
        start_id: [2; 32],
        prev_hash: [1; 32],
        seq: 0,
    });
    assert_eq!(
        fresh.admit(&genesis_fork.sign(&key(3)).unwrap(), now, never),
        Err(AdmissionError::JournalFork(0))
    );
}

proptest::proptest! {
    #[test]
    fn rejecting_any_forward_journal_gap_preserves_the_expected_head(received in 2_u64..u64::MAX) {
        let mut admission = Admission::new();
        let now = 1_500_000;
        let never = |_: &[u8; 32]| false;

        let mut genesis_fields = fields(0, 0xF0, b"genesis");
        genesis_fields.body_kind = BodyKindV1::JournalAppend;
        genesis_fields.journal_link = Some(JournalLinkV1 {
            start_id: [0xF1; 32],
            prev_hash: [0; 32],
            seq: 0,
        });
        let genesis = genesis_fields.sign(&key(3)).unwrap();
        assert_eq!(admission.admit(&genesis, now, never), Ok(Admitted::Fresh));

        let mut gap_fields = fields(0, 0xF2, b"gap");
        gap_fields.body_kind = BodyKindV1::JournalAppend;
        gap_fields.journal_link = Some(JournalLinkV1 {
            start_id: [0xF1; 32],
            prev_hash: genesis.content_hash().unwrap(),
            seq: received,
        });
        assert_eq!(
            admission.admit(&gap_fields.sign(&key(3)).unwrap(), now, never),
            Err(AdmissionError::JournalGap {
                expected: 1,
                received,
            })
        );

        let mut next_fields = fields(0, 0xF3, b"next");
        next_fields.body_kind = BodyKindV1::JournalAppend;
        next_fields.journal_link = Some(JournalLinkV1 {
            start_id: [0xF1; 32],
            prev_hash: genesis.content_hash().unwrap(),
            seq: 1,
        });
        assert_eq!(
            admission.admit(&next_fields.sign(&key(3)).unwrap(), now, never),
            Ok(Admitted::Fresh)
        );
    }
}

#[test]
fn bounded_journal_buffer_releases_a_contiguous_chain_after_its_gap_arrives() {
    // Oracle: the signed envelopes' journal sequence and predecessor hashes
    // define the only valid release order, independently of arrival order.
    let make_entry = |seq: u64, previous: [u8; 32], id: u8| {
        let mut entry = fields(0, id, &[id]);
        entry.body_kind = BodyKindV1::JournalAppend;
        entry.journal_link = Some(JournalLinkV1 {
            start_id: [0xA1; 32],
            prev_hash: previous,
            seq,
        });
        entry.sign(&key(3)).unwrap()
    };

    let first = make_entry(0, [0; 32], 0xA2);
    let second = make_entry(1, first.content_hash().unwrap(), 0xA3);
    let third = make_entry(2, second.content_hash().unwrap(), 0xA4);
    let mut buffer = JournalBuffer::new(4);

    assert!(buffer.push(third.clone()).unwrap().is_empty());
    assert!(buffer.push(second.clone()).unwrap().is_empty());
    assert_eq!(buffer.buffered_len(), 2);
    let released = buffer.push(first.clone()).unwrap();
    assert_eq!(
        released
            .iter()
            .map(|entry| entry.fields.journal_link.as_ref().unwrap().seq)
            .collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    assert_eq!(
        released
            .iter()
            .map(CanonicalEnvelopeV1::content_hash)
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        vec![
            first.content_hash().unwrap(),
            second.content_hash().unwrap(),
            third.content_hash().unwrap()
        ]
    );
    assert_eq!(buffer.buffered_len(), 0);
}

#[test]
fn canonical_ingress_buffers_carrier_arrival_and_admits_the_released_journal_in_order() {
    // Oracle: the signed journal links define order regardless of carrier arrival;
    // admission must receive only the contiguous prefix and mark exact replay duplicate.
    let make_entry = |seq: u64, previous: [u8; 32], id: u8| {
        let mut entry = fields(0, id, &[id]);
        entry.body_kind = BodyKindV1::JournalAppend;
        entry.journal_link = Some(JournalLinkV1 {
            start_id: [0xD1; 32],
            prev_hash: previous,
            seq,
        });
        entry.sign(&key(3)).unwrap()
    };
    let first = make_entry(0, [0; 32], 0xD2);
    let second = make_entry(1, first.content_hash().unwrap(), 0xD3);
    let unit = |entry: &CanonicalEnvelopeV1| {
        let frame_bytes = entry.to_frame(carrier_frame(), Some(&route())).unwrap();
        carrier::wrap(CarrierClass::Text, &frame_bytes).unwrap()
    };
    let first_unit = unit(&first);
    let second_unit = unit(&second);
    let mut ingress = CanonicalIngress::new(4);

    assert_eq!(
        ingress.receive("email", 1, &second_unit, 1_200_000, |_| false),
        Ok(IngressOutcome::Buffered { waiting: 1 })
    );
    assert_eq!(
        ingress.receive("email", 1, &first_unit, 1_200_000, |_| false),
        Ok(IngressOutcome::Admitted(vec![
            Admitted::Fresh,
            Admitted::Fresh
        ]))
    );
    assert_eq!(
        ingress.receive("email", 1, &first_unit, 1_200_000, |_| false),
        Ok(IngressOutcome::Admitted(vec![Admitted::Duplicate]))
    );
}

#[test]
fn canonical_ingress_does_not_trust_an_unsigned_encrypted_frame_flag_for_its_floor() {
    // Oracle: carrier floors use the registered carrier tier unless encryption
    // has separate proof; a mutable frame flag alone cannot raise that tier.
    let mut carrier_frame = carrier_frame();
    carrier_frame.flags |= FLAG_ENCRYPTED;
    let frame_bytes = envelope().to_frame(carrier_frame, Some(&route())).unwrap();
    let unit = carrier::wrap(CarrierClass::Text, &frame_bytes).unwrap();
    let mut ingress = CanonicalIngress::new(4);

    assert_eq!(
        ingress.receive("email", 2, &unit, 1_200_000, |_| false),
        Err(IngressError::Envelope(EnvelopeError::CarrierDowngrade {
            carrier: "email".to_owned(),
            tier: 1,
            required: 2,
        }))
    );
}

/// A transport consumer that records every routed envelope in order.
#[derive(Debug, Default)]
struct RecordingConsumer(Vec<([u8; 16], Admitted)>);

impl IngressConsumer for RecordingConsumer {
    fn consume(&mut self, envelope: &CanonicalEnvelopeV1, admitted: Admitted) {
        self.0.push((envelope.fields.envelope_id, admitted));
    }
}

#[test]
fn quic_ingress_reply_distinguishes_fresh_and_duplicate_deliveries() {
    // Oracle: the shared ingress verdict determines the transport reply;
    // only a freshly admitted envelope is applied, while exact redelivery is
    // acknowledged as a duplicate without changing its meaning.
    let frame_bytes = envelope()
        .to_frame(carrier_frame(), Some(&route()))
        .unwrap();
    let unit = carrier::wrap(CarrierClass::Stream, &frame_bytes).unwrap();
    let tier = carrier::security_tier_of("quic").unwrap();
    let mut transport = TransportIngress::new("quic", tier, 4, RecordingConsumer::default());

    assert!(matches!(
        reply_for_id_env_ingress(&mut transport, &unit, 1_200_000, |_| false),
        Reply::Applied
    ));
    assert_eq!(transport.consumer().0, vec![([0xE1; 16], Admitted::Fresh)]);
    assert!(matches!(
        reply_for_id_env_ingress(&mut transport, &unit, 1_200_000, |_| false),
        Reply::Duplicate
    ));
    assert_eq!(
        transport.consumer().0,
        vec![
            ([0xE1; 16], Admitted::Fresh),
            ([0xE1; 16], Admitted::Duplicate)
        ]
    );
}

#[test]
fn quic_ingress_reply_retries_buffer_pressure_and_refuses_invalid_frames() {
    // Oracle: unresolved or capacity-blocked journal entries are retryable;
    // malformed carrier units and other invalid ingress are refusals and do
    // not reach the consumer.
    let mut gap_fields = fields(0, 0xE2, b"gap");
    gap_fields.body_kind = BodyKindV1::JournalAppend;
    gap_fields.journal_link = Some(JournalLinkV1 {
        start_id: [0xE7; 32],
        prev_hash: [0x99; 32],
        seq: 1,
    });
    let gap = gap_fields.sign(&key(3)).unwrap();
    let gap_frame = gap.to_frame(carrier_frame(), Some(&route())).unwrap();
    let gap_unit = carrier::wrap(CarrierClass::Stream, &gap_frame).unwrap();
    let tier = carrier::security_tier_of("quic").unwrap();

    let mut buffered = TransportIngress::new("quic", tier, 1, RecordingConsumer::default());
    assert!(matches!(
        reply_for_id_env_ingress(&mut buffered, &gap_unit, 1_200_000, |_| false),
        Reply::Retry { .. }
    ));
    assert!(buffered.consumer().0.is_empty());

    let mut full = TransportIngress::new("quic", tier, 0, RecordingConsumer::default());
    assert!(matches!(
        reply_for_id_env_ingress(&mut full, &gap_unit, 1_200_000, |_| false),
        Reply::Retry { .. }
    ));
    assert!(full.consumer().0.is_empty());

    let mut invalid = TransportIngress::new("quic", tier, 1, RecordingConsumer::default());
    assert!(matches!(
        reply_for_id_env_ingress(&mut invalid, &[], 1_200_000, |_| false),
        Reply::Refused { .. }
    ));
    assert!(invalid.consumer().0.is_empty());
}

#[test]
fn transport_ingress_routes_admitted_envelopes_to_the_consumer_on_every_carrier() {
    // Oracle: the signed envelope is the meaning, so every registered
    // carrier's receive callback must route the identical envelope to
    // the transport's consumer with the identical verdict.
    let frame_bytes = envelope()
        .to_frame(carrier_frame(), Some(&route()))
        .unwrap();
    for carrier_name in ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"] {
        let class = carrier::class_of(carrier_name).unwrap();
        let unit = carrier::wrap(class, &frame_bytes).unwrap();
        let tier = carrier::security_tier_of(carrier_name).unwrap();
        let mut transport =
            TransportIngress::new(carrier_name, tier, 4, RecordingConsumer::default());
        assert_eq!(transport.carrier_name(), carrier_name);
        assert_eq!(
            transport.receive_callback(&unit, 1_200_000, |_| false),
            Ok(IngressOutcome::Admitted(vec![Admitted::Fresh])),
            "carrier {carrier_name}"
        );
        assert_eq!(
            transport.consumer().0,
            vec![([0xE1; 16], Admitted::Fresh)],
            "carrier {carrier_name}"
        );
    }
}

#[test]
fn transport_ingress_routes_the_released_journal_chain_to_the_consumer_in_order() {
    // Oracle: the signed journal links define the consumer's delivery
    // order; a forward gap routes nothing until its predecessor arrives,
    // then the whole contiguous chain is routed in journal order.
    let make_entry = |seq: u64, previous: [u8; 32], id: u8| {
        let mut entry = fields(0, id, &[id]);
        entry.body_kind = BodyKindV1::JournalAppend;
        entry.journal_link = Some(JournalLinkV1 {
            start_id: [0xE7; 32],
            prev_hash: previous,
            seq,
        });
        entry.sign(&key(3)).unwrap()
    };
    let first = make_entry(0, [0; 32], 0xE8);
    let second = make_entry(1, first.content_hash().unwrap(), 0xE9);
    let unit = |entry: &CanonicalEnvelopeV1| {
        let frame_bytes = entry.to_frame(carrier_frame(), Some(&route())).unwrap();
        carrier::wrap(CarrierClass::Message, &frame_bytes).unwrap()
    };
    let mut transport = TransportIngress::new("mqtt", 2, 4, RecordingConsumer::default());

    assert_eq!(
        transport.receive_callback(&unit(&second), 1_200_000, |_| false),
        Ok(IngressOutcome::Buffered { waiting: 1 })
    );
    assert_eq!(transport.consumer().0, Vec::new());
    assert_eq!(
        transport.receive_callback(&unit(&first), 1_200_000, |_| false),
        Ok(IngressOutcome::Admitted(vec![
            Admitted::Fresh,
            Admitted::Fresh
        ]))
    );
    assert_eq!(
        transport.consumer().0,
        vec![([0xE8; 16], Admitted::Fresh), ([0xE9; 16], Admitted::Fresh)]
    );
    assert_eq!(
        transport.receive_callback(&unit(&first), 1_200_000, |_| false),
        Ok(IngressOutcome::Admitted(vec![Admitted::Duplicate]))
    );
    assert_eq!(
        transport.consumer().0.last(),
        Some(&([0xE8; 16], Admitted::Duplicate))
    );
}

#[test]
fn transport_ingress_routes_nothing_when_the_shared_ingress_refuses() {
    // Oracle: a refused unit — an unknown carrier, or a carrier below
    // the receiver's floor — reaches no consumer, whatever the payload.
    let frame_bytes = envelope()
        .to_frame(carrier_frame(), Some(&route()))
        .unwrap();
    let unit = carrier::wrap(CarrierClass::Text, &frame_bytes).unwrap();

    let mut unknown = TransportIngress::new("carrier-x", 1, 4, RecordingConsumer::default());
    assert_eq!(
        unknown.receive_callback(&unit, 1_200_000, |_| false),
        Err(IngressError::UnknownCarrier("carrier-x".to_owned()))
    );
    assert_eq!(unknown.consumer().0, Vec::new());

    let mut below_floor = TransportIngress::new("email", 2, 4, RecordingConsumer::default());
    assert_eq!(
        below_floor.receive_callback(&unit, 1_200_000, |_| false),
        Err(IngressError::Envelope(EnvelopeError::CarrierDowngrade {
            carrier: "email".to_owned(),
            tier: 1,
            required: 2,
        }))
    );
    assert_eq!(below_floor.consumer().0, Vec::new());
}

#[test]
fn bounded_journal_buffer_refuses_to_exceed_its_waiting_capacity() {
    // Oracle: buffered_len never exceeds the configured bound, even when
    // several successors arrive before their predecessor.
    let make_gap = |seq: u64, id: u8| {
        let mut entry = fields(0, id, &[id]);
        entry.body_kind = BodyKindV1::JournalAppend;
        entry.journal_link = Some(JournalLinkV1 {
            start_id: [0xB1; 32],
            prev_hash: [id; 32],
            seq,
        });
        entry.sign(&key(3)).unwrap()
    };
    let mut buffer = JournalBuffer::new(1);
    assert!(buffer.push(make_gap(3, 0xB2)).unwrap().is_empty());
    assert_eq!(buffer.buffered_len(), 1);
    assert_eq!(
        buffer.push(make_gap(4, 0xB3)),
        Err(JournalBufferError::Full { limit: 1 })
    );
    assert_eq!(buffer.buffered_len(), 1);
}

proptest::proptest! {
    #[test]
    fn journal_buffer_never_exceeds_its_bound_for_any_waiting_sequence(seq in 1_u64..u64::MAX - 1) {
        // Oracle: the configured capacity is an invariant over every
        // forward gap, regardless of the sequence number that arrives.
        let make_gap = |sequence: u64, id: u8| {
            let mut entry = fields(0, id, &[id]);
            entry.body_kind = BodyKindV1::JournalAppend;
            entry.journal_link = Some(JournalLinkV1 {
                start_id: [0xC1; 32],
                prev_hash: [id; 32],
                seq: sequence,
            });
            entry.sign(&key(3)).unwrap()
        };
        let mut buffer = JournalBuffer::new(1);
        prop_assert!(buffer.push(make_gap(seq, 0xC2)).unwrap().is_empty());
        prop_assert_eq!(buffer.buffered_len(), 1);
        prop_assert_eq!(
            buffer.push(make_gap(seq + 1, 0xC3)),
            Err(JournalBufferError::Full { limit: 1 })
        );
        prop_assert_eq!(buffer.buffered_len(), 1);
    }
}

const CARRIERS: [&str; 7] = ["quic", "wss", "rest", "email", "mqtt", "tor", "idbundle"];

#[test]
fn every_carrier_delivers_the_same_bytes_and_the_same_verdict() {
    let envelope = envelope();
    let good = envelope.to_frame(carrier_frame(), Some(&route())).unwrap();
    let mut hijacked = FrameV1::decode(&good).unwrap();
    let mut evil = route();
    evil.address = b"mailto:victim@example.invalid".to_vec();
    hijacked.extensions = vec![(EXT_REPLY_ROUTE, evil.encode().unwrap())];
    let hijacked = hijacked.encode().unwrap();

    let expected_good = open_frame(&good);
    let expected_bad = open_frame(&hijacked);
    assert!(expected_good.is_ok());
    assert!(expected_bad.is_err());

    for name in CARRIERS {
        let class = carrier::class_of(name).unwrap();
        for (bytes, expected) in [(&good, &expected_good), (&hijacked, &expected_bad)] {
            let unit = carrier::wrap(class, bytes).unwrap();
            let received = carrier::unwrap(class, &unit).unwrap();
            assert_eq!(&received, bytes, "{name} changed the frame bytes");
            assert_eq!(
                &open_frame(&received),
                expected,
                "{name} changed the verdict"
            );
        }
    }
    assert_eq!(carrier::class_of("telnet"), None);
}

#[test]
fn carrier_unwrapping_is_strict() {
    let bytes = unhex(VECTOR_B);
    let stream = carrier::wrap(CarrierClass::Stream, &bytes).unwrap();
    assert_eq!(&stream[..4], &76_u32.to_be_bytes());
    let mut short = stream.clone();
    short.pop();
    assert_eq!(
        carrier::unwrap(CarrierClass::Stream, &short),
        Err(FrameError::Truncated)
    );
    let mut long = stream;
    long.push(0);
    assert_eq!(
        carrier::unwrap(CarrierClass::Stream, &long),
        Err(FrameError::Trailing(1))
    );
    let mut huge = (u32::try_from(MAX_FRAME_BYTES).unwrap() + 1)
        .to_be_bytes()
        .to_vec();
    huge.extend_from_slice(&bytes);
    assert!(matches!(
        carrier::unwrap(CarrierClass::Stream, &huge),
        Err(FrameError::Oversized(_))
    ));

    let text = carrier::wrap(CarrierClass::Text, &bytes).unwrap();
    assert!(!text.contains(&b'='));
    assert_eq!(carrier::unwrap(CarrierClass::Text, &text).unwrap(), bytes);
    let mut padded = carrier::wrap(CarrierClass::Text, &[0xFF]).unwrap();
    padded.extend_from_slice(b"==");
    assert!(carrier::unwrap(CarrierClass::Text, &padded).is_err());
    // Non-canonical trailing bits: "_x" and "_w" would both decode to 0xFF.
    assert!(carrier::unwrap(CarrierClass::Text, b"_x").is_err());
    assert_eq!(
        carrier::unwrap(CarrierClass::Text, b"_w").unwrap(),
        vec![0xFF]
    );
}

#[test]
fn carrier_registry_tiers_are_pinned() {
    // The registry is the floor check's only source of tiers; pin
    // every assignment so a quiet edit cannot lower a carrier.
    for (name, tier) in [
        ("quic", 3),
        ("tor", 3),
        ("wss", 2),
        ("mqtt", 2),
        ("rest", 2),
        ("https-sse", 2),
        ("email", 1),
        ("idbundle", 1),
    ] {
        assert_eq!(carrier::security_tier_of(name), Some(tier), "{name}");
    }
    assert_eq!(carrier::security_tier_of("gopher"), None);
    assert_eq!(carrier::security_tier_of("telnet"), None);
}

#[test]
fn carrier_floor_refuses_downgrades_and_unknown_carriers() {
    assert_eq!(check_carrier_floor("quic", 3, false), Ok(3));
    assert_eq!(check_carrier_floor("wss", 2, false), Ok(2));
    assert_eq!(
        check_carrier_floor("idbundle", 2, false),
        Err(EnvelopeError::CarrierDowngrade {
            carrier: "idbundle".to_owned(),
            tier: 1,
            required: 2,
        })
    );
    assert_eq!(
        check_carrier_floor("gopher", 0, false),
        Err(EnvelopeError::UnknownCarrier("gopher".to_owned()))
    );
    // The audit's encryption exception: an end-to-end encrypted
    // payload raises the effective confidentiality tier to 3, while
    // the refusal above still reports the carrier's own tier.
    assert_eq!(check_carrier_floor("email", 3, true), Ok(3));
    assert_eq!(
        check_carrier_floor("email", 3, false),
        Err(EnvelopeError::CarrierDowngrade {
            carrier: "email".to_owned(),
            tier: 1,
            required: 3,
        })
    );
}

#[test]
fn reply_route_floor_is_checked_on_build_and_open() {
    // The golden route (https-sse, floor 2) still builds and opens.
    assert!(check_reply_route_floor(&route()).is_ok());
    let good = envelope()
        .to_frame(carrier_frame(), Some(&route()))
        .unwrap();
    assert!(open_frame(&good).is_ok());

    // A route signed for a tier-1 carrier under a floor of 2: the
    // envelope must be re-signed for the downgraded route's hash, and
    // both the build and the open then refuse it.
    let mut weak = route();
    weak.adapter = "idbundle".to_owned();
    let mut weak_fields = fields(1, 0xE1, b"e2e4");
    weak_fields.reply_route_hash = Some(weak.hash().unwrap());
    let weak_envelope = weak_fields.sign(&key(3)).unwrap();
    assert_eq!(
        weak_envelope.to_frame(carrier_frame(), Some(&weak)),
        Err(EnvelopeError::CarrierDowngrade {
            carrier: "idbundle".to_owned(),
            tier: 1,
            required: 2,
        })
    );
    // Built by hand (bypassing to_frame's check), the frame is still
    // refused at open time.
    let mut frame = carrier_frame();
    frame.extensions = vec![(EXT_REPLY_ROUTE, weak.encode().unwrap())];
    frame.payload = weak_envelope.encode().unwrap();
    assert_eq!(
        open_frame(&frame.encode().unwrap()),
        Err(EnvelopeError::CarrierDowngrade {
            carrier: "idbundle".to_owned(),
            tier: 1,
            required: 2,
        })
    );

    // An unregistered adapter fails closed, at either end.
    let mut unknown = route();
    unknown.adapter = "gopher".to_owned();
    assert_eq!(
        check_reply_route_floor(&unknown),
        Err(EnvelopeError::UnknownCarrier("gopher".to_owned()))
    );

    // The same tier-1 carrier is fine when the signed floor is 1.
    let mut low = weak.clone();
    low.min_security_tier = 1;
    assert!(check_reply_route_floor(&low).is_ok());
}
