//! Scale, canonical CBOR, CID verification, and multi-DID store regression tests
//! for `id-import-atproto`.

use id_import_atproto::apply::{MemoryRecordStore, RecordStore, StoredRecord, value_to_json};
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::{Cid, base32_decode, base32_encode, read_varint, write_varint};

fn build_stored_record(
    collection: &str,
    rkey: &str,
    seq: i64,
    link: Cid,
) -> Result<StoredRecord, Box<dyn std::error::Error>> {
    let value = Value::Map(vec![
        ("$type".to_owned(), Value::Text(collection.to_owned())),
        ("seq".to_owned(), Value::Int(seq)),
        ("ref".to_owned(), Value::Link(link)),
        ("text".to_owned(), Value::Text(format!("post #{seq}"))),
    ]);
    let bytes = value.encode_canonical()?;
    let cid = Cid::for_bytes(&bytes);
    Ok(StoredRecord {
        collection: collection.to_owned(),
        rkey: rkey.to_owned(),
        cid,
        bytes,
        value,
    })
}

#[test]
fn memory_record_store_handles_multi_did_bulk_upsert_and_delete()
-> Result<(), Box<dyn std::error::Error>> {
    let mut store = MemoryRecordStore::new();
    let did_a = "did:plc:scalealpha000000000001";
    let did_b = "did:plc:scalebeta0000000000002";
    let anchor = Cid::for_bytes(b"scale-anchor-payload");

    for idx in 0..120i64 {
        let rkey = format!("3kscale{idx:05}");
        let rec_a = build_stored_record("app.bsky.feed.post", &rkey, idx, anchor.clone())?;
        store.put_record(did_a, &rec_a)?;

        if idx % 2 == 0 {
            let rec_b = build_stored_record("app.bsky.feed.like", &rkey, idx, anchor.clone())?;
            store.put_record(did_b, &rec_b)?;
        }
    }

    assert_eq!(store.list_records(did_a)?.len(), 120);
    assert_eq!(store.list_records(did_b)?.len(), 60);

    // Overwrite 30 existing keys on did_a with updated sequence numbers.
    for idx in 0..30i64 {
        let rkey = format!("3kscale{idx:05}");
        let updated =
            build_stored_record("app.bsky.feed.post", &rkey, idx + 10_000, anchor.clone())?;
        store.put_record(did_a, &updated)?;
    }
    assert_eq!(store.list_records(did_a)?.len(), 120);

    let fetched = store.get_record(did_a, "app.bsky.feed.post", "3kscale00005")?;
    match fetched {
        Some(rec) => {
            assert!(rec.cid.verify_bytes(&rec.bytes));
            let json = value_to_json(&rec.value);
            assert_eq!(json["seq"], serde_json::json!(10_005));
        }
        None => return Err("expected updated record 3kscale00005 to exist".into()),
    }

    // Delete half of did_a records and confirm did_b remains isolated.
    for idx in 0..60i64 {
        let rkey = format!("3kscale{idx:05}");
        store.delete_record(did_a, "app.bsky.feed.post", &rkey)?;
    }
    assert_eq!(store.list_records(did_a)?.len(), 60);
    assert_eq!(store.list_records(did_b)?.len(), 60);
    assert!(
        store
            .get_record(did_a, "app.bsky.feed.post", "3kscale00000")?
            .is_none()
    );
    Ok(())
}

#[test]
fn canonical_cbor_and_cid_roundtrip_across_encodings() -> Result<(), Box<dyn std::error::Error>> {
    let blob_cid = Cid::for_blob_bytes(b"binary-attachment-sample-0354z");
    assert!(blob_cid.verify_bytes(b"binary-attachment-sample-0354z"));
    assert!(!blob_cid.verify_bytes(b"tampered-attachment"));

    let cid_bytes = blob_cid.to_bytes();
    let parsed_from_bytes = Cid::from_bytes(&cid_bytes)?;
    assert_eq!(parsed_from_bytes, blob_cid);

    let cid_text = blob_cid.to_string();
    let parsed_from_text = Cid::parse(&cid_text)?;
    assert_eq!(parsed_from_text, blob_cid);

    let value = Value::Map(vec![
        ("z_key".to_owned(), Value::Int(42)),
        ("a_key".to_owned(), Value::Link(blob_cid)),
        ("m_key".to_owned(), Value::Text("canonical".to_owned())),
    ]);
    let encoded = value.encode_canonical()?;
    let decoded = Value::decode_exact(&encoded)?;
    assert_eq!(decoded.encode_canonical()?, encoded);

    // Verify varint and base32 helpers over boundary values.
    for sample in [0u64, 1, 127, 128, 16_384, u32::MAX as u64, (1u64 << 53) - 1] {
        let mut buf = Vec::new();
        write_varint(&mut buf, sample);
        let mut pos = 0usize;
        let out = read_varint(&buf, &mut pos)?;
        assert_eq!(out, sample);
        assert_eq!(pos, buf.len());
    }

    let raw = b"atproto-base32-scale-check-0354z";
    let enc = base32_encode(raw);
    let dec = base32_decode(&enc)?;
    assert_eq!(dec, raw);
    Ok(())
}
