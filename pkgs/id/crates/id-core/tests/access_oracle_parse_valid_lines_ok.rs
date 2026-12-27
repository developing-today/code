//! `AccessPolicy` oracle: `parse_allowed_nodes` parses valid lines.
//!
//! Refs #10192

use id_core::access::parse_allowed_nodes;
use iroh_base::SecretKey;

#[test]
fn parse_allowed_nodes_parses_multiple_valid_ids() {
    let a = SecretKey::from_bytes(&[10_u8; 32]).public();
    let b = SecretKey::from_bytes(&[11_u8; 32]).public();
    let text = format!("{a}\n{b}\n");

    let parsed = parse_allowed_nodes(&text);
    assert_eq!(parsed, vec![a, b]);
}
