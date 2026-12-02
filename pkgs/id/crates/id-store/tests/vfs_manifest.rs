//! The `atlas.vfs-manifest/v1` sidecar manifest (#18488, second
//! slice; design H2 #14178 §4 and §5 step 2).
//!
//! Oracle: **example + adversarial**. Expected keys, epoch texts and
//! layout paths are written out by hand from the design. Manifests
//! are signed, read back and chained; every tamper the design names
//! for this layer (a forged signature, a swapped `previous`, a
//! reordered or dropped record, non-canonical bytes) is rejected.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use serde_json::Value as Json;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::vfs_location;

use id_store::location_index::{
    LocationTombstoneV1, ScopeCursor, TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind,
};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, encode_view};
use id_store::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestBody, ManifestCursor, ManifestError, ManifestRecord,
    PreviousManifest, RecordKind, path_segment, verify_chain,
};
use id_store::vfs_rows::ProjectionSummary;

const NAMESPACE: &str = "atlas";
const TENANT: &str = "tenant:atlas-home";
const SIGNER: &str = "atlas-ingest";

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn other_key() -> SigningKey {
    SigningKey::from_bytes(&[9u8; 32])
}

fn content(seed: &str) -> ContentId {
    ContentId::of_bytes(HashProfile::RawBlake3_256, seed.as_bytes()).unwrap()
}

fn id_text(seed: &str) -> String {
    content(seed).to_string()
}

fn record(seed: &str, kind: RecordKind, order: EpochKey) -> ManifestRecord {
    ManifestRecord {
        id: id_text(seed),
        key: format!(
            "vfs-records/atlas/tenant%3Aatlas-home/{}/{seed}.cbor",
            kind.token()
        ),
        kind,
        order,
    }
}

fn cursor(generation: u64, head: &str, tombstone: Option<(u64, u64)>) -> ManifestCursor {
    ManifestCursor {
        head_generation: generation,
        head_snapshot_id: id_text(head),
        last_tombstone_basis: tombstone.map(|(basis, _)| basis),
        last_tombstone_sequence: tombstone.map(|(_, sequence)| sequence),
    }
}

fn projection(rows: usize) -> ProjectionSummary {
    ProjectionSummary {
        rows,
        digest: format!("sha256:{}", "ab".repeat(32)),
    }
}

/// M0 of the design's §6 walk: genesis, S0 only.
fn m0() -> ManifestBody {
    ManifestBody {
        cursor: cursor(0, "s0", None),
        epoch: EpochKey::snapshot(0),
        namespace: NAMESPACE.to_owned(),
        tenant_scope: TENANT.to_owned(),
        offline: None,
        previous: None,
        projection: projection(6),
        records: vec![record("s0", RecordKind::Snapshot, EpochKey::snapshot(0))],
    }
}

/// M1 of the §6 walk: S1, S2, T0, T1, T2 after M0.
fn m1(previous_id: &str) -> ManifestBody {
    ManifestBody {
        cursor: cursor(2, "s2", Some((2, 2))),
        epoch: EpochKey::tombstone(2, 2),
        namespace: NAMESPACE.to_owned(),
        tenant_scope: TENANT.to_owned(),
        offline: None,
        previous: Some(PreviousManifest {
            epoch: EpochKey::snapshot(0),
            manifest_id: previous_id.to_owned(),
        }),
        projection: projection(7),
        records: vec![
            record("s1", RecordKind::Snapshot, EpochKey::snapshot(1)),
            record("s2", RecordKind::Snapshot, EpochKey::snapshot(2)),
            record("t0", RecordKind::Tombstone, EpochKey::tombstone(2, 0)),
            record("t1", RecordKind::Tombstone, EpochKey::tombstone(2, 1)),
            record("t2", RecordKind::Tombstone, EpochKey::tombstone(2, 2)),
        ],
    }
}

fn signed(body: &ManifestBody) -> (Vec<u8>, Manifest) {
    let bytes = body.sign(SIGNER, &key());
    let manifest = Manifest::read(&bytes).unwrap();
    (bytes, manifest)
}

#[test]
fn epoch_keys_are_padded_and_sort_in_fold_order() {
    assert_eq!(
        EpochKey::tombstone(2, 2).to_text(),
        "00000000000000000002.1.00000000000000000002"
    );
    assert_eq!(
        EpochKey::snapshot(0).to_text(),
        "00000000000000000000.0.00000000000000000000"
    );
    let keys = [
        EpochKey::snapshot(0),
        EpochKey::snapshot(1),
        EpochKey::tombstone(1, 0),
        EpochKey::tombstone(1, 9),
        EpochKey::tombstone(1, 10),
        EpochKey::snapshot(2),
        EpochKey::snapshot(10),
        EpochKey::tombstone(u64::MAX, u64::MAX),
    ];
    for pair in keys.windows(2) {
        assert!(pair[0] < pair[1]);
        assert!(pair[0].to_text() < pair[1].to_text());
    }
    for key in keys {
        assert_eq!(EpochKey::parse(&key.to_text()).unwrap(), key);
    }
    for bad in [
        "2.1.2",
        "00000000000000000002.2.00000000000000000002",
        "00000000000000000002.0.00000000000000000001",
        "00000000000000000002.1.0000000000000000000x",
        "00000000000000000002.1.00000000000000000002.0",
        "+0000000000000000002.1.00000000000000000002",
        "99999999999999999999.1.00000000000000000002",
    ] {
        assert!(EpochKey::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn layout_percent_encodes_labels() {
    assert_eq!(path_segment("tenant:atlas-home"), "tenant%3Aatlas-home");
    assert_eq!(path_segment("a/b c~._-Z9"), "a%2Fb%20c~._-Z9");
    assert_eq!(path_segment("é%"), "%C3%A9%25");

    let layout = Layout::new(NAMESPACE, TENANT);
    assert_eq!(
        layout.manifest_key(EpochKey::tombstone(2, 2)),
        "vfs-snapshots/atlas/tenant%3Aatlas-home/00000000000000000002.1.00000000000000000002/manifest.json"
    );
    assert_eq!(
        layout.manifests_prefix(),
        "vfs-snapshots/atlas/tenant%3Aatlas-home/"
    );
}

#[test]
fn signed_manifests_read_back_and_chain() {
    let (bytes0, manifest0) = signed(&m0());
    assert_eq!(manifest0.body, m0());
    assert_eq!(manifest0.signer, SIGNER);
    assert_eq!(manifest0.key, key().verifying_key().to_bytes());
    let value: Json = serde_json::from_slice(&bytes0).unwrap();
    assert_eq!(manifest0.id, vfs_location::artifact_id(&value));
    assert_eq!(value["previous"], Json::Null);
    assert_eq!(value["offline"], Json::Null);
    assert_eq!(value["format"], "atlas.vfs-manifest/v1");
    assert_eq!(value["cursor"]["last_tombstone_basis"], Json::Null);
    assert_eq!(value["records"][0]["order"], serde_json::json!([0, 0, 0]));

    let (_, manifest1) = signed(&m1(&manifest0.id));
    assert_eq!(manifest1.body.records.len(), 5);
    verify_chain(&[manifest0.clone(), manifest1.clone()]).unwrap();

    // A swapped previous: right epoch, wrong id.
    let (_, forked) = signed(&m1(&format!("sha256:{}", "00".repeat(32))));
    assert!(matches!(
        verify_chain(&[manifest0.clone(), forked]),
        Err(ManifestError::Chain { position: 1, .. })
    ));
    // Out of order, or a later manifest alone.
    assert!(verify_chain(&[manifest1.clone(), manifest0.clone()]).is_err());
    assert!(verify_chain(&[manifest1]).is_err());
    assert!(verify_chain(&[]).is_err());

    // A manifest from another scope cannot extend this chain.
    let mut elsewhere = m1(&manifest0.id);
    elsewhere.tenant_scope = "tenant:other".to_owned();
    let (_, elsewhere) = signed(&elsewhere);
    assert!(verify_chain(&[manifest0, elsewhere]).is_err());
}

#[test]
fn tampered_bytes_are_rejected() {
    let (bytes, manifest) = signed(&m0());

    // Re-signed by another key, then the key swapped back.
    let forged = m0().sign(SIGNER, &other_key());
    let mut value: Json = serde_json::from_slice(&forged).unwrap();
    value["signature"]["key"] = Json::from(hex::encode(key().verifying_key().to_bytes()));
    let forged = vfs_location::canonical_json(&value).into_bytes();
    assert_eq!(Manifest::read(&forged), Err(ManifestError::BadSignature));

    // A body change under the original signature.
    let mut value: Json = serde_json::from_slice(&bytes).unwrap();
    value["projection"]["rows"] = Json::from(7);
    let changed = vfs_location::canonical_json(&value).into_bytes();
    assert_eq!(Manifest::read(&changed), Err(ManifestError::BadSignature));

    // Not canonical: a space, or keys out of order.
    let mut spaced = bytes.clone();
    spaced.push(b' ');
    assert_eq!(Manifest::read(&spaced), Err(ManifestError::NotCanonical));
    let pretty =
        serde_json::to_vec_pretty(&serde_json::from_slice::<Json>(&bytes).unwrap()).unwrap();
    assert_eq!(Manifest::read(&pretty), Err(ManifestError::NotCanonical));
    assert_eq!(Manifest::read(b"{"), Err(ManifestError::NotJson));

    // An extra field.
    let mut value: Json = serde_json::from_slice(&bytes).unwrap();
    value["extra"] = Json::from(1);
    let extra = vfs_location::canonical_json(&value).into_bytes();
    assert!(matches!(
        Manifest::read(&extra),
        Err(ManifestError::Field {
            field: "manifest",
            ..
        })
    ));

    // Uppercase hex in the signature.
    let mut value: Json = serde_json::from_slice(&bytes).unwrap();
    let upper = value["signature"]["value"].as_str().unwrap().to_uppercase();
    value["signature"]["value"] = Json::from(upper);
    let upper = vfs_location::canonical_json(&value).into_bytes();
    assert!(matches!(
        Manifest::read(&upper),
        Err(ManifestError::Field { .. })
    ));

    assert!(manifest.id.starts_with("sha256:"));
}

#[test]
fn bodies_out_of_fold_order_are_refused() {
    let check = |body: ManifestBody| Manifest::read(&body.sign(SIGNER, &key()));
    let previous_id = format!("sha256:{}", "cd".repeat(32));

    // Reordered records.
    let mut body = m1(&previous_id);
    body.records.swap(2, 3);
    assert!(matches!(check(body), Err(ManifestError::Order(_))));

    // A dropped last record: the epoch no longer matches.
    let mut body = m1(&previous_id);
    body.records.pop();
    assert!(matches!(check(body), Err(ManifestError::Order(_))));

    // The cursor is not at the epoch.
    let mut body = m1(&previous_id);
    body.cursor.last_tombstone_sequence = Some(1);
    assert!(matches!(check(body), Err(ManifestError::Order(_))));

    // The first record does not fold after previous.epoch.
    let mut body = m1(&previous_id);
    body.records
        .insert(0, record("s0", RecordKind::Snapshot, EpochKey::snapshot(0)));
    assert!(matches!(check(body), Err(ManifestError::Order(_))));

    // No records at all.
    let mut body = m0();
    body.records.clear();
    assert!(matches!(check(body), Err(ManifestError::Order(_))));

    // A record whose rank does not match its kind.
    let mut body = m0();
    body.records[0].kind = RecordKind::Tombstone;
    assert!(matches!(check(body), Err(ManifestError::Field { .. })));
}

#[test]
fn records_and_cursor_come_from_real_signed_records() {
    let layout = Layout::new(NAMESPACE, TENANT);
    let payload = encode_view(&BTreeMap::<String, Value>::new()).unwrap();
    let body = SidecarBodyV1::for_payload(
        content("subject"),
        NAMESPACE.to_owned(),
        TENANT.to_owned(),
        0,
        None,
        1_700_000_000_000,
        "id.sidecar/v1".to_owned(),
        SIGNER.to_owned(),
        key().verifying_key().to_bytes(),
        HashProfile::RawBlake3_256,
        &payload,
    )
    .unwrap();
    let envelope = SidecarEnvelopeV1::sign(body, payload, &key()).unwrap();
    let snapshot = ManifestRecord::for_snapshot(&layout, &envelope).unwrap();
    let snapshot_id = envelope.snapshot_id().unwrap();
    assert_eq!(snapshot.id, snapshot_id.content_id().to_string());
    assert_eq!(snapshot.order, EpochKey::snapshot(0));
    assert_eq!(
        snapshot.key,
        format!(
            "vfs-records/atlas/tenant%3Aatlas-home/snapshots/{}.cbor",
            hex::encode(snapshot_id.content_id().digest())
        )
    );

    let tombstone = LocationTombstoneV1::sign(
        TombstoneBodyV1 {
            basis_generation: 0,
            content_id: content("geordi"),
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind: TombstoneKind::Delete,
            locator: TypedLocator::parse_tagged("laptop/atlas-01/home/user/a.png").unwrap(),
            namespace_id: NAMESPACE.to_owned(),
            observed_at: 5_000,
            sequence: 3,
            signer_id: SIGNER.to_owned(),
            key: key().verifying_key().to_bytes(),
            suite: "ed25519".to_owned(),
            tenant_scope: TENANT.to_owned(),
        },
        &key(),
    )
    .unwrap();
    let entry = ManifestRecord::for_tombstone(&layout, &tombstone).unwrap();
    assert_eq!(entry.kind, RecordKind::Tombstone);
    assert_eq!(entry.order, EpochKey::tombstone(0, 3));
    assert!(entry.key.contains("/tombstones/"));

    let scope_cursor = ScopeCursor {
        head_generation: Some(0),
        head_snapshot_id: Some(snapshot_id),
        last_tombstone_basis: Some(0),
        last_tombstone_sequence: Some(3),
    };
    let manifest_cursor = ManifestCursor::from_cursor(&scope_cursor).unwrap();
    assert_eq!(manifest_cursor.epoch(), EpochKey::tombstone(0, 3));
    assert_eq!(manifest_cursor.head_snapshot_id, snapshot.id);
    let empty = ScopeCursor {
        head_generation: None,
        head_snapshot_id: None,
        last_tombstone_basis: None,
        last_tombstone_sequence: None,
    };
    assert_eq!(ManifestCursor::from_cursor(&empty), None);

    let sealed = ManifestBody {
        cursor: manifest_cursor,
        epoch: EpochKey::tombstone(0, 3),
        namespace: NAMESPACE.to_owned(),
        tenant_scope: TENANT.to_owned(),
        offline: None,
        previous: None,
        projection: projection(0),
        records: vec![snapshot, entry],
    };
    let manifest = Manifest::read(&sealed.sign(SIGNER, &key())).unwrap();
    assert_eq!(manifest.body, sealed);
}
