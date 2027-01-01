//! Additive integration tests for `id_import_atproto::cid` codec isolation,
//! zero-allocation base32 round-tripping, and repository boundary guards.

use id_import_atproto::cid::{Cid, DAG_CBOR_CODEC, RAW_CODEC, SHA2_256_CODE, SHA2_256_LEN};
use id_import_atproto::error::{Error, Result};

#[test]
fn dag_cbor_and_raw_cids_never_alias_and_round_trip_binary_and_base32() -> Result<()> {
    let payload = b"atproto-block-payload-1050z";
    let cbor_cid = Cid::for_bytes(payload);
    let raw_cid = Cid::for_blob_bytes(payload);

    assert_eq!(cbor_cid.codec(), DAG_CBOR_CODEC);
    assert!(cbor_cid.is_dag_cbor());
    assert!(!cbor_cid.is_raw());
    assert_eq!(cbor_cid.codec_name(), "dag-cbor");

    assert_eq!(raw_cid.codec(), RAW_CODEC);
    assert!(raw_cid.is_raw());
    assert!(!raw_cid.is_dag_cbor());
    assert_eq!(raw_cid.codec_name(), "raw");

    // Same digest, distinct codecs => never equal.
    assert_eq!(cbor_cid.digest(), raw_cid.digest());
    assert_ne!(cbor_cid, raw_cid);
    assert!(cbor_cid.verify_bytes(payload));
    assert!(raw_cid.verify_bytes(payload));
    assert!(!cbor_cid.verify_bytes(b"tampered"));

    // Binary and base32-lower round-trip preserves codec and digest.
    for cid in [cbor_cid, raw_cid] {
        let bin = cid.to_bytes();
        assert_eq!(bin.len(), 4 + SHA2_256_LEN);
        assert_eq!(Cid::from_bytes(&bin)?, cid);

        let text = format!("{cid}");
        assert!(text.starts_with('b'));
        assert_eq!(text.len(), 59);
        assert_eq!(Cid::parse(&text)?, cid);
    }
    Ok(())
}

#[test]
fn repo_boundary_rejects_raw_blob_cids_and_malformed_inputs() -> Result<()> {
    let payload = b"blob-bytes-1050z";
    let cbor_bytes = Cid::for_bytes(payload).to_bytes();
    let raw_bytes = Cid::for_blob_bytes(payload).to_bytes();

    // read_from_repo accepts dag-cbor and rejects raw blob CIDs.
    let (repo_cid, consumed) = Cid::read_from_repo(&cbor_bytes)?;
    assert_eq!(consumed, cbor_bytes.len());
    assert!(repo_cid.is_dag_cbor());
    assert!(matches!(
        Cid::read_from_repo(&raw_bytes),
        Err(Error::InvalidCid(_))
    ));

    // Trailing bytes are rejected by from_bytes, but tolerated by read_from.
    let mut with_trailing = cbor_bytes.clone();
    with_trailing.push(0xff);
    let (_, used) = Cid::read_from(&with_trailing)?;
    assert_eq!(used, cbor_bytes.len());
    assert!(matches!(
        Cid::from_bytes(&with_trailing),
        Err(Error::InvalidCid(_))
    ));

    // Unsupported version, codec, multihash code, truncated digest, and missing 'b' prefix.
    let mut bad_ver = cbor_bytes.clone();
    bad_ver[0] = 0x02;
    assert!(matches!(
        Cid::from_bytes(&bad_ver),
        Err(Error::InvalidCid(_))
    ));

    let mut bad_codec = cbor_bytes.clone();
    bad_codec[1] = 0x70;
    assert!(matches!(
        Cid::from_bytes(&bad_codec),
        Err(Error::InvalidCid(_))
    ));

    let mut bad_hash = cbor_bytes.clone();
    assert_eq!(u64::from(bad_hash[2]), SHA2_256_CODE);
    bad_hash[2] = 0x13;
    assert!(matches!(
        Cid::from_bytes(&bad_hash),
        Err(Error::InvalidCid(_))
    ));

    assert!(matches!(
        Cid::from_bytes(&cbor_bytes[..10]),
        Err(Error::InvalidCid(_))
    ));
    assert!(matches!(
        Cid::parse("znotbase32"),
        Err(Error::InvalidCid(_))
    ));
    Ok(())
}
