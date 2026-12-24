#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_directory::keyset::KeysetEntry;
use id_directory::keyset_file::KeysetFile;
use tempfile::tempdir;

#[test]
fn checkpoint_pins_final_head_and_merge_records_syncs_peer() {
    let dir = tempdir().unwrap();
    let p1 = dir.path().join("node1.jsonl");
    let p2 = dir.path().join("node2.jsonl");
    let admin = SigningKey::from_bytes(&[25u8; 32]);

    let (mut kf1, _) = KeysetFile::open_or_migrate(&p1, &admin).unwrap();
    let (mut kf2, _) = KeysetFile::open_or_migrate(&p2, &admin).unwrap();
    assert_eq!(kf1.genesis_hash(), kf2.genesis_hash());

    let rec = kf1
        .append(
            &admin,
            KeysetEntry::IdpBindingBound {
                binding_id: "idp:sync".to_owned(),
            },
            None,
        )
        .unwrap();
    let cp_hash = kf1.checkpoint(&admin).unwrap();
    assert!(kf1.final_heads().contains(&cp_hash));

    let peer_records: Vec<_> = kf1.records().cloned().collect();
    let merged = kf2.merge_records(peer_records).unwrap();
    assert!(merged >= 2);
    assert!(kf2.records().any(|r| r.hash == rec.hash));
    assert!(kf2.final_heads().contains(&cp_hash));
}
