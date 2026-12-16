//! Signed `id.label/1` moderation labels and local label subscriptions
//! (#21550, IDEA-0598).
//!
//! Oracle: **invariant**. Track I §4.4 defines a label as an
//! Ozone-style signed record `{src, target_uri, target_hash, val, neg,
//! reason_cat, exp, sig}` that users map to `hide | blur | collapse |
//! warn | allow`. This file checks the envelope signature itself with
//! `ed25519-dalek` over the signed-body preimage, and spells out the
//! expected resolution of each case by hand. Only a label signed by its
//! own labeler verifies, and only followed, live, matching and mapped
//! labels change what a user sees.
//!
//! This suite includes the modules it needs by path.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/canonical_cbor.rs"]
#[allow(dead_code)]
mod canonical_cbor;

#[path = "../src/id_shape.rs"]
#[allow(dead_code)]
mod id_shape;

#[path = "../src/hash_profile.rs"]
#[allow(dead_code)]
mod hash_profile;

#[path = "../src/signed_envelope.rs"]
#[allow(dead_code)]
mod signed_envelope;

#[path = "../src/graph/moderation_label.rs"]
#[allow(dead_code)]
mod moderation_label;

use canonical_cbor::{Value, decode_canonical, encode_canonical};
use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use hash_profile::ProfileDispatch;
use moderation_label::{
    LABEL_CONTEXT, LABEL_DOMAIN, Label, LabelAction, LabelError, LabelFields, LabelSubscriptions,
};
use signed_envelope::signature_preimage;

const NOW: u64 = 1_796_860_000;
const TARGET: &str = "id://example/post/1";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn public(key: &SigningKey) -> [u8; 32] {
    key.verifying_key().to_bytes()
}

fn fields(val: &str) -> LabelFields {
    LabelFields {
        target_uri: TARGET.to_owned(),
        target_hash: None,
        val: val.to_owned(),
        neg: false,
        reason_cat: None,
        cts: NOW - 60,
        exp: None,
    }
}

fn label(labeler: &SigningKey, fields: LabelFields) -> Label {
    Label::new(public(labeler), fields).unwrap()
}

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

#[test]
fn a_signed_label_verifies_and_round_trips() {
    let labeler = key(1);
    let original = label(
        &labeler,
        LabelFields {
            target_hash: Some([9; 32]),
            reason_cat: Some("harassment".to_owned()),
            exp: Some(NOW + 3600),
            ..fields("abusive")
        },
    );
    let envelope = original.sign("labeler", &labeler).unwrap();
    assert_eq!(envelope.body.domain, LABEL_DOMAIN);
    assert_eq!(envelope.body.context, LABEL_CONTEXT);

    // Independent check: the signature is the labeler's over the
    // domain-separated preimage of the signed body.
    let verifying = VerifyingKey::from_bytes(&public(&labeler)).unwrap();
    verifying
        .verify_strict(
            &signature_preimage(&envelope.body).unwrap(),
            &Signature::from_bytes(&envelope.signature),
        )
        .unwrap();

    let verified = Label::verify(&envelope, &dispatch()).unwrap();
    assert_eq!(verified, original);
    assert_eq!(
        Label::from_bytes(&original.to_bytes().unwrap()).unwrap(),
        original
    );
}

#[test]
fn the_payload_layout_is_the_documented_array() {
    let labeler = key(1);
    let bytes = label(&labeler, fields("spam")).to_bytes().unwrap();
    let Value::Array(items) = decode_canonical(&bytes).unwrap() else {
        panic!("label payload is not an array");
    };
    assert_eq!(
        items,
        vec![
            Value::UInt(1),
            Value::Text("id.label/1".to_owned()),
            Value::Bytes(public(&labeler).to_vec()),
            Value::Text(TARGET.to_owned()),
            Value::Null,
            Value::Text("spam".to_owned()),
            Value::Bool(false),
            Value::Null,
            Value::UInt(NOW - 60),
            Value::Null,
        ]
    );
}

#[test]
fn a_label_cannot_be_issued_or_accepted_in_another_labelers_name() {
    let labeler = key(1);
    let impostor = key(2);
    let claimed = label(&labeler, fields("spam"));
    assert_eq!(claimed.sign("x", &impostor), Err(LabelError::WrongSigner));

    // An impostor-signed envelope whose payload names another src.
    let own = label(&impostor, fields("spam"));
    let mut envelope = own.sign("x", &impostor).unwrap();
    let forged_payload = claimed.to_bytes().unwrap();
    assert_eq!(forged_payload.len(), envelope.payload.len());
    envelope.payload = forged_payload;
    assert!(
        Label::verify(&envelope, &dispatch()).is_err(),
        "a swapped payload must not verify"
    );
}

#[test]
fn tampered_or_foreign_envelopes_are_refused() {
    let labeler = key(1);
    let envelope = label(&labeler, fields("spam")).sign("x", &labeler).unwrap();

    let mut wrong_domain = envelope.clone();
    wrong_domain.body.domain = "id/other".to_owned();
    assert!(matches!(
        Label::verify(&wrong_domain, &dispatch()),
        Err(LabelError::WrongDomain(_))
    ));

    let mut wrong_context = envelope.clone();
    wrong_context.body.context = "id/other".to_owned();
    assert!(matches!(
        Label::verify(&wrong_context, &dispatch()),
        Err(LabelError::WrongDomain(_))
    ));

    let mut bad_signature = envelope;
    bad_signature.signature[0] ^= 1;
    assert!(matches!(
        Label::verify(&bad_signature, &dispatch()),
        Err(LabelError::Envelope(_))
    ));
}

#[test]
fn malformed_fields_and_non_canonical_payloads_are_refused() {
    let src = public(&key(1));
    let bad = [
        LabelFields {
            target_uri: "https://example.test/post".to_owned(),
            ..fields("spam")
        },
        LabelFields {
            target_uri: "id://".to_owned(),
            ..fields("spam")
        },
        LabelFields {
            target_uri: "id://has space".to_owned(),
            ..fields("spam")
        },
        fields("Spam"),
        fields(""),
        fields("!"),
        fields("-leading"),
        fields(&"a".repeat(129)),
        LabelFields {
            reason_cat: Some("!system".to_owned()),
            ..fields("spam")
        },
        LabelFields {
            exp: Some(NOW - 60),
            ..fields("spam")
        },
    ];
    for fields in bad {
        assert!(
            matches!(
                Label::new(src, fields.clone()),
                Err(LabelError::Malformed(_))
            ),
            "{fields:?} should be refused"
        );
    }
    assert!(Label::new(src, fields("!hide")).is_ok());
    assert!(Label::new(src, fields(&"a".repeat(128))).is_ok());

    // Same fields, a non-canonical integer encoding of cts.
    let canonical = label(&key(1), fields("spam")).to_bytes().unwrap();
    let Value::Array(items) = decode_canonical(&canonical).unwrap() else {
        panic!("not an array");
    };
    let mut wider = encode_canonical(&Value::Array(items[..8].to_vec())).unwrap();
    wider[0] += 2; // array of 10
    wider.push(0x1b); // u64 with an 8-byte argument
    wider.extend_from_slice(&(NOW - 60).to_be_bytes());
    wider.push(0xf6); // null exp
    assert!(Label::from_bytes(&wider).is_err());

    let mut other_domain = items;
    other_domain[1] = Value::Text("id.label/2".to_owned());
    assert!(Label::from_bytes(&encode_canonical(&Value::Array(other_domain)).unwrap()).is_err());
}

#[test]
fn only_followed_mapped_labels_change_the_action_and_the_most_severe_wins() {
    let a = key(1);
    let b = key(2);
    let stranger = key(3);
    let mut subs = LabelSubscriptions::new();
    subs.map(public(&a), "nsfw", LabelAction::Blur).unwrap();
    subs.map(public(&a), "spoiler", LabelAction::Collapse)
        .unwrap();
    subs.map(public(&b), "spam", LabelAction::Hide).unwrap();
    subs.follow(public(&b));

    let labels = [
        label(&a, fields("nsfw")),
        label(&a, fields("spoiler")),
        label(&a, fields("unmapped")),
        label(&stranger, fields("spam")),
    ];
    let resolution = subs.resolve(TARGET, None, &labels, NOW);
    assert_eq!(resolution.action, LabelAction::Blur);
    assert_eq!(resolution.because, vec![(public(&a), "nsfw".to_owned())]);

    let mut with_spam = labels.to_vec();
    with_spam.push(label(&b, fields("spam")));
    let resolution = subs.resolve(TARGET, None, &with_spam, NOW);
    assert_eq!(resolution.action, LabelAction::Hide);
    assert_eq!(resolution.because, vec![(public(&b), "spam".to_owned())]);

    // Another object is untouched, and so is everything once unfollowed.
    assert_eq!(
        subs.resolve("id://example/post/2", None, &with_spam, NOW)
            .action,
        LabelAction::Allow
    );
    subs.unfollow(&public(&b));
    assert_eq!(
        subs.resolve(TARGET, None, &with_spam, NOW).action,
        LabelAction::Blur
    );
}

#[test]
fn allow_is_a_user_override_for_a_value() {
    let a = key(1);
    let mut subs = LabelSubscriptions::new();
    subs.map(public(&a), "nsfw", LabelAction::Allow).unwrap();
    let resolution = subs.resolve(TARGET, None, &[label(&a, fields("nsfw"))], NOW);
    assert_eq!(resolution.action, LabelAction::Allow);
    assert_eq!(resolution.because, Vec::new());
}

#[test]
fn a_retraction_clears_a_value_until_a_later_label_restores_it() {
    let a = key(1);
    let mut subs = LabelSubscriptions::new();
    subs.map(public(&a), "spam", LabelAction::Hide).unwrap();
    let applied = label(
        &a,
        LabelFields {
            cts: NOW - 300,
            ..fields("spam")
        },
    );
    let retracted = label(
        &a,
        LabelFields {
            neg: true,
            cts: NOW - 200,
            ..fields("spam")
        },
    );
    let reapplied = label(
        &a,
        LabelFields {
            cts: NOW - 100,
            ..fields("spam")
        },
    );

    let action = |labels: &[Label]| subs.resolve(TARGET, None, labels, NOW).action;
    assert_eq!(action(std::slice::from_ref(&applied)), LabelAction::Hide);
    assert_eq!(
        action(&[retracted.clone(), applied.clone()]),
        LabelAction::Allow
    );
    assert_eq!(
        action(&[reapplied, retracted.clone(), applied]),
        LabelAction::Hide,
        "order of arrival does not matter, only cts"
    );

    // A label and its retraction with the same cts resolve to the retraction.
    let same_time = label(
        &a,
        LabelFields {
            cts: NOW - 200,
            ..fields("spam")
        },
    );
    assert_eq!(
        action(&[same_time.clone(), retracted.clone()]),
        LabelAction::Allow
    );
    assert_eq!(action(&[retracted, same_time]), LabelAction::Allow);
}

#[test]
fn expired_future_and_version_pinned_labels_apply_only_when_they_should() {
    let a = key(1);
    let mut subs = LabelSubscriptions::new();
    subs.map(public(&a), "spam", LabelAction::Warn).unwrap();
    let action =
        |labels: &[Label], hash: Option<&[u8; 32]>| subs.resolve(TARGET, hash, labels, NOW).action;

    let expired = label(
        &a,
        LabelFields {
            cts: NOW - 120,
            exp: Some(NOW),
            ..fields("spam")
        },
    );
    assert_eq!(action(&[expired], None), LabelAction::Allow);

    let within_skew = label(
        &a,
        LabelFields {
            cts: NOW + 300,
            ..fields("spam")
        },
    );
    let beyond_skew = label(
        &a,
        LabelFields {
            cts: NOW + 301,
            ..fields("spam")
        },
    );
    assert_eq!(action(&[within_skew], None), LabelAction::Warn);
    assert_eq!(action(&[beyond_skew], None), LabelAction::Allow);

    let pinned = label(
        &a,
        LabelFields {
            target_hash: Some([7; 32]),
            ..fields("spam")
        },
    );
    assert_eq!(
        action(std::slice::from_ref(&pinned), Some(&[7; 32])),
        LabelAction::Warn
    );
    assert_eq!(
        action(std::slice::from_ref(&pinned), Some(&[8; 32])),
        LabelAction::Allow
    );
    assert_eq!(
        action(&[pinned], None),
        LabelAction::Allow,
        "a pinned label needs the caller to know which version it holds"
    );
}

#[test]
fn actions_order_from_allow_to_hide_and_parse_their_names() {
    let order = [
        LabelAction::Allow,
        LabelAction::Warn,
        LabelAction::Collapse,
        LabelAction::Blur,
        LabelAction::Hide,
    ];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]));
    for action in order {
        assert_eq!(LabelAction::parse(action.as_str()), Some(action));
    }
    assert_eq!(LabelAction::parse("delete"), None);
    assert!(
        LabelSubscriptions::new()
            .map([0; 32], "Bad", LabelAction::Hide)
            .is_err()
    );
}
