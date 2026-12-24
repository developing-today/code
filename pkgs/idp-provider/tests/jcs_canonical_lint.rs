use idp_provider::jcs_canonical_lint::{JcsRule, check_keys, scan_json_text, utf16_before};

fn keys(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn utf16_order_differs_from_scalar_order() {
    // U+10000 (surrogate pair D800 DC00) sorts BEFORE U+E000 in
    // UTF-16 code-unit order, but AFTER it in scalar/UTF-8 order.
    assert!(utf16_before("\u{10000}", "\u{E000}"));
    assert!(!utf16_before("\u{E000}", "\u{10000}"));
    assert!(check_keys(&keys(&["\u{10000}", "\u{E000}"])).is_empty());
    let got = check_keys(&keys(&["\u{E000}", "\u{10000}"]));
    assert_eq!(got[0].rule, JcsRule::KeysNotInUtf16Order);
}

#[test]
fn plain_ascii_order_and_duplicates() {
    assert!(check_keys(&keys(&["a", "b", "c"])).is_empty());
    let got = check_keys(&keys(&["b", "a"]));
    assert_eq!(got[0].rule, JcsRule::KeysNotInUtf16Order);
    let got = check_keys(&keys(&["a", "a"]));
    assert_eq!(got[0].rule, JcsRule::DuplicateKey);
}

#[test]
fn lone_surrogates_rejected_pairs_accepted() {
    let got = scan_json_text(r#"{"a":"\uD800x"}"#);
    assert_eq!(got[0].rule, JcsRule::LoneSurrogate);
    let got = scan_json_text(r#"{"a":"\uDC00"}"#);
    assert_eq!(got[0].rule, JcsRule::LoneSurrogate);
    assert!(scan_json_text(r#"{"a":"\uD800\uDC00"}"#).is_empty());
    assert!(scan_json_text(r#"{"a":"plain"}"#).is_empty());
}

#[test]
fn non_finite_literals_rejected() {
    assert_eq!(
        scan_json_text("{\"a\":NaN}")[0].rule,
        JcsRule::NonFiniteLiteral
    );
    assert_eq!(
        scan_json_text("{\"a\":Infinity}")[0].rule,
        JcsRule::NonFiniteLiteral
    );
    assert_eq!(
        scan_json_text("{\"a\":-Infinity}")[0].rule,
        JcsRule::NonFiniteLiteral
    );
    // The words inside a string are data, not literals.
    assert!(scan_json_text(r#"{"a":"NaN and Infinity"}"#).is_empty());
}
