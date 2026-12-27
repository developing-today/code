//! AccessPolicy oracle: parse_allowed_nodes strips comments and blanks.
//!
//! Refs #10192

use id_core::access::parse_allowed_nodes;
use iroh_base::SecretKey;

#[test]
fn parse_allowed_nodes_ignores_comments_and_whitespace() {
    let a = SecretKey::from_bytes(&[12_u8; 32]).public();
    let b = SecretKey::from_bytes(&[13_u8; 32]).public();
    let text = format!(
        "# header comment\n\n  {a}  # primary writer\n   \n{b}\n# trailing\n"
    );

    assert_eq!(parse_allowed_nodes(&text), vec![a, b]);
}
