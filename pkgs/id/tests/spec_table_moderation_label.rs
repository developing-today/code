//! Spec-derived table-driven integration tests for `id_core::graph::moderation_label`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::moderation_label::{
    Label, LabelAction, LabelError, LabelFields, LabelSubscriptions, MAX_TARGET_URI_BYTES,
    MAX_VALUE_BYTES, Resolution,
};

fn mk_label(
    src: [u8; 32],
    target_uri: &str,
    target_hash: Option<[u8; 32]>,
    val: &str,
    neg: bool,
    cts: u64,
    exp: Option<u64>,
) -> Label {
    Label::new(
        src,
        LabelFields {
            target_uri: target_uri.to_owned(),
            target_hash,
            val: val.to_owned(),
            neg,
            reason_cat: None,
            cts,
            exp,
        },
    )
    .unwrap()
}

#[test]
fn label_validation_and_cbor_roundtrip_table() {
    let src = [1_u8; 32];
    let valid = Label::new(
        src,
        LabelFields {
            target_uri: "id://post/42".to_owned(),
            target_hash: Some([9; 32]),
            val: "!hide".to_owned(),
            neg: false,
            reason_cat: Some("spam-bot".to_owned()),
            cts: 1_000,
            exp: Some(2_000),
        },
    )
    .unwrap();
    assert_eq!(valid.src(), &src);

    let encoded = valid.to_bytes().unwrap();
    assert_eq!(Label::from_bytes(&encoded).unwrap(), valid);
    assert!(matches!(
        Label::from_bytes(&[]),
        Err(LabelError::Malformed(_))
    ));

    let too_long_uri = format!("id://{}", "a".repeat(MAX_TARGET_URI_BYTES));
    let too_long_val = "a".repeat(MAX_VALUE_BYTES + 1);
    let bad_cases: &[(&str, &str, Option<&str>, u64, Option<u64>)] = &[
        ("https://post/1", "spam", None, 100, None),
        ("id://", "spam", None, 100, None),
        ("id://post 1", "spam", None, 100, None),
        (&too_long_uri, "spam", None, 100, None),
        ("id://post/1", "", None, 100, None),
        ("id://post/1", "!", None, 100, None),
        ("id://post/1", "SPAM", None, 100, None),
        ("id://post/1", "-leading-dash", None, 100, None),
        ("id://post/1", &too_long_val, None, 100, None),
        ("id://post/1", "spam", Some("!system"), 100, None),
        ("id://post/1", "spam", None, 100, Some(100)),
        ("id://post/1", "spam", None, 100, Some(99)),
    ];

    for &(uri, val, reason, cts, exp) in bad_cases {
        let res = Label::new(
            src,
            LabelFields {
                target_uri: uri.to_owned(),
                target_hash: None,
                val: val.to_owned(),
                neg: false,
                reason_cat: reason.map(str::to_owned),
                cts,
                exp,
            },
        );
        assert!(
            matches!(res, Err(LabelError::Malformed(_))),
            "expected Malformed for ({uri:?}, {val:?})"
        );
    }
}

#[test]
fn label_action_order_and_wire_names_table() {
    let ordered = [
        (LabelAction::Allow, "allow"),
        (LabelAction::Warn, "warn"),
        (LabelAction::Collapse, "collapse"),
        (LabelAction::Blur, "blur"),
        (LabelAction::Hide, "hide"),
    ];
    for (idx, &(action, name)) in ordered.iter().enumerate() {
        assert_eq!(action.as_str(), name);
        assert_eq!(action.to_string(), name);
        assert_eq!(LabelAction::parse(name), Some(action));
        if idx > 0 {
            assert!(ordered[idx - 1].0 < action);
        }
    }
    assert_eq!(LabelAction::parse("HIDE"), None);
    assert_eq!(LabelAction::parse("unknown"), None);
}

#[test]
fn subscriptions_resolve_severity_retraction_expiry_skew_and_pinning() {
    let lab_a = [1_u8; 32];
    let lab_b = [2_u8; 32];
    let unfollowed = [3_u8; 32];
    let v1 = [0xAA; 32];
    let v2 = [0xBB; 32];

    let mut subs = LabelSubscriptions::new();
    subs.map(lab_a, "spam", LabelAction::Warn).unwrap();
    subs.map(lab_a, "nsfw", LabelAction::Blur).unwrap();
    subs.map(lab_b, "abuse", LabelAction::Hide).unwrap();
    subs.map(lab_b, "noise", LabelAction::Allow).unwrap();
    assert!(subs.follows(&lab_a));
    assert!(!subs.follows(&unfollowed));
    assert!(matches!(
        subs.map(lab_a, "BAD", LabelAction::Hide),
        Err(LabelError::Malformed(_))
    ));

    let target = "id://post/100";
    let now = 1_000_u64;

    let labels = vec![
        // Unfollowed labeler ignored
        mk_label(unfollowed, target, None, "abuse", false, 900, None),
        // Expired label ignored (exp <= now)
        mk_label(lab_b, target, None, "abuse", false, 800, Some(1_000)),
        // Too far in the future ignored (cts > now + 300)
        mk_label(lab_b, target, None, "abuse", false, 1_301, None),
        // Version-pinned to v2 does not match v1
        mk_label(lab_b, target, Some(v2), "abuse", false, 950, None),
        // Retracted at same cts: neg wins tie
        mk_label(lab_a, target, None, "nsfw", false, 920, None),
        mk_label(lab_a, target, None, "nsfw", true, 920, None),
        // Active Warn from lab_a
        mk_label(lab_a, target, Some(v1), "spam", false, 910, Some(2_000)),
        // Mapped to Allow -> ignored
        mk_label(lab_b, target, None, "noise", false, 910, None),
    ];

    let res_v1 = subs.resolve(target, Some(&v1), &labels, now);
    assert_eq!(
        res_v1,
        Resolution {
            action: LabelAction::Warn,
            because: vec![(lab_a, "spam".to_owned())],
        }
    );

    // At v2, lab_b's Hide applies and outranks Warn (lab_a's v1-pinned Warn doesn't apply).
    let res_v2 = subs.resolve(target, Some(&v2), &labels, now);
    assert_eq!(
        res_v2,
        Resolution {
            action: LabelAction::Hide,
            because: vec![(lab_b, "abuse".to_owned())],
        }
    );

    subs.unfollow(&lab_b);
    assert!(!subs.follows(&lab_b));
    assert_eq!(
        subs.resolve(target, Some(&v2), &labels, now),
        Resolution::default()
    );
}
