//! RFC 9116 security.txt lint tests (issue #25202).
//! Oracle: RFC 9116 — Expires exactly once and renewed
//! before it lapses (§2.5.3), Canonical URIs over HTTPS
//! (§2.5.1), Encryption values are URI references (§3).

use idp_provider::security_txt_lint::{Finding, Problem, evaluate, parse_iso8601_epoch};

// 2027-01-01T00:00:00Z — a fixed "now" for every test.
const NOW: i64 = 1_798_761_600;
// Renewal-alert window: 30 days.
const WINDOW: i64 = 30 * 86_400;

fn healthy() -> String {
    concat!(
        "# security.txt\n",
        "Contact: mailto:security@example.com\n",
        "Expires: 2028-01-01T00:00:00Z\n",
        "Encryption: https://example.com/pgp-key.txt\n",
        "Canonical: https://example.com/.well-known/security.txt\n",
    )
    .to_string()
}

#[test]
fn healthy_file_passes() {
    assert_eq!(evaluate(&healthy(), NOW, WINDOW), Vec::<Finding>::new());
}

#[test]
fn iso8601_epoch_parsing_is_exact() {
    assert_eq!(parse_iso8601_epoch("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(
        parse_iso8601_epoch("2027-01-01T00:00:00Z"),
        Some(1_798_761_600)
    );
    // An explicit offset normalizes to the same instant.
    assert_eq!(
        parse_iso8601_epoch("2027-01-01T01:00:00+01:00"),
        Some(1_798_761_600)
    );
    assert_eq!(parse_iso8601_epoch("2027-01-01"), None);
    assert_eq!(parse_iso8601_epoch("not a date"), None);
}

#[test]
fn missing_expires_is_a_whole_file_finding() {
    let text = "Contact: mailto:security@example.com\n";
    assert_eq!(
        evaluate(text, NOW, WINDOW),
        vec![Finding {
            line: 0,
            problem: Problem::MissingExpires,
        }]
    );
}

#[test]
fn duplicate_and_malformed_expires_are_flagged() {
    let dup = format!("{}Expires: 2029-01-01T00:00:00Z\n", healthy());
    let findings = evaluate(&dup, NOW, WINDOW);
    assert_eq!(findings.len(), 1);
    assert!(matches!(findings[0].problem, Problem::DuplicateExpires(_)));
    let bad = healthy().replace("2028-01-01T00:00:00Z", "next Tuesday");
    assert_eq!(
        evaluate(&bad, NOW, WINDOW),
        vec![Finding {
            line: 3,
            problem: Problem::MalformedExpires("next Tuesday".to_string()),
        }]
    );
}

#[test]
fn elapsed_and_within_window_expires_are_flagged() {
    let elapsed = healthy().replace("2028-01-01T00:00:00Z", "2026-06-01T00:00:00Z");
    assert_eq!(
        evaluate(&elapsed, NOW, WINDOW),
        vec![Finding {
            line: 3,
            problem: Problem::ExpiresElapsed(1_780_272_000),
        }]
    );
    // Ten days after NOW: inside the 30-day alert window.
    let soon = healthy().replace("2028-01-01T00:00:00Z", "2027-01-11T00:00:00Z");
    assert_eq!(
        evaluate(&soon, NOW, WINDOW),
        vec![Finding {
            line: 3,
            problem: Problem::ExpiresWithinAlertWindow(1_799_625_600),
        }]
    );
}

#[test]
fn non_https_canonical_and_non_uri_encryption_are_flagged() {
    let text = healthy()
        .replace(
            "Canonical: https://example.com/.well-known/security.txt",
            "Canonical: http://example.com/.well-known/security.txt",
        )
        .replace(
            "Encryption: https://example.com/pgp-key.txt",
            "Encryption: ask the office for our key",
        );
    assert_eq!(
        evaluate(&text, NOW, WINDOW),
        vec![
            Finding {
                line: 4,
                problem: Problem::EncryptionNotUri("ask the office for our key".to_string()),
            },
            Finding {
                line: 5,
                problem: Problem::NonHttpsCanonical(
                    "http://example.com/.well-known/security.txt".to_string()
                ),
            },
        ]
    );
    // A mailto: Encryption URI is a URI and passes.
    let mailto = healthy().replace(
        "Encryption: https://example.com/pgp-key.txt",
        "Encryption: mailto:security@example.com",
    );
    assert_eq!(evaluate(&mailto, NOW, WINDOW), Vec::<Finding>::new());
}

#[test]
fn malformed_line_is_flagged_and_signature_block_is_skipped() {
    let text = format!(
        "{}this line has no colon\n-----BEGIN PGP SIGNATURE-----\n\nabc:def not a field\n-----END PGP SIGNATURE-----\n",
        healthy()
    );
    assert_eq!(
        evaluate(&text, NOW, WINDOW),
        vec![Finding {
            line: 6,
            problem: Problem::MalformedLine("this line has no colon".to_string()),
        }]
    );
}
