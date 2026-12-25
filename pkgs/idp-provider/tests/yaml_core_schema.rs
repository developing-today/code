use idp_provider::yaml_core_schema::{
    Node, Scalar, expanded_node_count, is_yaml11_bool_spelling, resolve_plain_scalar,
};

#[test]
fn core_nulls_and_bools() {
    assert_eq!(resolve_plain_scalar(""), Scalar::Null);
    assert_eq!(resolve_plain_scalar("~"), Scalar::Null);
    assert_eq!(resolve_plain_scalar("Null"), Scalar::Null);
    assert_eq!(resolve_plain_scalar("true"), Scalar::Bool(true));
    assert_eq!(resolve_plain_scalar("FALSE"), Scalar::Bool(false));
}

#[test]
fn yaml11_bool_spellings_are_strings() {
    // The conformance point of the issue: YAML 1.1 yes/no/on/off
    // coercion must NOT happen under the 1.2.2 Core Schema.
    for spelling in ["yes", "Yes", "YES", "no", "on", "ON", "off", "y", "n"] {
        assert_eq!(
            resolve_plain_scalar(spelling),
            Scalar::Str(spelling.to_string()),
            "{spelling} must resolve as a string"
        );
        assert!(is_yaml11_bool_spelling(spelling));
    }
    assert!(!is_yaml11_bool_spelling("true"));
}

#[test]
fn core_ints_decimal_octal_hex() {
    assert_eq!(resolve_plain_scalar("0"), Scalar::Int(0));
    assert_eq!(resolve_plain_scalar("42"), Scalar::Int(42));
    assert_eq!(resolve_plain_scalar("-7"), Scalar::Int(-7));
    assert_eq!(resolve_plain_scalar("+12"), Scalar::Int(12));
    assert_eq!(resolve_plain_scalar("0o17"), Scalar::Int(15));
    assert_eq!(resolve_plain_scalar("0xFF"), Scalar::Int(255));
}

#[test]
fn leading_zero_octals_are_strings() {
    // YAML 1.1 read 0755 as octal 493; the Core Schema resolves it
    // as a plain string.
    assert_eq!(resolve_plain_scalar("0755"), Scalar::Str("0755".into()));
    assert_eq!(resolve_plain_scalar("0123"), Scalar::Str("0123".into()));
    assert_eq!(resolve_plain_scalar("0o89"), Scalar::Str("0o89".into()));
}

#[test]
fn core_floats() {
    assert_eq!(resolve_plain_scalar("1.5"), Scalar::Float(1.5));
    assert_eq!(resolve_plain_scalar("-2.5e3"), Scalar::Float(-2500.0));
    assert_eq!(resolve_plain_scalar(".5"), Scalar::Float(0.5));
    assert_eq!(resolve_plain_scalar("1e2"), Scalar::Float(100.0));
    assert_eq!(resolve_plain_scalar(".inf"), Scalar::Float(f64::INFINITY));
    assert_eq!(
        resolve_plain_scalar("-.Inf"),
        Scalar::Float(f64::NEG_INFINITY)
    );
    match resolve_plain_scalar(".nan") {
        Scalar::Float(f) => assert!(f.is_nan()),
        other => panic!("expected NaN float, got {other:?}"),
    }
    // No dot and no exponent: an integer, not a float.
    assert_eq!(resolve_plain_scalar("10"), Scalar::Int(10));
}

#[test]
fn plain_strings_pass_through() {
    assert_eq!(resolve_plain_scalar("hello"), Scalar::Str("hello".into()));
    assert_eq!(resolve_plain_scalar("1.2.3"), Scalar::Str("1.2.3".into()));
}

#[test]
fn alias_expansion_within_budget_counts_fully() {
    let anchors = vec![Node::Seq(vec![
        Node::Scalar("a".into()),
        Node::Scalar("b".into()),
    ])];
    let doc = Node::Seq(vec![Node::Alias(0), Node::Alias(0)]);
    // root seq (1) + two expansions of (seq 1 + 2 scalars) = 7.
    assert_eq!(expanded_node_count(&doc, &anchors, 100), Ok(7));
}

#[test]
fn alias_expansion_is_bounded() {
    // Billion-laughs shape: each anchor doubles the previous.
    let mut anchors = vec![Node::Scalar("x".into())];
    for i in 1..20 {
        anchors.push(Node::Seq(vec![Node::Alias(i - 1), Node::Alias(i - 1)]));
    }
    let doc = Node::Alias(19);
    let err = expanded_node_count(&doc, &anchors, 10_000).unwrap_err();
    assert_eq!(err.budget, 10_000);
}
