//! RFC 8701 GREASE tests (issue #24969). Oracles: RFC 8701 §2 —
//! exactly sixteen reserved values `0x0A0A, 0x1A1A, …, 0xFAFA`;
//! §3 — endpoints ignore GREASE values in every ClientHello list
//! during negotiation; the JA4 specification — GREASE values are
//! stripped before fingerprinting, so the fingerprint is
//! invariant under GREASE insertion or reordering.

use idp_provider::rfc8701::{
    GREASE_VALUES, ParseError, effective_extension_types, is_grease, ja4_value_list, negotiate,
    parse_extension_types, strip_grease,
};

#[test]
fn grease_table_is_exactly_the_rfc8701_sixteen() {
    assert_eq!(GREASE_VALUES.len(), 16);
    for (n, value) in GREASE_VALUES.iter().enumerate() {
        assert_eq!(*value, 0x0A0A + 0x1010 * (n as u16));
    }
}

#[test]
fn is_grease_matches_the_table_and_nothing_else() {
    for value in GREASE_VALUES {
        assert!(is_grease(value), "{value:#06x} must be GREASE");
    }
    // Real TLS values are never GREASE: TLS 1.3 cipher suites,
    // common extensions, named groups, signature schemes.
    for value in [
        0x1301u16, 0x1302, 0x1303, 0x0000, 0x0010, 0x002B, 0x001D, 0x0403, 0x0804,
    ] {
        assert!(!is_grease(value), "{value:#06x} must not be GREASE");
    }
    // Near misses: equal bytes with the wrong low nibble, and the
    // right low nibble with unequal bytes.
    assert!(!is_grease(0x0B0B));
    assert!(!is_grease(0x0000));
    assert!(!is_grease(0x0A1A));
    assert!(!is_grease(0x1A0A));
    // The closed form and the table agree on every input class:
    // exactly the bytes 0x?A doubled.
    for byte in 0u16..=0xFF {
        let doubled = (byte << 8) | byte;
        assert_eq!(is_grease(doubled), GREASE_VALUES.contains(&doubled));
    }
}

#[test]
fn negotiation_ignores_grease_cipher_suites() {
    // Client offers a GREASE value first (as RFC 8701 §3 senders
    // do), then TLS_AES_128_GCM_SHA256 and TLS_AES_256_GCM_SHA384.
    let offered = [0x2A2A, 0x1301, 0x1302];
    let supported = [0x1302, 0x1301];
    // Client preference order wins among real values; the GREASE
    // value is skipped even though it is offered first.
    assert_eq!(negotiate(&offered, &supported), Some(0x1301));
}

#[test]
fn negotiation_selects_nothing_from_all_grease_offers() {
    // Every GREASE value offered, in every combination: no
    // negotiation result, and never a GREASE selection — even if
    // the server's supported list (incorrectly) contains GREASE.
    assert_eq!(negotiate(&GREASE_VALUES, &[0x1301]), None);
    assert_eq!(negotiate(&GREASE_VALUES, &GREASE_VALUES), None);
    assert_eq!(negotiate(&[], &[0x1301]), None);
}

#[test]
fn negotiation_ignores_grease_in_groups_schemes_and_versions() {
    // Supported groups: GREASE entry ahead of X25519 (0x001D).
    assert_eq!(
        negotiate(&[0x7A7A, 0x001D, 0x0017], &[0x0017, 0x001D]),
        Some(0x001D)
    );
    // Signature schemes: GREASE entry ahead of rsa_pss_rsae_sha256.
    assert_eq!(negotiate(&[0xBABA, 0x0804], &[0x0804]), Some(0x0804));
    // Supported versions: GREASE entry ahead of TLS 1.3 (0x0304).
    assert_eq!(
        negotiate(&[0x0A0A, 0x0304, 0x0303], &[0x0304]),
        Some(0x0304)
    );
}

#[test]
fn strip_grease_removes_all_sixteen_and_preserves_order() {
    let mut mixed = vec![0x1301];
    mixed.extend_from_slice(&GREASE_VALUES);
    mixed.push(0x1302);
    assert_eq!(strip_grease(&mixed), vec![0x1301, 0x1302]);
    assert!(strip_grease(&GREASE_VALUES).is_empty());
    assert_eq!(strip_grease(&[]), Vec::<u16>::new());
}

/// Build one extension record: type (2 bytes) + length (2 bytes)
/// + a zero-filled body of `body_len` bytes.
fn extension(ext_type: u16, body_len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&ext_type.to_be_bytes());
    out.extend_from_slice(&(body_len as u16).to_be_bytes());
    out.resize(4 + body_len, 0);
    out
}

#[test]
fn parser_tolerates_grease_extension_types() {
    // server_name (0x0000), a GREASE extension, supported_versions
    // (0x002B), another GREASE extension: all parse in wire order.
    let mut block = extension(0x0000, 3);
    block.extend(extension(0x4A4A, 0));
    block.extend(extension(0x002B, 2));
    block.extend(extension(0xFAFA, 5));
    assert_eq!(
        parse_extension_types(&block),
        Ok(vec![0x0000, 0x4A4A, 0x002B, 0xFAFA])
    );
    // The effective view drops the GREASE types, keeping order.
    assert_eq!(effective_extension_types(&block), Ok(vec![0x0000, 0x002B]));
    // An empty block is a valid ClientHello with no extensions.
    assert_eq!(parse_extension_types(&[]), Ok(vec![]));
}

#[test]
fn parser_rejects_truncated_blocks_without_panicking() {
    // Header cut short.
    assert_eq!(
        parse_extension_types(&[0x00, 0x2B, 0x00]),
        Err(ParseError::Truncated)
    );
    // Body cut short: declares 4 bytes, carries 1.
    let mut block = extension(0x002B, 4);
    block.truncate(5);
    assert_eq!(parse_extension_types(&block), Err(ParseError::Truncated));
}

#[test]
fn ja4_list_strips_grease_and_sorts() {
    // JA4 cipher list form: GREASE out, ascending sort, lowercase
    // four-digit hex, comma-separated.
    assert_eq!(ja4_value_list(&[0x1302, 0x1A1A, 0x1301]), "1301,1302");
    assert_eq!(ja4_value_list(&GREASE_VALUES), "");
    assert_eq!(ja4_value_list(&[]), "");
}

#[test]
fn ja4_fingerprint_is_invariant_under_grease_placement() {
    let ciphers = [0x1301, 0x1302, 0x1303];
    let extensions = [0x0000, 0x0010, 0x002B, 0x0033];
    let base = format!(
        "{}/{}",
        ja4_value_list(&ciphers),
        ja4_value_list(&extensions)
    );

    // Insert every GREASE value at the front, middle, and end of
    // both lists: the fingerprint must not move.
    for grease in GREASE_VALUES {
        let mut c = vec![grease];
        c.extend_from_slice(&ciphers);
        c.push(grease);
        let mut e = vec![extensions[0], grease];
        e.extend_from_slice(&extensions[1..]);
        assert_eq!(
            format!("{}/{}", ja4_value_list(&c), ja4_value_list(&e)),
            base
        );
    }
}
