//! Signed VFS records for the harvester tests: the H1 vector records
//! as assertions, a small pool for random streams, and a producer that
//! issues snapshots and tombstones in fold order.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use serde_json::Value as Json;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::vfs_location;

use id_store::location_index::{
    LocationTombstoneV1, TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind,
};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, SnapshotId, encode_view};
use id_store::vfs_projector::FoldRecord;

pub const VECTORS: &str = include_str!("../../../../test-vectors/vfs-location-v1.json");
pub const PROFILE: HashProfile = HashProfile::RawBlake3_256;
pub const NAMESPACE: &str = "atlas";
pub const TENANT: &str = "tenant:atlas-home";
pub const SIGNER: &str = "atlas-ingest";

pub fn key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

pub fn other_key() -> SigningKey {
    SigningKey::from_bytes(&[9u8; 32])
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

/// `content/<profile>.<hex>` back to a content id.
pub fn parse_content(id: &str) -> ContentId {
    let (profile, digest) = id
        .strip_prefix("content/")
        .unwrap()
        .split_once('.')
        .unwrap();
    let digest: [u8; 32] = hex::decode(digest).unwrap().try_into().unwrap();
    ContentId::new(HashProfile::from_token(profile).unwrap(), digest)
}

/// One location assertion with the H1 object (if any) that carries
/// its presentation.
#[derive(Debug, Clone)]
pub struct Located {
    pub content: ContentId,
    pub locator: String,
    pub class: String,
    pub observed_at: u64,
    pub object: Option<Json>,
}

impl Located {
    pub fn assertion(&self) -> Value {
        let mut entries: Vec<(&str, Value)> = vec![
            ("access_class", text(&self.class)),
            (
                "content_id",
                Value::Map(vec![
                    (text("digest"), Value::Bytes(self.content.digest().to_vec())),
                    (text("profile"), text(self.content.profile().token())),
                ]),
            ),
            ("locator", text(&self.locator)),
            ("namespace", text(NAMESPACE)),
            ("observed_at", Value::UInt(self.observed_at)),
            ("signer", text(SIGNER)),
            ("tenant_scope", text(TENANT)),
        ];
        entries.sort_by(|x, y| x.0.len().cmp(&y.0.len()).then_with(|| x.0.cmp(y.0)));
        Value::Map(entries.into_iter().map(|(k, v)| (text(k), v)).collect())
    }

    /// The identity the rows carry: content id and tagged locator.
    pub fn identity(&self) -> (String, String) {
        (
            self.content.to_string(),
            TypedLocator::parse_tagged(&self.locator)
                .unwrap()
                .to_tagged_string(),
        )
    }
}

/// The H1 vector record `name` as an assertion carrying its object.
pub fn vector(name: &str) -> Located {
    let vectors: Json = serde_json::from_str(VECTORS).unwrap();
    let object = vectors["records"][name]["object"].clone();
    let fields = &object["fields"];
    Located {
        content: parse_content(fields["content_id"].as_str().unwrap()),
        locator: fields["locator"].as_str().unwrap().to_owned(),
        class: fields["access_class"].as_str().unwrap().to_owned(),
        observed_at: fields["observed_at"].as_u64().unwrap(),
        object: Some(object),
    }
}

/// The vector records by name.
pub fn vectors(names: &[&str]) -> Vec<Located> {
    names.iter().copied().map(vector).collect()
}

pub const GENESIS: [&str; 6] = [
    "laptop-photos",
    "r2-upload",
    "drive-shared",
    "laptop-incoming",
    "tar-member",
    "laptop-other",
];

pub const CLASSES: [&str; 3] = ["public", "scope", "stored_unverified"];

/// Slot `slot` of a pool of ten locations over five locators and two
/// contents.
pub fn pool(slot: usize) -> (ContentId, String) {
    let locators = [
        "laptop/atlas-01/home/user/photos/geordi.png",
        "laptop/atlas-02/home/user/incoming/geordi.png",
        "r2/atlas/corpus/blobs/geordi",
        "r2/atlas/extracts/2026-11.tar",
        "drive/atlas/1A2bFixture/https://drive.google.com/file/d/1A2bFixture/view",
    ];
    let content = ContentId::of_bytes(
        PROFILE,
        if slot.is_multiple_of(2) {
            b"even"
        } else {
            b"odd"
        },
    )
    .unwrap();
    (content, locators[slot % locators.len()].to_owned())
}

/// A pool location asserted with a class and time, with or without
/// its object.
pub fn located(slot: usize, class: usize, observed_at: u64, with_object: bool) -> Located {
    let (content, locator) = pool(slot);
    let class = CLASSES[class % CLASSES.len()].to_owned();
    let object = with_object.then(|| {
        serde_json::json!({
            "schema_version": 1,
            "fields": {
                "access_class": class,
                "content_id": content.to_string(),
                "locator": locator,
                "namespace": NAMESPACE,
                "observed_at": observed_at,
                "signer": SIGNER,
                "tenant_scope": TENANT,
                "produced_by": format!("writer-{slot}"),
            },
            "extras": {},
        })
    });
    Located {
        content,
        locator,
        class,
        observed_at,
        object,
    }
}

/// Issues one scope's signed records in fold order: each snapshot the
/// successor of the last, each tombstone against the current head with
/// the next sequence.
#[derive(Debug, Clone, Default)]
pub struct Producer {
    pub next_generation: u64,
    pub head: Option<SnapshotId>,
    pub next_sequence: u64,
}

impl Producer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn envelope(&self, located: &[Located]) -> SidecarEnvelopeV1 {
        let mut view = BTreeMap::new();
        view.insert(
            "locations".to_owned(),
            Value::Array(located.iter().map(Located::assertion).collect()),
        );
        let objects: Vec<Value> = located
            .iter()
            .filter_map(|item| item.object.as_ref())
            .map(|object| Value::Bytes(vfs_location::canonical_json(object).into_bytes()))
            .collect();
        if !objects.is_empty() {
            view.insert("vfs_metadata".to_owned(), Value::Array(objects));
        }
        let payload = encode_view(&view).unwrap();
        let body = SidecarBodyV1::for_payload(
            ContentId::of_bytes(PROFILE, b"subject").unwrap(),
            NAMESPACE.to_owned(),
            TENANT.to_owned(),
            self.next_generation,
            self.head,
            1_700_000_000_000 + self.next_generation,
            "id.sidecar/v1".to_owned(),
            SIGNER.to_owned(),
            key().verifying_key().to_bytes(),
            PROFILE,
            &payload,
        )
        .unwrap();
        SidecarEnvelopeV1::sign(body, payload, &key()).unwrap()
    }

    /// The next snapshot, asserting `located`.
    pub fn snapshot(&mut self, located: &[Located]) -> FoldRecord {
        let envelope = self.envelope(located);
        self.head = Some(envelope.snapshot_id().unwrap());
        self.next_generation += 1;
        FoldRecord::Snapshot(envelope)
    }

    /// A tombstone against `basis` with `sequence`, outside the
    /// producer's own counters.
    pub fn tombstone_at(
        basis: u64,
        sequence: u64,
        kind: TombstoneKind,
        target: &Located,
    ) -> FoldRecord {
        let body = TombstoneBodyV1 {
            basis_generation: basis,
            content_id: target.content,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator: TypedLocator::parse_tagged(&target.locator).unwrap(),
            namespace_id: NAMESPACE.to_owned(),
            observed_at: 1_800_000_000_000 + sequence,
            sequence,
            signer_id: SIGNER.to_owned(),
            key: key().verifying_key().to_bytes(),
            suite: "ed25519".to_owned(),
            tenant_scope: TENANT.to_owned(),
        };
        FoldRecord::Tombstone(LocationTombstoneV1::sign(body, &key()).unwrap())
    }

    /// The next tombstone, against the current head.
    pub fn tombstone(&mut self, kind: TombstoneKind, target: &Located) -> FoldRecord {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        Self::tombstone_at(self.next_generation - 1, sequence, kind, target)
    }
}
