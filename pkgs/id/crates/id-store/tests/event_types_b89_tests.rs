#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::event_types::{
    Block, BlockKind, Chain, FILE_NAME, Ingest, Refusal, be_u64, corrupt, hash_of, seq_num,
};
use p2panda_core::Hash;

#[test]
fn chain_encode_decode_roundtrip_preserves_fields() {
    assert_eq!(FILE_NAME, "events.redb");
    let chain = Chain {
        next_seq: seq_num(7).unwrap(),
        head: Some(Hash::digest(b"head-7")),
        frozen: true,
    };
    let encoded = chain.encode();
    let decoded = Chain::decode(&encoded).unwrap();
    assert_eq!(decoded, chain);
    assert!(Chain::decode(&[0u8; 4]).is_err());
}

#[test]
fn block_codec_and_expiry_activity() {
    let block = Block {
        kind: BlockKind::PeerKey,
        value: vec![0xAB; 32],
        added_at_ms: 1_000,
        reason: "spam".to_owned(),
        expires_at_ms: Some(5_000),
    };
    assert!(block.is_active(4_999));
    assert!(!block.is_active(5_000));

    let key = block.key();
    let val = block.encode();
    let decoded = Block::decode(&key, &val).unwrap();
    assert_eq!(decoded, block);
}

#[test]
fn refusal_ingest_and_primitive_decoders() {
    assert!(Refusal::Frozen.reason().is_some());
    assert!(Refusal::Malformed("bad".to_owned()).reason().is_none());
    assert!(
        Ingest::Accepted {
            id: Hash::digest(b"ok"),
            released: vec![],
        }
        .reason()
        .is_none()
    );
    assert!(Ingest::Refused(Refusal::WaitingFull).reason().is_some());

    assert_eq!(be_u64(&42u64.to_be_bytes()).unwrap(), 42);
    assert!(be_u64(&[1, 2, 3]).is_err());
    assert!(hash_of(&[9u8; 32]).is_ok());
    assert!(hash_of(&[9u8; 10]).is_err());
    assert!(corrupt("bad row").to_string().contains("bad row"));
}
