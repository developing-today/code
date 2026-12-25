//! Defensive offline-replay verification tests for `id_core::threat_feed`.
//!
//! Covers canonical domain validation and subdomain coverage, `Entry::live_at`
//! clock boundaries, signed clear round-tripping, unknown-reason downgrade to
//! `Action::Flag`, `Entry::check` and `FeedParams::check` invariants,
//! `Signed<FeedHead>` Ed25519 verification and tamper rejection, order-independent
//! `set_hash`, and `FeedError::counts_against_feed` classification.
//!
//! Refs #22850.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::threat_feed::{
    Action, Entry, EntryId, FeedError, FeedHead, FeedParams, MAX_EVIDENCE, MAX_EVIDENCE_LEN,
    MAX_NAME_LEN, ObjectHash, PROTOCOL_VERSION, Reason, Signed, Subject, canonical_domain,
    set_hash,
};

fn sample_entry(listed_at: u64, expires_at: u64) -> Entry {
    Entry {
        subject: Subject::domain("evil.example.org").expect("valid domain"),
        action: Action::Block,
        reason: Reason::Phishing,
        evidence: vec!["https://audit.example/case/1".to_owned()],
        exact: false,
        listed_at,
        expires_at,
    }
}

#[test]
fn canonical_domain_normalizes_and_rejects_invalid_hosts() {
    assert_eq!(
        canonical_domain("Example.COM.").expect("normalized"),
        "example.com"
    );
    assert!(matches!(canonical_domain(""), Err(FeedError::Domain(_))));
    assert!(matches!(
        canonical_domain("bad..example.com"),
        Err(FeedError::Domain(_))
    ));
    assert!(matches!(
        canonical_domain("-leading.example.com"),
        Err(FeedError::Domain(_))
    ));

    let parent = Subject::domain("example.org").expect("parent");
    let sub = Subject::domain("sub.example.org").expect("sub");
    let unrelated = Subject::domain("notexample.org").expect("unrelated");
    assert!(parent.covers(false, &sub));
    assert!(!parent.covers(true, &sub));
    assert!(!parent.covers(false, &unrelated));
}

#[test]
fn entry_live_at_window_clear_roundtrip_and_unknown_reason_downgrade() {
    let entry = sample_entry(1_000, 2_000);
    assert!(entry.check().is_ok());

    // Half-open [listed_at, expires_at) window.
    assert!(!entry.live_at(999));
    assert!(entry.live_at(1_000));
    assert!(entry.live_at(1_999));
    assert!(!entry.live_at(2_000));

    // Signed clear carries `clear:<hex>` and parses back to the cleared EntryId.
    let target_id = entry.id().expect("entry id");
    let clear = Entry::clear(entry.subject.clone(), target_id, 1_500, 2_500);
    assert!(clear.check().is_ok());
    assert_eq!(clear.cleared_entry(), Some(target_id));
    assert_eq!(entry.cleared_entry(), None);

    // Unknown forward-compatible reason codes downgrade enforced_action to Flag.
    let future_reason = Entry {
        reason: Reason::Unknown("future_v2_code".to_owned()),
        action: Action::Block,
        ..entry
    };
    assert_eq!(future_reason.enforced_action(), Action::Flag);
}

#[test]
fn entry_check_enforces_expiry_evidence_count_and_length_bounds() {
    let mut bad_window = sample_entry(1_000, 1_000);
    assert!(matches!(bad_window.check(), Err(FeedError::Entry(_))));
    bad_window.expires_at = 999;
    assert!(matches!(bad_window.check(), Err(FeedError::Entry(_))));

    let mut too_many = sample_entry(1_000, 2_000);
    too_many.evidence = (0..=MAX_EVIDENCE).map(|i| format!("ev-{i}")).collect();
    assert!(matches!(too_many.check(), Err(FeedError::Entry(_))));

    let mut overlong = sample_entry(1_000, 2_000);
    overlong.evidence = vec!["x".repeat(MAX_EVIDENCE_LEN + 1)];
    assert!(matches!(overlong.check(), Err(FeedError::Entry(_))));

    let mut empty_block = sample_entry(1_000, 2_000);
    empty_block.evidence.clear();
    assert!(matches!(empty_block.check(), Err(FeedError::Entry(_))));
}

#[test]
fn feed_params_check_enforces_protocol_name_and_retirement_thresholds() {
    let valid = FeedParams {
        author: [0x11; 32],
        name: "core-threat-feed".to_owned(),
        protocol: PROTOCOL_VERSION,
        cadence_seconds: 300,
        retire_after_seconds: 901,
        default_ttl_seconds: 3_600,
    };
    assert!(valid.check().is_ok());
    let id1 = valid.feed_id().expect("feed id");
    let id2 = valid.feed_id().expect("deterministic feed id");
    assert_eq!(id1, id2);

    assert_eq!(
        FeedParams {
            protocol: PROTOCOL_VERSION + 1,
            ..valid.clone()
        }
        .check(),
        Err(FeedError::Protocol(PROTOCOL_VERSION + 1))
    );
    assert!(matches!(
        FeedParams {
            protocol: 0,
            ..valid.clone()
        }
        .check(),
        Err(FeedError::Params(_))
    ));
    assert!(matches!(
        FeedParams {
            name: "a".repeat(MAX_NAME_LEN + 1),
            ..valid.clone()
        }
        .check(),
        Err(FeedError::Params(_))
    ));
    // Retirement must be strictly greater than 3 * cadence_seconds.
    assert!(matches!(
        FeedParams {
            retire_after_seconds: 900,
            ..valid
        }
        .check(),
        Err(FeedError::Params(_))
    ));
}

#[test]
fn signed_feed_head_roundtrip_strict_verify_and_tamper_rejection() {
    let key = SigningKey::from_bytes(&[0x23; 32]);
    let wrong_key = SigningKey::from_bytes(&[0x24; 32]);
    let vk = key.verifying_key().to_bytes();
    let wrong_vk = wrong_key.verifying_key().to_bytes();

    let params = FeedParams {
        author: vk,
        name: "feed-a".to_owned(),
        protocol: PROTOCOL_VERSION,
        cadence_seconds: 60,
        retire_after_seconds: 300,
        default_ttl_seconds: 600,
    };
    let head = FeedHead {
        feed: params.feed_id().expect("feed id"),
        seq: 1,
        prev: None,
        issued_at: 1_000,
        expires_at: 1_600,
        snapshot: Some(ObjectHash([0xaa; 32])),
        delta: None,
        entry_count: 0,
        set_hash: set_hash(std::iter::empty::<&EntryId>()),
    };

    let signed = Signed::sign(head, &key).expect("sign head");
    assert!(signed.verify(&vk).is_ok());
    assert_eq!(signed.verify(&wrong_vk), Err(FeedError::Signature));

    let wire = signed.to_bytes().expect("encode signed head");
    let decoded = Signed::<FeedHead>::from_bytes(&wire).expect("decode signed head");
    assert_eq!(decoded, signed);
    assert!(decoded.verify(&vk).is_ok());

    // Mutating any field after signing must fail strict Ed25519 verification.
    let mut tampered = decoded;
    tampered.body.seq = 2;
    assert_eq!(tampered.verify(&vk), Err(FeedError::Signature));
}

#[test]
fn set_hash_is_order_independent_and_counts_against_feed_classifies_errors() {
    let a = EntryId([0x01; 32]);
    let b = EntryId([0x02; 32]);
    let c = EntryId([0x03; 32]);
    assert_eq!(set_hash([&a, &b, &c]), set_hash([&c, &a, &b]));

    // Invalid feed outputs count against the feed; subscriber-local states do not.
    assert!(FeedError::Signature.counts_against_feed());
    assert!(FeedError::Fork(3).counts_against_feed());
    assert!(FeedError::SetHash.counts_against_feed());
    assert!(!FeedError::WrongFeed.counts_against_feed());
    assert!(!FeedError::Frozen.counts_against_feed());
    assert!(!FeedError::Revoked.counts_against_feed());
    assert!(!FeedError::NeedsSnapshot.counts_against_feed());
}
