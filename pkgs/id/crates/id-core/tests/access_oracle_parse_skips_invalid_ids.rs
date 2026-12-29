//! `AccessPolicy` oracle: `parse_allowed_nodes` skips invalid lines.
//!
//! Refs #10192

use id_core::access::parse_allowed_nodes;
use iroh_base::SecretKey;

#[test]
fn parse_allowed_nodes_skips_invalid_entries_and_keeps_valid() {
    let valid = SecretKey::from_bytes(&[14_u8; 32]).public();
    let text = format!("not-a-valid-id\n{valid}\n12345\n");

    assert_eq!(parse_allowed_nodes(&text), vec![valid]);
}
