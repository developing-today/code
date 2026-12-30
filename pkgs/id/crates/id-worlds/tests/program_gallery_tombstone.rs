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
    MAX_TOMBSTONES_PAGE, REGISTRY_ALPN, RegistryNetError, RegistryProtocol, apply_tombstone,
    fetch_checked, list, publish, tombstones, tombstones_page,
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
    assert!(
        addr1
            .addrs
            .iter()
            .any(|a| matches!(a, TransportAddr::Ip(_)))
    );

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
    assert!(matches!(tampered.verify(), Err(TombstoneError::Signature)));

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
    assert!(
        gallery2
            .read()
            .map_err(|e| e.to_string())?
            .list(&ListQuery::default())
            .is_empty()
    );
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
    assert!(reopened1.is_identity_tombstoned(&bundle_a.identity()));
    assert!(reopened1.is_identity_tombstoned(&bundle_b.identity()));
    assert!(reopened2.is_identity_tombstoned(&bundle_a.identity()));
    assert!(reopened2.is_identity_tombstoned(&bundle_b.identity()));
    assert_eq!(reopened1.tombstones(), reopened2.tombstones());

    // Tamper tombstones.jsonl on disk and verify Gallery::open_dir fails closed.
    let tombs_path = dir1.path().join(OPERATOR_DIR).join(TOMBSTONES_FILE);
    let content = std::fs::read_to_string(&tombs_path)?;
    std::fs::write(
        &tombs_path,
        content.replace("operator delist", "tampered-disk"),
    )?;
    assert!(Gallery::open_dir(dir1.path(), AdmitAll).is_err());

    Ok(())
}

#[tokio::test]
async fn cross_author_tombstone_hijack_and_readonly_apply_are_blocked() -> Result<(), Box<dyn Error>>
{
    // Oracle (P0 cross-author hijack + P1 read-only DoS + P2 remove/refuse + duplicate-key Iroh gate):
    // 1. Mallory's Author tombstone sharing Bob's content_hash (even with a
    //    vanity key sorting before Bob's) must NOT block Bob's bundle on
    //    check_install_allowed, publish, list, search, fetch, or tombstone_for_hash.
    // 2. Direct Gallery::apply_tombstone rejects Author tombstone identity mismatch
    //    with TombstoneError::IdentityMismatch, whereas Gallery::sync_tombstones
    //    skips conflicting forked Author tombstones so co-bundled trusted Operator
    //    malware tombstones still replicate.
    // 3. Read-only RegistryProtocol (!accept_publish) rejects unheld Author
    //    tombstones, rejects mismatched held Author tombstones, accepts matching
    //    held Author tombstones, and accepts trusted Operator tombstones.
    // 4. Raw duplicate-key JSON RegistryRequest is rejected by serve_stream.
    // 5. remove() / refuse() on an already-tombstoned bundle fail without
    //    appending redundant transparency.jsonl entries.
    let bob = key(41);
    // Find a vanity Mallory signing key whose hex pubkey sorts before Bob's.
    let bob_hex = hex_vk(&bob);
    let mallory = (1u8..=255)
        .map(key)
        .find(|sk| hex_vk(sk) < bob_hex)
        .ok_or("expected vanity key < bob")?;
    let operator = key(42);
    let trusted_ops = BTreeSet::from([hex_vk(&operator)]);

    let bob_bundle = make_bundle("bob-app", 1, b"shared-wasm-payload", &bob)?;
    let mallory_fork = id_worlds::program_bundle::fork(
        &bob_bundle,
        bob_bundle.payload().to_vec(),
        ProgramSpec {
            name: "mallory-fork",
            version: 1,
            licence: Some("MIT"),
            description: Some("fork"),
            categories: &["game"],
            http_fetch_sources: &[],
            level: None,
        },
        &mallory,
    )?;
    assert_eq!(
        bob_bundle.manifest().content_hash,
        mallory_fork.manifest().content_hash
    );
    let hash = bob_bundle.manifest().content_hash.clone();

    let mallory_tomb = sign_tombstone(
        &mallory_fork,
        TombstoneRole::Author,
        &mallory,
        1,
        ReasonClass::Spam,
        Some("hijack"),
    )?;
    let bob_tomb = sign_tombstone(
        &bob_bundle,
        TombstoneRole::Author,
        &bob,
        1,
        ReasonClass::Malware,
        Some("real author"),
    )?;

    // Part 1: TombstoneSet containing Mallory's tombstone does not block Bob's bundle.
    let mut set_with_mallory = TombstoneSet::default();
    set_with_mallory.apply(mallory_tomb.clone(), &trusted_ops)?;
    set_with_mallory.check_install_allowed(&bob_bundle)?;
    assert!(!set_with_mallory.is_identity_tombstoned(&bob_bundle.identity()));
    assert!(set_with_mallory.operator_tombstone_for(&hash).is_none());

    // Gallery holding Mallory's tombstone still publishes, lists, searches, and fetches Bob's bundle.
    let dir_pub = tempfile::tempdir()?;
    let mut g_pub = open_gallery_with_trusted_ops(dir_pub.path(), trusted_ops.clone())?;
    g_pub.sync_tombstones(&set_with_mallory)?;
    g_pub.publish(&bob_bundle.to_bytes())?;
    assert_eq!(g_pub.list(&ListQuery::default()).len(), 1);
    assert_eq!(
        g_pub
            .search(&SearchQuery {
                text: "bob-app".to_owned(),
                ..Default::default()
            })?
            .len(),
        1
    );
    assert!(g_pub.fetch(&hash).is_some());
    assert!(g_pub.tombstone_for_hash(&hash).is_none());

    // Part 2: Direct apply_tombstone rejects Mallory's tombstone with IdentityMismatch;
    // sync_tombstones skips the conflicting forked Author tombstone while still applying
    // co-bundled trusted Operator malware tombstones (and still fails atomically on
    // invalid/untrusted/equivocating entries).
    let dir_ro = tempfile::tempdir()?;
    let mut g_ro = open_gallery_with_trusted_ops(dir_ro.path(), trusted_ops.clone())?;
    g_ro.publish(&bob_bundle.to_bytes())?;
    let malware = make_bundle("malware-app", 1, b"bad-wasm-payload", &mallory)?;
    let malware_hash = malware.manifest().content_hash.clone();
    g_ro.publish(&malware.to_bytes())?;
    let malware_op_tomb = sign_tombstone(
        &malware,
        TombstoneRole::Operator,
        &operator,
        1,
        ReasonClass::Malware,
        Some("urgent malware takedown"),
    )?;
    assert!(matches!(
        g_ro.apply_tombstone(mallory_tomb.clone()),
        Err(TombstoneError::IdentityMismatch { ref content_hash }) if content_hash == &hash
    ));
    assert_eq!(g_ro.sync_tombstones(&set_with_mallory)?, 0);
    assert!(g_ro.lists(&hash));

    let mut poisoned_with_malware = set_with_mallory.clone();
    poisoned_with_malware.apply(malware_op_tomb.clone(), &trusted_ops)?;
    assert_eq!(g_ro.sync_tombstones(&poisoned_with_malware)?, 1);
    assert!(
        g_ro.lists(&hash),
        "conflicting fork tombstone must not hide Bob"
    );
    assert!(
        !g_ro.lists(&malware_hash),
        "co-bundled trusted Operator malware tombstone must still apply"
    );

    // Atomic failure check: untrusted operator tombstone aborts sync without partial state.
    let unrelated = make_bundle("unrelated-app", 1, b"unrelated-wasm", &bob)?;
    let unrelated_hash = unrelated.manifest().content_hash.clone();
    let unrelated_tomb = sign_tombstone(
        &unrelated,
        TombstoneRole::Author,
        &bob,
        1,
        ReasonClass::Policy,
        None,
    )?;
    let untrusted_op = key(43);
    let untrusted_op_tomb = sign_tombstone(
        &unrelated,
        TombstoneRole::Operator,
        &untrusted_op,
        1,
        ReasonClass::Spam,
        None,
    )?;
    let mut bad_sync = TombstoneSet::default();
    bad_sync.apply(unrelated_tomb, &trusted_ops)?;
    bad_sync.apply(untrusted_op_tomb, &BTreeSet::from([hex_vk(&untrusted_op)]))?;
    assert!(matches!(
        g_ro.sync_tombstones(&bad_sync),
        Err(TombstoneError::Unauthorized(_))
    ));
    assert!(!g_ro.is_identity_tombstoned(&unrelated.identity()));
    assert!(g_ro.tombstone_for_hash(&unrelated_hash).is_none());
    assert!(g_ro.lists(&hash));

    // Part 3: Read-only Iroh RegistryProtocol (!accept_publish).
    let ro_shared = Arc::new(RwLock::new(g_ro));
    let ep_srv = test_endpoint().await?;
    let ep_cli = test_endpoint().await?;
    let router = Router::builder(ep_srv.clone())
        .accept(REGISTRY_ALPN, RegistryProtocol::new(ro_shared.clone()))
        .spawn();
    let srv_addr = ep_srv.addr();

    // Unheld Author tombstone rejected on read-only node.
    let unheld = make_bundle("never-published", 1, b"never-published-bytes", &mallory)?;
    let unheld_tomb = sign_tombstone(
        &unheld,
        TombstoneRole::Author,
        &mallory,
        1,
        ReasonClass::Policy,
        None,
    )?;
    let err = apply_tombstone(&ep_cli, srv_addr.clone(), &unheld_tomb)
        .await
        .err()
        .ok_or("expected unheld author rejection")?;
    assert!(matches!(
        err,
        RegistryNetError::Refused { ref code, .. } if code == "tombstone_unauthorized"
    ));

    // Mismatched held Author tombstone rejected on read-only node.
    let err = apply_tombstone(&ep_cli, srv_addr.clone(), &mallory_tomb)
        .await
        .err()
        .ok_or("expected mismatch rejection")?;
    assert!(matches!(
        err,
        RegistryNetError::Refused { ref code, .. } if code == "tombstone_identity_mismatch"
    ));

    // Trusted Operator tombstone accepted even for an unheld hash on read-only node.
    let unheld_op_tomb = sign_tombstone(
        &unheld,
        TombstoneRole::Operator,
        &operator,
        1,
        ReasonClass::IllegalContent,
        Some("preemptive"),
    )?;
    assert!(apply_tombstone(&ep_cli, srv_addr.clone(), &unheld_op_tomb).await?);

    // Matching held Author tombstone accepted on read-only node.
    assert!(apply_tombstone(&ep_cli, srv_addr.clone(), &bob_tomb).await?);

    // Pagination helper returns entries within MAX_TOMBSTONES_PAGE.
    let (page0, total) = tombstones_page(&ep_cli, srv_addr.clone(), 0, 1).await?;
    assert_eq!(page0.len(), 1);
    assert_eq!(total, Some(3));
    assert!(MAX_TOMBSTONES_PAGE >= 1);
    let all = tombstones(&ep_cli, srv_addr.clone()).await?;
    assert_eq!(all.len(), 3);

    // Part 4: Duplicate-key JSON RegistryRequest rejected at Iroh gate.
    let conn = ep_cli.connect(srv_addr, REGISTRY_ALPN).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    let dup_req = br#"{"op":"tombstones","limit":1,"limit":2}"#;
    id_worlds::frames::write_frame(&mut send, dup_req).await?;
    send.finish()?;
    let frame = id_worlds::frames::read_frame(&mut recv).await;
    assert!(
        !matches!(frame, Ok(Some(_))),
        "duplicate-key RegistryRequest must be rejected without a response frame: {frame:?}"
    );

    router.shutdown().await?;

    // Part 5: remove() / refuse() on tombstoned bundle must not append transparency.jsonl.
    {
        let mut g = ro_shared.write().map_err(|e| e.to_string())?;
        assert!(matches!(
            g.remove(&hash, ReasonClass::Malware, 10, None),
            Err(AdmissionError::Tombstoned(ref h)) if h == &hash
        ));
        assert!(matches!(
            g.refuse(&hash, ReasonClass::Spam, 11, None),
            Err(AdmissionError::Tombstoned(ref h)) if h == &hash
        ));
        assert!(g.admission().list().is_empty());
    }
    let transparency_path = dir_ro.path().join(OPERATOR_DIR).join("transparency.jsonl");
    assert!(!transparency_path.exists());

    Ok(())
}

#[test]
fn seq_bump_appends_key_revocation_guard_and_newline_recovery() -> Result<(), Box<dyn Error>> {
    // Oracle:
    // 1. Gallery::apply_tombstone appends seq bumps via O(1) append_one instead
    //    of rewriting the entire file until the compaction threshold (2x / min 128).
    // 2. Gallery::set_admission_config refuses revoking a key backing an active
    //    Operator tombstone without mutating memory or admission.json, while
    //    removing an unused operator key succeeds.
    // 3. Reopening a valid tombstones.jsonl lacking a trailing '\n' and applying
    //    another tombstone keeps records newline-separated and reloadable.
    let author = key(51);
    let op1 = key(52);
    let op2 = key(53);
    let op1_hex = hex_vk(&op1);
    let op2_hex = hex_vk(&op2);
    let b1 = make_bundle("seq-app", 1, b"seq-wasm-payload", &author)?;
    let b2 = make_bundle("nl-app", 1, b"nl-wasm-payload", &author)?;
    let b3 = make_bundle("op-app", 1, b"op-wasm-payload", &author)?;

    // Part 1: seq bumps append lines without full rewrite.
    let dir = tempfile::tempdir()?;
    let mut g = open_gallery_with_trusted_ops(
        dir.path(),
        BTreeSet::from([op1_hex.clone(), op2_hex.clone()]),
    )?;
    let t_s1 = sign_tombstone(
        &b1,
        TombstoneRole::Author,
        &author,
        1,
        ReasonClass::Policy,
        Some("s1"),
    )?;
    let t_s2 = sign_tombstone(
        &b1,
        TombstoneRole::Author,
        &author,
        2,
        ReasonClass::Policy,
        Some("s2"),
    )?;
    let t_s3 = sign_tombstone(
        &b1,
        TombstoneRole::Author,
        &author,
        3,
        ReasonClass::Policy,
        Some("s3"),
    )?;
    let tombs_path = dir.path().join(OPERATOR_DIR).join(TOMBSTONES_FILE);
    assert!(g.apply_tombstone(t_s1)?);
    let line1 = std::fs::read_to_string(&tombs_path)?;
    assert_eq!(line1.lines().count(), 1);
    assert!(g.apply_tombstone(t_s2)?);
    let after_s2 = std::fs::read_to_string(&tombs_path)?;
    assert_eq!(after_s2.lines().count(), 2);
    assert!(
        after_s2.starts_with(&line1),
        "seq bump must append rather than rewrite"
    );
    assert!(g.apply_tombstone(t_s3.clone())?);
    let after_s3 = std::fs::read_to_string(&tombs_path)?;
    assert_eq!(after_s3.lines().count(), 3);
    assert!(
        after_s3.starts_with(&after_s2),
        "seq bump must append rather than rewrite"
    );
    let reopened = Gallery::open_dir(dir.path(), AdmitAll)?;
    assert_eq!(reopened.tombstone_for_identity(&b1.identity()), Some(&t_s3));

    // Part 2: operator key revocation guard.
    let op_tomb = sign_tombstone(
        &b3,
        TombstoneRole::Operator,
        &op1,
        1,
        ReasonClass::Malware,
        Some("active"),
    )?;
    assert!(g.apply_tombstone(op_tomb.clone())?);
    let revoke_active = AdmissionConfig {
        trusted_tombstone_keys: BTreeSet::from([op2_hex.clone()]),
        ..g.admission().config().clone()
    };
    assert!(matches!(
        g.set_admission_config(revoke_active),
        Err(AdmissionError::Data(ref msg)) if msg.contains(&op1_hex)
    ));
    assert!(g.trusted_tombstone_keys().contains(&op1_hex));
    assert!(Gallery::open_dir(dir.path(), AdmitAll)?.is_identity_tombstoned(&b3.identity()));

    // Removing unused op2 succeeds and persists cleanly.
    let drop_unused = AdmissionConfig {
        trusted_tombstone_keys: BTreeSet::from([op1_hex.clone()]),
        ..g.admission().config().clone()
    };
    g.set_admission_config(drop_unused)?;
    let reopened_after_drop = Gallery::open_dir(dir.path(), AdmitAll)?;
    assert_eq!(
        reopened_after_drop.trusted_tombstone_keys(),
        &BTreeSet::from([op1_hex])
    );
    assert_eq!(
        reopened_after_drop.tombstone_for_identity(&b3.identity()),
        Some(&op_tomb)
    );

    // Part 3: trailing-newline recovery via Gallery::open_dir -> apply_tombstone -> Gallery::open_dir.
    let dir_nl = tempfile::tempdir()?;
    let op_dir = dir_nl.path().join(OPERATOR_DIR);
    std::fs::create_dir_all(&op_dir)?;
    let t_nl1 = sign_tombstone(
        &b1,
        TombstoneRole::Author,
        &author,
        1,
        ReasonClass::Spam,
        None,
    )?;
    let t_nl2 = sign_tombstone(
        &b2,
        TombstoneRole::Author,
        &author,
        1,
        ReasonClass::Policy,
        None,
    )?;
    let nl_path = op_dir.join(TOMBSTONES_FILE);
    std::fs::write(&nl_path, serde_json::to_vec(&t_nl1)?)?;
    let mut g_nl = Gallery::open_dir(dir_nl.path(), AdmitAll)?;
    assert!(g_nl.apply_tombstone(t_nl2)?);
    let raw_nl = std::fs::read_to_string(&nl_path)?;
    assert!(
        !raw_nl.contains("}{"),
        "must not concatenate JSON objects: {raw_nl}"
    );
    assert_eq!(raw_nl.lines().count(), 2);
    let reopened_nl = Gallery::open_dir(dir_nl.path(), AdmitAll)?;
    assert_eq!(reopened_nl.tombstones().len(), 2);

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
