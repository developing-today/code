//! Additive contract tests for `id_core::cose_key_thumbprint` (Refs #26924).

use id_core::canonical_cbor::Value;
use id_core::cose_key_thumbprint::{
    CKT_URI_PREFIX, CRV_ED25519, CoseKey, Curve, HashName, ThumbprintError, parse_ckt_uri,
};

#[test]
fn cose_key_thumbprint_ignores_optional_fields_and_round_trips_ckt_uris()
-> Result<(), ThumbprintError> {
    let pub_bytes = [0xabu8; 32];
    let direct = CoseKey::ed25519(pub_bytes);

    // Full COSE_Key map with extra kid (2), alg (3), and private d (-4) must yield the exact same thumbprint.
    let annotated = Value::Map(vec![
        (Value::UInt(1), Value::UInt(1)), // kty = OKP
        (Value::UInt(2), Value::Bytes(b"key-1".to_vec())),
        (Value::UInt(3), Value::Int(-8)), // EdDSA
        (Value::Int(-1), Value::UInt(CRV_ED25519 as u64)),
        (Value::Int(-2), Value::Bytes(pub_bytes.to_vec())),
        (Value::Int(-4), Value::Bytes(vec![0x99u8; 32])),
    ]);
    let reduced = CoseKey::from_cose_key(&annotated)?;
    assert_eq!(reduced, direct);
    assert_eq!(reduced.thumbprint_input()?, direct.thumbprint_input()?);

    for hash in [HashName::Sha256, HashName::Sha384, HashName::Sha512] {
        let tp = direct.thumbprint(hash)?;
        assert_eq!(tp.len(), hash.digest_len());
        let uri = direct.ckt_uri(hash)?;
        assert!(uri.starts_with(CKT_URI_PREFIX));
        assert!(uri.contains(hash.as_str()));
        assert!(direct.matches_ckt_uri(&uri)?);
        let (parsed_hash, parsed_tp) = parse_ckt_uri(&uri)?;
        assert_eq!(parsed_hash, hash);
        assert_eq!(parsed_tp, tp);
    }

    // Distinct key does not match the first key's URI.
    let other = CoseKey::ed25519([0xcdu8; 32]);
    let uri = direct.ckt_uri(HashName::Sha256)?;
    assert!(!other.matches_ckt_uri(&uri)?);
    Ok(())
}

#[test]
fn cose_key_and_ckt_uri_reject_malformed_inputs_fail_closed() {
    assert_eq!(
        CoseKey::from_cose_key(&Value::Null),
        Err(ThumbprintError::NotAMap)
    );
    assert_eq!(
        CoseKey::from_cose_key(&Value::Map(vec![])),
        Err(ThumbprintError::MissingKeyType)
    );
    assert_eq!(
        CoseKey::from_cose_key(&Value::Map(vec![(Value::UInt(1), Value::UInt(99))])),
        Err(ThumbprintError::UnsupportedKeyType)
    );

    // EC2 key with compressed boolean y (-3) fails closed with InvalidParameter(-3).
    let compressed_ec2 = Value::Map(vec![
        (Value::UInt(1), Value::UInt(2)),
        (Value::Int(-1), Value::UInt(1)),
        (Value::Int(-2), Value::Bytes(vec![1u8; 32])),
        (Value::Int(-3), Value::Bool(true)),
    ]);
    assert_eq!(
        CoseKey::from_cose_key(&compressed_ec2),
        Err(ThumbprintError::InvalidParameter { label: -3 })
    );

    // Named curve OKP is accepted as Curve::Name.
    let named_okp = Value::Map(vec![
        (Value::UInt(1), Value::UInt(1)),
        (Value::Int(-1), Value::Text("Ed25519".to_owned())),
        (Value::Int(-2), Value::Bytes(vec![7u8; 32])),
    ]);
    assert_eq!(
        CoseKey::from_cose_key(&named_okp),
        Ok(CoseKey::Okp {
            crv: Curve::Name("Ed25519".to_owned()),
            x: vec![7u8; 32],
        })
    );

    // URI errors: wrong prefix, unknown hash, invalid base64url, wrong digest length.
    assert_eq!(
        parse_ckt_uri("https://example.org/not-ckt"),
        Err(ThumbprintError::NotACktUri)
    );
    assert_eq!(
        parse_ckt_uri("urn:ietf:params:oauth:ckt:md5:AAAA"),
        Err(ThumbprintError::UnknownHashName)
    );
    assert_eq!(
        parse_ckt_uri("urn:ietf:params:oauth:ckt:sha-256:not+valid/b64="),
        Err(ThumbprintError::InvalidEncoding)
    );
    assert_eq!(
        parse_ckt_uri("urn:ietf:params:oauth:ckt:sha-256:AAAA"),
        Err(ThumbprintError::WrongLength)
    );
}
