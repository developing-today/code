//! Offline-replay verification and defensive rejection tests for `id_directory::invite`.
//!
//! Exercises `Invite::new`, `Invite::parse`, `Invite::from_query`, `Invite::url`,
//! and `Invite::https_path` under deterministic replay, parameter permutation,
//! duplicate/missing-field tampering, malformed percent-encoding, non-raw-hex
//! key/node smuggling, control/format character filtering (#1770), DoS bounds,
//! and strict scheme matching.

use anyhow::{Context, Result};
use id_directory::invite::Invite;

const KEY_LOWER: &str = "aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11";
const KEY_UPPER: &str = "AA11AA11AA11AA11AA11AA11AA11AA11AA11AA11AA11AA11AA11AA11AA11AA11";
const NODE_LOWER: &str = "bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22";
const NODE_UPPER: &str = "BB22BB22BB22BB22BB22BB22BB22BB22BB22BB22BB22BB22BB22BB22BB22BB22";

#[test]
fn test_round_trip_canonicalization_is_idempotent_across_url_and_https_path() -> Result<()> {
    let raw_name = "  Ada & Lin + 50% /?=#: \u{1f980}  ";
    let trimmed_name = "Ada & Lin + 50% /?=#: \u{1f980}";

    let invite = Invite::new(
        &format!("  {KEY_UPPER} "),
        &format!(" {NODE_UPPER}  "),
        raw_name,
    )?;
    assert_eq!(invite.key, KEY_LOWER);
    assert_eq!(invite.node, NODE_LOWER);
    assert_eq!(invite.name, trimmed_name);

    let url_1 = invite.url();
    let https_1 = invite.https_path();

    let parsed_from_url = Invite::parse(&url_1)?;
    assert_eq!(parsed_from_url, invite);
    assert_eq!(parsed_from_url.url(), url_1);
    assert_eq!(parsed_from_url.https_path(), https_1);

    let https_query = https_1
        .strip_prefix("/invite?")
        .context("https_path must start with /invite?")?;
    let parsed_from_https = Invite::from_query(https_query)?;
    assert_eq!(parsed_from_https, invite);
    assert_eq!(parsed_from_https.url(), url_1);
    Ok(())
}

#[test]
fn test_query_parameter_reordering_converges_to_identical_canonical_invite() -> Result<()> {
    let expected = Invite::new(KEY_LOWER, NODE_LOWER, "Ann Lee")?;
    let queries = [
        format!("key={KEY_LOWER}&node={NODE_LOWER}&name=Ann%20Lee"),
        format!("key={KEY_UPPER}&name=Ann+Lee&node={NODE_UPPER}"),
        format!("node={NODE_LOWER}&key={KEY_UPPER}&name=Ann%20Lee"),
        format!("node={NODE_UPPER}&name=Ann+Lee&key={KEY_LOWER}"),
        format!("name=Ann%20Lee&key={KEY_LOWER}&node={NODE_UPPER}"),
        format!("name=Ann+Lee&node={NODE_LOWER}&key={KEY_UPPER}"),
    ];

    for query in &queries {
        let from_q = Invite::from_query(query)?;
        let from_url = Invite::parse(&format!("id:invite?{query}"))?;
        assert_eq!(from_q, expected);
        assert_eq!(from_url, expected);
        assert_eq!(from_q.url(), expected.url());
        assert_eq!(from_url.https_path(), expected.https_path());
    }
    Ok(())
}

#[test]
fn test_rejects_duplicate_core_fields_and_missing_equals_tampering() {
    let bad_queries = [
        format!("key={KEY_LOWER}&key={KEY_LOWER}&node={NODE_LOWER}&name=Ann"),
        format!("key={KEY_LOWER}&node={NODE_LOWER}&node={NODE_LOWER}&name=Ann"),
        format!("key={KEY_LOWER}&node={NODE_LOWER}&name=Ann&name=Ann"),
        format!("key={KEY_LOWER}&node={NODE_LOWER}&name=Ann&bareflag"),
        format!("bareflag&key={KEY_LOWER}&node={NODE_LOWER}&name=Ann"),
        format!("node={NODE_LOWER}&name=Ann"),
        format!("key={KEY_LOWER}&name=Ann"),
        format!("key={KEY_LOWER}&node={NODE_LOWER}"),
    ];

    for query in &bad_queries {
        assert!(
            Invite::from_query(query).is_err(),
            "tampered query unexpectedly accepted: {query}"
        );
        assert!(
            Invite::parse(&format!("id:invite?{query}")).is_err(),
            "tampered invite link unexpectedly accepted: {query}"
        );
    }
}

#[test]
fn test_rejects_malformed_percent_escapes_and_invalid_utf8_in_name() {
    let bad_names = [
        "Ann%",
        "Ann%4",
        "Ann%GG",
        "Ann%2z",
        "%FF",
        "%C0%AF",
        "%ED%A0%80",
        "%F0%9F%A6",
    ];

    for encoded_name in bad_names {
        let query = format!("key={KEY_LOWER}&node={NODE_LOWER}&name={encoded_name}");
        assert!(
            Invite::from_query(&query).is_err(),
            "malformed percent-encoding accepted by from_query: {encoded_name}"
        );
        assert!(
            Invite::parse(&format!("id:invite?{query}")).is_err(),
            "malformed percent-encoding accepted by parse: {encoded_name}"
        );
    }
}

#[test]
fn test_rejects_percent_encoded_or_padded_key_and_node_in_query() {
    let short_key = &KEY_LOWER[..63];
    let long_key = format!("{KEY_LOWER}a");
    let encoded_key = format!("%61{}", &KEY_LOWER[1..]);
    let nul_key = format!("%00{}", &KEY_LOWER[1..]);
    let short_node = &NODE_LOWER[..63];
    let long_node = format!("{NODE_LOWER}b");
    let encoded_node = format!("%62{}", &NODE_LOWER[1..]);

    let bad_queries = [
        format!("key={short_key}&node={NODE_LOWER}&name=Ann"),
        format!("key={long_key}&node={NODE_LOWER}&name=Ann"),
        format!("key={encoded_key}&node={NODE_LOWER}&name=Ann"),
        format!("key={nul_key}&node={NODE_LOWER}&name=Ann"),
        format!("key=+{KEY_LOWER}&node={NODE_LOWER}&name=Ann"),
        format!("key={KEY_LOWER}+&node={NODE_LOWER}&name=Ann"),
        format!("key={KEY_LOWER}&node={short_node}&name=Ann"),
        format!("key={KEY_LOWER}&node={long_node}&name=Ann"),
        format!("key={KEY_LOWER}&node={encoded_node}&name=Ann"),
        format!("key={KEY_LOWER}&node=+{NODE_LOWER}&name=Ann"),
    ];

    for query in &bad_queries {
        assert!(
            Invite::from_query(query).is_err(),
            "non-canonical key/node accepted by from_query: {query}"
        );
        assert!(
            Invite::parse(&format!("id:invite?{query}")).is_err(),
            "non-canonical key/node accepted by parse: {query}"
        );
    }
}

#[test]
fn test_rejects_control_and_format_characters_across_new_and_query_paths() {
    let raw_bad_names = [
        "Ann\0Lee",
        "\tAnn",
        "Ann\n",
        "Ann\rLee",
        "Ann\u{1b}Lee",
        "Ann\u{7f}Lee",
        "Ann\u{00ad}Lee",
        "Ann\u{200b}Lee",
        "Ann\u{200e}Lee",
        "Ann\u{202e}Lee",
        "\u{feff}Ann",
        "Ann\u{e0041}",
    ];

    for bad in raw_bad_names {
        assert!(
            Invite::new(KEY_LOWER, NODE_LOWER, bad).is_err(),
            "control/format char accepted by Invite::new: {bad:?}"
        );
        let raw_query = format!("key={KEY_LOWER}&node={NODE_LOWER}&name={bad}");
        assert!(
            Invite::from_query(&raw_query).is_err(),
            "control/format char accepted by Invite::from_query: {bad:?}"
        );
    }

    let encoded_bad_names = [
        "%00Ann",
        "Ann%09Lee",
        "Ann%0A",
        "%0DAnn",
        "Ann%1BLee",
        "Ann%7FLee",
        "Ann%C2%ADLee",
        "Ann%E2%80%8BLee",
        "Ann%E2%80%AELee",
        "%EF%BB%BFAnn",
    ];

    for encoded in encoded_bad_names {
        let query = format!("key={KEY_LOWER}&node={NODE_LOWER}&name={encoded}");
        assert!(
            Invite::from_query(&query).is_err(),
            "encoded control/format char accepted by from_query: {encoded}"
        );
        assert!(
            Invite::parse(&format!("id:invite?{query}")).is_err(),
            "encoded control/format char accepted by parse: {encoded}"
        );
    }
}

#[test]
fn test_enforces_exact_byte_and_parameter_count_dos_bounds() -> Result<()> {
    // 64 Unicode chars accepted; 65 rejected.
    let name_64 = "a".repeat(64);
    let name_65 = "a".repeat(65);
    assert_eq!(Invite::new(KEY_LOWER, NODE_LOWER, &name_64)?.name.len(), 64);
    assert!(Invite::new(KEY_LOWER, NODE_LOWER, &name_65).is_err());

    // Exact MAX_QUERY_PAIRS = 32 (3 core + 29 unknown) accepted; 33 rejected.
    let mut query_32 = format!("key={KEY_LOWER}&node={NODE_LOWER}&name=Ann");
    for idx in 0..29 {
        query_32.push_str(&format!("&p{idx}=1"));
    }
    assert_eq!(Invite::from_query(&query_32)?.name, "Ann");

    let query_33 = format!("{query_32}&p29=1");
    assert!(Invite::from_query(&query_33).is_err());
    assert!(Invite::parse(&format!("id:invite?{query_33}")).is_err());

    // Exact MAX_QUERY_BYTES = 2048 accepted; 2049 rejected.
    let base = format!("key={KEY_LOWER}&node={NODE_LOWER}&name=Ann&pad=");
    let pad_exact = "x".repeat(2048 - base.len());
    let query_2048 = format!("{base}{pad_exact}");
    assert_eq!(query_2048.len(), 2048);
    assert_eq!(Invite::from_query(&query_2048)?.name, "Ann");

    let query_2049 = format!("{query_2048}x");
    assert_eq!(query_2049.len(), 2049);
    assert!(Invite::from_query(&query_2049).is_err());

    // Over MAX_INVITE_BYTES = 2112 rejected by parse.
    let oversized_link = format!("id:invite?{base}{}", "x".repeat(2113 - base.len()));
    assert!(oversized_link.len() > 2112);
    assert!(Invite::parse(&oversized_link).is_err());
    Ok(())
}

#[test]
fn test_rejects_wrong_schemes_and_case_mismatched_prefix_in_parse() {
    let valid_query = format!("key={KEY_LOWER}&node={NODE_LOWER}&name=Ann");
    let bad_links = [
        String::new(),
        "id:invite".to_owned(),
        format!("ID:invite?{valid_query}"),
        format!("id:INVITE?{valid_query}"),
        format!("/invite?{valid_query}"),
        format!("https://example.test/invite?{valid_query}"),
        format!("id://invite?{valid_query}"),
    ];

    for link in &bad_links {
        assert!(
            Invite::parse(link).is_err(),
            "invalid scheme unexpectedly accepted: {link}"
        );
    }
}
