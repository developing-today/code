//! End-to-end tests for authoritative signed `.idpb` program tombstones
//! (`S1.9`): local gallery persistence, fail-closed signature/role/replay
//! verification, Iroh sync across two nodes, `fetch_checked`/install gating,
//! restart survival, tamper detection, and CRDT merge algebra.
//!
//! Oracle: v2 program ecosystem design
//! (`doc/2026-11-11T05-24-00Z_design_id_program_ecosystem_v2/`): author
//! tombstones require `issuer == record.author`, operator tombstones require
//! membership in `trusted_tombstone_keys`, delisting is monotonic and terminal
//! (cannot be undone by `publish`, `reinstate`, or lower-`seq` replay), and
//! joining valid non-equivocating `TombstoneSet`s is commutative, associative,
//! and idempotent.

use std::collections::BTreeSet;
use std::error::Error;
use std::sync::{Arc, RwLock};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_gallery::{Gallery, SearchQuery};
use id_worlds::program_gallery_admission::{
    AdmissionConfig, AdmissionError, ProgramTombstone, ReasonClass, SignedProgramTombstone,
    TOMBSTONES_FILE, TombstoneError, TombstoneRole, TombstoneSet,
};
use id_worlds::program_gallery_operator::OPERATOR_DIR;
use id_worlds::program_registry::{AdmitAll, ListQuery, RegistryError};
use id_worlds::program_registry_net::{
    REGISTRY_ALPN, RegistryNetError, RegistryProtocol, apply_tombstone, fetch_checked, list,
    publish, tombstones,
};
use id_worlds::world_session::encode_hex;
use iroh::{Endpoint, RelayMode, TransportAddr, endpoint::presets, protocol::Router};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_vk(sk: &SigningKey) -> String {
    encode_hex(&sk.verifying_key().to_bytes())
}

async fn test_endpoint() -> Result<Endpoint, Box<dyn Error>> {
    Ok(Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?)
}

fn make_bundle(
    name: &str,
    version: u64,
    payload: &[u8],
    author: &SigningKey,
) -> Result<id_worlds::program_bundle::ProgramBundle, Box<dyn Error>> {
    Ok(export(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: Some("Deterministic test world program."),
            categories: &["game"],
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )?)
}

fn sign_tombstone(
    bundle: &id_worlds::program_bundle::ProgramBundle,
    role: TombstoneRole,
    signer: &SigningKey,
    seq: u64,
    reason: ReasonClass,
    note: Option<&str>,
) -> Result<SignedProgramTombstone, Box<dyn Error>> {
    let payload = ProgramTombstone {
        record: bundle.identity(),
        role,
        issuer: hex_vk(signer),
        seq,
        issued_at: 1_800_000_000 + seq,
        reason,
        note: note.map(str::to_owned),
    };
    Ok(SignedProgramTombstone::sign(&payload, signer)?)
}

fn open_gallery_with_trusted_ops(
    dir: &std::path::Path,
    trusted_ops: BTreeSet<String>,
) -> Result<Gallery, Box<dyn Error>> {
    let mut gallery = Gallery::open_dir(dir, AdmitAll)?;
    gallery.set_admission_config(AdmissionConfig {
        trusted_tombstone_keys: trusted_ops,
        ..gallery.admission().config().clone()
    })?;
    Ok(gallery)
}

#[tokio::test]
async fn tombstone_e2e_author_and_operator_delisting_sync_and_tamper_fail_closed()
-> Result<(), Box<dyn Error>> {
    let author = key(1);
    let attacker = key(2);
    let operator = key(3);
    let untrusted_op = key(4);
    let trusted_ops = BTreeSet::from([hex_vk(&operator)]);

    let bundle_a = make_bundle("alpha", 1, b"alpha-wasm-v1", &author)?;
    let bundle_b = make_bundle("beta", 1, b"beta-wasm-v1", &author)?;
    let hash_a = bundle_a.manifest().content_hash.clone();
    let hash_b = bundle_b.manifest().content_hash.clone();
    let bytes_a = bundle_a.to_bytes();
    let bytes_b = bundle_b.to_bytes();

    let dir1 = tempfile::tempdir()?;
    let dir2 = tempfile::tempdir()?;
    let gallery1 = Arc::new(RwLock::new(open_gallery_with_trusted_ops(
        dir1.path(),
        trusted_ops.clone(),
    )?));
    let gallery2 = Arc::new(RwLock::new(open_gallery_with_trusted_ops(
        dir2.path(),
        trusted_ops.clone(),
    )?));

    let ep1 = test_endpoint().await?;
    let ep2 = test_endpoint().await?;
    let router1 = Router::builder(ep1.clone())
        .accept(
            REGISTRY_ALPN,
            RegistryProtocol::new(gallery1.clone()).accepting_publish(),
        )
        .spawn();
    let router2 = Router::builder(ep2.clone())
        .accept(
            REGISTRY_ALPN,
            RegistryProtocol::new(gallery2.clone()).accepting_publish(),
        )
        .spawn();
    let addr1 = ep1.addr();
    let addr2 = ep2.addr();
    assert!(addr1.addrs.iter().any(|a| matches!(a, TransportAddr::Ip(_))));

    // Publish both bundles over Iroh to Node 1 and Node 2.
    publish(&ep2, addr1.clone(), &bytes_a).await?;
    publish(&ep2, addr1.clone(), &bytes_b).await?;
    publish(&ep1, addr2.clone(), &bytes_a).await?;
    publish(&ep1, addr2.clone(), &bytes_b).await?;

    let listed = list(&ep2, addr1.clone(), &ListQuery::default()).await?;
    assert_eq!(listed.len(), 2);
    let search_hits = gallery1
        .read()
        .map_err(|e| e.to_string())?
        .search(&SearchQuery {
            text: "alpha".to_owned(),
            ..Default::default()
        })?;
    assert_eq!(search_hits.len(), 1);

    // Node 2 fetches and passes tombstone check before delisting.
    let fetched = fetch_checked(&ep2, addr1.clone(), &hash_a, &TombstoneSet::default()).await?;
    assert_eq!(fetched.manifest().content_hash, hash_a);

    // Reject forged author, unsigned/malformed, duplicate-key, seq==0, unauthorized op, tampered payload.
    let forged_author = SignedProgramTombstone {
        tombstone: serde_json::to_string(&ProgramTombstone {
            record: bundle_a.identity(),
            role: TombstoneRole::Author,
            issuer: hex_vk(&attacker),
            seq: 1,
            issued_at: 1_800_000_001,
            reason: ReasonClass::Malware,
            note: None,
        })?,
        signature: "00".repeat(64),
    };
    assert!(forged_author.verify().is_err());

    let bad_op = sign_tombstone(
        &bundle_a,
        TombstoneRole::Operator,
        &untrusted_op,
        1,
        ReasonClass::Spam,
        None,
    )?;
    assert!(matches!(
        gallery1
            .write()
            .map_err(|e| e.to_string())?
            .apply_tombstone(bad_op),
        Err(TombstoneError::Unauthorized(_))
    ));

    let dup_key = SignedProgramTombstone {
        tombstone: format!(
            r#"{{"record":{},"role":"author","issuer":"{}","seq":1,"seq":2,"issued_at":1,"reason":"spam"}}"#,
            serde_json::to_string(&bundle_a.identity())?,
            hex_vk(&author)
        ),
        signature: "00".repeat(64),
    };
    assert!(dup_key.verify().is_err());

    let seq_zero = ProgramTombstone {
        record: bundle_a.identity(),
        role: TombstoneRole::Author,
        issuer: hex_vk(&author),
        seq: 0,
        issued_at: 1,
        reason: ReasonClass::Policy,
        note: None,
    };
    assert!(SignedProgramTombstone::sign(&seq_zero, &author).is_err());

    // Valid author tombstone at seq 2 for bundle_a.
    let author_tomb_seq2 = sign_tombstone(
        &bundle_a,
        TombstoneRole::Author,
        &author,
        2,
        ReasonClass::Malware,
        Some("critical fix"),
    )?;
    let mut tampered = author_tomb_seq2.clone();
    tampered.tombstone = tampered.tombstone.replace("critical fix", "tampered");
    assert!(matches!(
        tampered.verify(),
        Err(TombstoneError::Signature)
    ));

    // Apply via Iroh RPC on Node 1.
    assert!(apply_tombstone(&ep2, addr1.clone(), &author_tomb_seq2).await?);
    // Idempotent duplicate returns false.
    assert!(!apply_tombstone(&ep2, addr1.clone(), &author_tomb_seq2).await?);

    // Lower-seq stale replay is ignored.
    let author_tomb_seq1 = sign_tombstone(
        &bundle_a,
        TombstoneRole::Author,
        &author,
        1,
        ReasonClass::Spam,
        Some("older"),
    )?;
    assert!(!apply_tombstone(&ep2, addr1.clone(), &author_tomb_seq1).await?);

    // Conflicting equivocation at seq 2 is rejected.
    let equiv = sign_tombstone(
        &bundle_a,
        TombstoneRole::Author,
        &author,
        2,
        ReasonClass::Policy,
        Some("conflicting"),
    )?;
    assert!(matches!(
        gallery1
            .write()
            .map_err(|e| e.to_string())?
            .apply_tombstone(equiv),
        Err(TombstoneError::Equivocation { .. })
    ));

    // Trusted operator tombstone for bundle_b.
    let op_tomb_b = sign_tombstone(
        &bundle_b,
        TombstoneRole::Operator,
        &operator,
        1,
        ReasonClass::IllegalContent,
        Some("operator delist"),
    )?;
    assert!(
        gallery1
            .write()
            .map_err(|e| e.to_string())?
            .apply_tombstone(op_tomb_b.clone())?
    );

    // Node 1 hides both bundles from list, search, author_page, pending, fetch, publish, reinstate.
    {
        let mut g1 = gallery1.write().map_err(|e| e.to_string())?;
        assert!(g1.list(&ListQuery::default()).is_empty());
        assert!(
            g1.search(&SearchQuery {
                text: "alpha".to_owned(),
                ..Default::default()
            })?
            .is_empty()
        );
        assert!(g1.author_page(&hex_vk(&author))?.records.is_empty());
        assert!(g1.pending().is_empty());
        assert!(g1.fetch(&hash_a).is_none());
        assert!(matches!(
            g1.publish(&bytes_a),
            Err(RegistryError::Tombstoned(ref h)) if h == &hash_a
        ));
        assert!(matches!(
            g1.reinstate(&hash_a, 1_800_000_010, None),
            Err(AdmissionError::Tombstoned(ref h)) if h == &hash_a
        ));
    }

    // Fetch over Iroh returns code "tombstoned".
    let err = fetch_checked(&ep2, addr1.clone(), &hash_a, &TombstoneSet::default())
        .await
        .err()
        .ok_or("expected tombstoned error")?;
    assert!(matches!(
        err,
        RegistryNetError::Refused { ref code, .. } if code == "tombstoned"
    ));

    // Sync tombstones from Node 1 -> Node 2 over Iroh.
    let remote_tombs = tombstones(&ep2, addr1.clone()).await?;
    assert_eq!(remote_tombs.len(), 2);
    let mut remote_set = TombstoneSet::default();
    for t in remote_tombs {
        remote_set.apply(t, &trusted_ops)?;
    }
    let changed = gallery2
        .write()
        .map_err(|e| e.to_string())?
        .sync_tombstones(&remote_set)?;
    assert_eq!(changed, 2);
    assert!(gallery2.read().map_err(|e| e.to_string())?.list(&ListQuery::default()).is_empty());
    assert!(matches!(
        gallery2
            .read()
            .map_err(|e| e.to_string())?
            .tombstones()
            .check_install_allowed(&bundle_a),
        Err(TombstoneError::Tombstoned(_))
    ));
    let local_err = fetch_checked(
        &ep2,
        addr2.clone(),
        &hash_b,
        gallery2.read().map_err(|e| e.to_string())?.tombstones(),
    )
    .await
    .err()
    .ok_or("expected local tombstone refusal")?;
    assert!(matches!(
        local_err,
        RegistryNetError::Refused { ref code, .. } if code == "tombstoned"
    ));

    // Shut down routers & endpoints, drop galleries, and reopen from disk.
    router1.shutdown().await?;
    router2.shutdown().await?;
    drop(gallery1);
    drop(gallery2);

    let reopened1 = Gallery::open_dir(dir1.path(), AdmitAll)?;
    let reopened2 = Gallery::open_dir(dir2.path(), AdmitAll)?;
    assert!(reopened1.is_tombstoned(&hash_a));
    assert!(reopened1.is_tombstoned(&hash_b));
    assert!(reopened2.is_tombstoned(&hash_a));
    assert!(reopened2.is_tombstoned(&hash_b));
    assert_eq!(reopened1.tombstones(), reopened2.tombstones());

    // Tamper tombstones.jsonl on disk and verify Gallery::open_dir fails closed.
    let tombs_path = dir1.path().join(OPERATOR_DIR).join(TOMBSTONES_FILE);
    let content = std::fs::read_to_string(&tombs_path)?;
    std::fs::write(&tombs_path, content.replace("operator delist", "tampered-disk"))?;
    assert!(Gallery::open_dir(dir1.path(), AdmitAll).is_err());

    Ok(())
}

proptest! {
    #[test]
    fn tombstone_set_merge_is_commutative_associative_and_idempotent(
        seq_a in 1u64..10,
        seq_b in 1u64..10,
        seq_c in 1u64..10,
    ) {
        // Oracle: CRDT join-semilattice over (content_hash, issuer) with max seq.
        let author = key(21);
        let operator = key(22);
        let trusted = BTreeSet::from([hex_vk(&operator)]);
        let bundle = export(
            b"crdt-test".to_vec(),
            ProgramSpec {
                name: "crdt",
                version: 1,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Use deterministic issuer/reason per seq so identical seq values yield identical payloads.
        let mk = |role: TombstoneRole, signer: &SigningKey, seq: u64| {
            SignedProgramTombstone::sign(
                &ProgramTombstone {
                    record: bundle.identity(),
                    role,
                    issuer: hex_vk(signer),
                    seq,
                    issued_at: 1_800_000_000 + seq,
                    reason: ReasonClass::Policy,
                    note: Some(format!("seq-{seq}")),
                },
                signer,
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))
        };

        let mut a = TombstoneSet::default();
        let mut b = TombstoneSet::default();
        let mut c = TombstoneSet::default();
        a.apply(mk(TombstoneRole::Author, &author, seq_a)?, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        b.apply(mk(TombstoneRole::Author, &author, seq_b)?, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        b.apply(mk(TombstoneRole::Operator, &operator, seq_c)?, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        c.apply(mk(TombstoneRole::Operator, &operator, seq_a)?, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Idempotence: a ⊔ a == a
        let mut aa = a.clone();
        aa.merge(&a, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&aa, &a);

        // Commutativity: a ⊔ b == b ⊔ a
        let mut ab = a.clone();
        ab.merge(&b, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut ba = b.clone();
        ba.merge(&a, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&ab, &ba);

        // Associativity: (a ⊔ b) ⊔ c == a ⊔ (b ⊔ c)
        let mut abc_left = ab;
        abc_left.merge(&c, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut bc = b;
        bc.merge(&c, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut abc_right = a;
        abc_right.merge(&bc, &trusted).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&abc_left, &abc_right);
    }
}
