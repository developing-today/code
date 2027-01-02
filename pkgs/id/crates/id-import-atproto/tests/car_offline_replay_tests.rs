//! Offline-replay verification tests for `id_import_atproto::car::CarArchive`
//! (`Refs #13787`).
//!
//! Exercises CAR v1 header validation, section framing and truncation
//! fail-closed behavior, repository-boundary CID codec enforcement (`0x71`
//! `dag-cbor` vs `0x55` `raw`), forged-block detection via `Cid::verify_bytes`,
//! non-canonical DAG-CBOR header rejection, duplicate-CID lookup precedence,
//! and byte-for-byte deterministic round-trips without any network or disk IO.

use std::error::Error as StdError;

use id_import_atproto::car::CarArchive;
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::{Cid, write_varint};
use id_import_atproto::error::Error;

fn frame_header(header_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(&mut out, header_bytes.len() as u64);
    out.extend_from_slice(header_bytes);
    out
}

#[test]
fn offline_replay_car_header_validation_rejects_bad_version_missing_fields_and_non_link_roots()
-> Result<(), Box<dyn StdError>> {
    // Empty input and malformed header length varints fail closed.
    assert!(matches!(CarArchive::read(&[]), Err(Error::Car(_))));
    assert!(matches!(CarArchive::read(&[0x80]), Err(Error::Car(_))));
    assert!(matches!(CarArchive::read(&[0x80; 10]), Err(Error::Car(_))));
    assert!(matches!(
        CarArchive::read(&[0x20, 0xa0]),
        Err(Error::Car(_))
    ));

    let root = Cid::for_bytes(b"root-commit");

    // Unsupported CAR versions (0, 2, -1) fail closed.
    for bad_version in [0_i64, 2_i64, -1_i64] {
        let header = Value::Map(vec![
            ("roots".to_owned(), Value::Array(vec![Value::Link(root)])),
            ("version".to_owned(), Value::Int(bad_version)),
        ]);
        let framed = frame_header(&header.encode_canonical()?);
        assert!(matches!(CarArchive::read(&framed), Err(Error::Car(_))));
    }

    // Missing version fails closed.
    let no_version = Value::Map(vec![(
        "roots".to_owned(),
        Value::Array(vec![Value::Link(root)]),
    )]);
    assert!(matches!(
        CarArchive::read(&frame_header(&no_version.encode_canonical()?)),
        Err(Error::Car(_))
    ));

    // Missing roots or non-array roots fails closed.
    let no_roots = Value::Map(vec![("version".to_owned(), Value::Int(1))]);
    assert!(matches!(
        CarArchive::read(&frame_header(&no_roots.encode_canonical()?)),
        Err(Error::Car(_))
    ));

    let non_array_roots = Value::Map(vec![
        ("roots".to_owned(), Value::Link(root)),
        ("version".to_owned(), Value::Int(1)),
    ]);
    assert!(matches!(
        CarArchive::read(&frame_header(&non_array_roots.encode_canonical()?)),
        Err(Error::Car(_))
    ));

    // Non-link root entry inside roots array fails closed.
    let bad_root_item = Value::Map(vec![
        (
            "roots".to_owned(),
            Value::Array(vec![Value::Text("not-a-cid".to_owned())]),
        ),
        ("version".to_owned(), Value::Int(1)),
    ]);
    assert!(matches!(
        CarArchive::read(&frame_header(&bad_root_item.encode_canonical()?)),
        Err(Error::Car(_))
    ));

    Ok(())
}

#[test]
fn offline_replay_car_section_boundaries_reject_truncation_overflow_and_zero_length()
-> Result<(), Box<dyn StdError>> {
    let payload = b"deterministic-block-payload";
    let cid = Cid::for_bytes(payload);
    let bytes = CarArchive::write(&[cid], &[(cid, payload.to_vec())])?;

    let parsed = CarArchive::read(&bytes)?;
    assert_eq!(parsed.roots, vec![cid]);
    assert_eq!(parsed.block_count(), 1);
    assert!(!parsed.is_empty());
    assert_eq!(parsed.total_block_bytes(), payload.len());
    assert_eq!(parsed.block(&cid), Some(payload.as_slice()));
    assert!(cid.verify_bytes(payload));

    // Every strict prefix of a 1-block CAR is either a truncated header,
    // a header-only archive (at exact header end), or a truncated section.
    let header_only = CarArchive::write(&[cid], &[])?;
    for cut in 0..bytes.len() {
        if cut == header_only.len() {
            let empty_car = CarArchive::read(&bytes[..cut])?;
            assert!(empty_car.is_empty());
            assert_eq!(empty_car.roots, vec![cid]);
        } else {
            assert!(matches!(
                CarArchive::read(&bytes[..cut]),
                Err(Error::Car(_))
            ));
        }
    }

    // Trailing zero-length section, truncated varint, or overlong varint fails closed.
    let mut with_zero_section = bytes.clone();
    with_zero_section.push(0x00);
    assert!(matches!(
        CarArchive::read(&with_zero_section),
        Err(Error::Car(_))
    ));

    let mut with_trunc_varint = bytes.clone();
    with_trunc_varint.push(0x80);
    assert!(matches!(
        CarArchive::read(&with_trunc_varint),
        Err(Error::Car(_))
    ));

    let mut with_overlong_varint = bytes;
    with_overlong_varint.extend_from_slice(&[0x80; 10]);
    assert!(matches!(
        CarArchive::read(&with_overlong_varint),
        Err(Error::Car(_))
    ));

    Ok(())
}

#[test]
fn offline_replay_car_rejects_raw_blob_cid_and_invalid_cid_in_repository_section()
-> Result<(), Box<dyn StdError>> {
    let root = Cid::for_bytes(b"repo-root");
    let header_only = CarArchive::write(&[root], &[])?;

    // Repository CAR sections must carry dag-cbor (0x71) CIDs; a raw blob (0x55) CID fails closed.
    let raw_blob_payload = b"raw-blob-bytes";
    let raw_cid = Cid::for_blob_bytes(raw_blob_payload);
    assert!(raw_cid.is_raw());
    let mut with_raw_section = header_only.clone();
    let raw_cid_bytes = raw_cid.to_bytes();
    write_varint(
        &mut with_raw_section,
        (raw_cid_bytes.len() + raw_blob_payload.len()) as u64,
    );
    with_raw_section.extend_from_slice(&raw_cid_bytes);
    with_raw_section.extend_from_slice(raw_blob_payload);
    assert!(matches!(
        CarArchive::read(&with_raw_section),
        Err(Error::Car(_))
    ));

    // Unsupported CID version (0x00) in a section fails closed.
    let mut bad_cid_version = header_only.clone();
    let mut malformed_cid = root.to_bytes();
    malformed_cid[0] = 0x00;
    write_varint(&mut bad_cid_version, malformed_cid.len() as u64);
    bad_cid_version.extend_from_slice(&malformed_cid);
    assert!(matches!(
        CarArchive::read(&bad_cid_version),
        Err(Error::Car(_))
    ));

    // Unsupported multihash code (0x13 instead of sha2-256 0x12) fails closed.
    let mut bad_multihash = header_only;
    let mut wrong_hash_cid = root.to_bytes();
    wrong_hash_cid[2] = 0x13;
    write_varint(&mut bad_multihash, wrong_hash_cid.len() as u64);
    bad_multihash.extend_from_slice(&wrong_hash_cid);
    assert!(matches!(
        CarArchive::read(&bad_multihash),
        Err(Error::Car(_))
    ));

    Ok(())
}

#[test]
fn offline_replay_car_forged_block_detected_by_cid_verify_bytes()
-> Result<(), Box<dyn StdError>> {
    let genuine_bytes = b"genuine-dag-cbor-block";
    let forged_bytes = b"forged-tampered-block";
    let claimed_cid = Cid::for_bytes(genuine_bytes);

    let raw_same_digest = Cid::for_blob_bytes(genuine_bytes);
    assert_ne!(claimed_cid, raw_same_digest);
    assert!(claimed_cid.is_dag_cbor());
    assert!(raw_same_digest.is_raw());

    let forged_car_bytes =
        CarArchive::write(&[claimed_cid], &[(claimed_cid, forged_bytes.to_vec())])?;
    let parsed = CarArchive::read(&forged_car_bytes)?;

    let stored = parsed
        .block(&claimed_cid)
        .ok_or("claimed CID missing from parsed CAR")?;
    assert_eq!(stored, forged_bytes);
    assert!(!claimed_cid.verify_bytes(stored));
    assert!(claimed_cid.verify_bytes(genuine_bytes));

    Ok(())
}

#[test]
fn offline_replay_car_duplicate_cid_precedence_and_roundtrip_determinism()
-> Result<(), Box<dyn StdError>> {
    let cid = Cid::for_bytes(b"canonical-block");
    let first = b"first-duplicate-payload";
    let second = b"second-duplicate-payload";

    let raw = CarArchive::write(
        &[cid],
        &[(cid, first.to_vec()), (cid, second.to_vec())],
    )?;
    let parsed = CarArchive::read(&raw)?;

    // Pin the current duplicate-CID lookup split: `block()` returns first match
    // while `block_map()` retains the last match for the same CID.
    assert_eq!(parsed.block_count(), 2);
    assert_eq!(parsed.total_block_bytes(), first.len() + second.len());
    assert_eq!(parsed.block(&cid), Some(first.as_slice()));
    let map = parsed.block_map();
    assert_eq!(map.len(), 1);
    assert_eq!(map.get(&cid).copied(), Some(second.as_slice()));

    // Deterministic write -> read -> write round-trip for a multi-block archive.
    let a = Cid::for_bytes(b"alpha");
    let b = Cid::for_bytes(b"beta");
    let canonical_raw = CarArchive::write(
        &[a],
        &[(a, b"alpha".to_vec()), (b, b"beta".to_vec())],
    )?;
    let reparsed = CarArchive::read(&canonical_raw)?;
    let rewritten = CarArchive::write(&reparsed.roots, &reparsed.blocks)?;
    assert_eq!(rewritten, canonical_raw);

    Ok(())
}

#[test]
fn offline_replay_car_non_canonical_header_cbor_and_trailing_header_bytes_rejected()
-> Result<(), Box<dyn StdError>> {
    // Non-canonical DAG-CBOR map ordering: key `"version"` (len 7) placed before
    // `"roots"` (len 5), violating canonical length-first key sorting.
    let mut non_canonical_header = Vec::new();
    non_canonical_header.push(0xa2); // map(2)
    non_canonical_header.push(0x67); // text(7)
    non_canonical_header.extend_from_slice(b"version");
    non_canonical_header.push(0x01); // uint(1)
    non_canonical_header.push(0x65); // text(5)
    non_canonical_header.extend_from_slice(b"roots");
    non_canonical_header.push(0x80); // array(0)
    assert!(matches!(
        CarArchive::read(&frame_header(&non_canonical_header)),
        Err(Error::Car(_))
    ));

    // Canonical header with a trailing junk byte inside declared header_len fails closed.
    let canonical = Value::Map(vec![
        ("roots".to_owned(), Value::Array(Vec::new())),
        ("version".to_owned(), Value::Int(1)),
    ])
    .encode_canonical()?;
    let mut with_trailing = canonical;
    with_trailing.push(0x00);
    assert!(matches!(
        CarArchive::read(&frame_header(&with_trailing)),
        Err(Error::Car(_))
    ));

    Ok(())
}
