//! REC-01b inventory tests (issue #18366, plan step 2).
//!
//! Oracles, per the plan: the explicit completeness predicate and
//! the temp/rename/checkpoint prefix model, checked against an
//! authenticated fixture manifest. No plaintext secret state
//! anywhere: entries and bases carry identities, revisions and
//! digests only.
//!
//! Red state before this slice: `reconcile::inventory` was the
//! inert step-1 placeholder (only an `OWNING_STEP` constant), so
//! the named tests could not compile against it — that was the
//! recorded failing state; these tests are the green contract the
//! implementation is written against.

use std::path::PathBuf;

use fleet_secrets::model::{
    LogicalId, MappingVersion, NativeBinding, NativeId, PolicyVersion, Revision, ScopeEpoch,
    ScopeId,
};
use fleet_secrets::reconcile::contract::{EncryptedArtifactRef, ReadbackProof, VerifiedItemBase};
use fleet_secrets::reconcile::inventory::{
    Completeness, FixtureManifest, InventoryAssembly, InventoryEntry, InventoryPage, ItemBaseStore,
};

fn entry(id: &str, native: &str, rev: &str) -> InventoryEntry {
    InventoryEntry {
        logical_id: LogicalId::new(id),
        binding: NativeBinding::new(NativeId::new(native), Revision::new(rev)),
        field_catalog_digest: "cd".repeat(32),
    }
}

fn page(index: u32, entries: Vec<InventoryEntry>, continuation: Option<&str>) -> InventoryPage {
    InventoryPage {
        index,
        entries,
        continuation: continuation.map(|s| s.to_string()),
    }
}

fn scope() -> (ScopeId, ScopeEpoch) {
    (ScopeId::new("scope.alpha"), ScopeEpoch(3))
}

/// The full three-page listing of scope.alpha: items a, b, c.
fn complete_assembly() -> InventoryAssembly {
    let (scope_id, epoch) = scope();
    let mut asm = InventoryAssembly::new(scope_id, epoch);
    asm.add_page(page(
        0,
        vec![entry("item.a", "native-a", "rev-1")],
        Some("tok-1"),
    ))
    .unwrap();
    asm.add_page(page(
        1,
        vec![entry("item.b", "native-b", "rev-1")],
        Some("tok-2"),
    ))
    .unwrap();
    asm.add_page(page(2, vec![entry("item.c", "native-c", "rev-1")], None))
        .unwrap();
    asm
}

fn manifest_for(asm: &InventoryAssembly) -> FixtureManifest {
    let (scope_id, epoch) = scope();
    FixtureManifest {
        scope_id,
        scope_epoch: epoch,
        item_count: asm.entries().len() as u64,
        inventory_digest: asm.digest(),
    }
}

/// Headline test 1 (plan-named): a partial page set cannot prove
/// absence. The terminal page never arrived, so an item that is
/// not on the collected pages is *unresolved*, not absent — and
/// no absence proof (hence no deletion evidence) is issued.
#[test]
fn partial_page_cannot_prove_absence() {
    let (scope_id, epoch) = scope();
    let mut asm = InventoryAssembly::new(scope_id, epoch);
    // Only page 0 of a longer listing: it names a continuation.
    asm.add_page(page(
        0,
        vec![entry("item.a", "native-a", "rev-1")],
        Some("tok-1"),
    ))
    .unwrap();
    assert_eq!(asm.completeness(), Completeness::MissingTerminalPage);
    let manifest = manifest_for(&asm);
    assert_eq!(
        asm.prove_absence(&manifest, &LogicalId::new("item.b")),
        None,
        "a partial inventory must not prove absence"
    );
    assert_eq!(asm.scope_watermark(&manifest, 42), None);

    // A gap in the middle is partial too, even with a terminal page.
    let (scope_id, epoch) = scope();
    let mut gapped = InventoryAssembly::new(scope_id, epoch);
    gapped
        .add_page(page(
            0,
            vec![entry("item.a", "native-a", "rev-1")],
            Some("tok-1"),
        ))
        .unwrap();
    gapped
        .add_page(page(2, vec![entry("item.c", "native-c", "rev-1")], None))
        .unwrap();
    assert_eq!(
        gapped.completeness(),
        Completeness::MissingPage { index: 1 }
    );
    let manifest = manifest_for(&gapped);
    assert_eq!(
        gapped.prove_absence(&manifest, &LogicalId::new("item.b")),
        None
    );
}

/// The positive side of the same predicate: a complete,
/// authenticated inventory proves absence for an unlisted item,
/// refuses it for a listed one, and mints the scope watermark as
/// a separate object.
#[test]
fn complete_authenticated_inventory_proves_absence() {
    let asm = complete_assembly();
    assert_eq!(asm.completeness(), Completeness::Complete);
    let manifest = manifest_for(&asm);
    let proof = asm
        .prove_absence(&manifest, &LogicalId::new("item.zzz"))
        .expect("complete + authenticated proves absence");
    assert_eq!(proof.item, LogicalId::new("item.zzz"));
    assert_eq!(proof.inventory_digest, asm.digest());
    assert_eq!(
        asm.prove_absence(&manifest, &LogicalId::new("item.a")),
        None,
        "a listed item is present, not absent"
    );
    let watermark = asm
        .scope_watermark(&manifest, 42)
        .expect("complete inventory mints a watermark");
    assert_eq!(watermark.complete_event_prefix_len, 42);
    assert_eq!(watermark.scope_id, ScopeId::new("scope.alpha"));
}

/// Completeness alone is not authority: a manifest whose digest
/// or count does not match the collected pages authenticates
/// nothing, so absence stays unproven.
#[test]
fn manifest_mismatch_is_not_authority() {
    let asm = complete_assembly();
    let mut manifest = manifest_for(&asm);
    manifest.inventory_digest = "00".repeat(32);
    assert!(!asm.authenticates(&manifest));
    assert_eq!(
        asm.prove_absence(&manifest, &LogicalId::new("item.zzz")),
        None
    );
    let mut manifest = manifest_for(&asm);
    manifest.item_count += 1;
    assert_eq!(
        asm.prove_absence(&manifest, &LogicalId::new("item.zzz")),
        None
    );
}

fn sample_base(prefix: u64) -> VerifiedItemBase {
    let source = NativeBinding::new(NativeId::new("fake-native-1"), Revision::new("fake-rev-1"));
    let target = NativeBinding::new(NativeId::new("fake-native-2"), Revision::new("fake-rev-2"));
    VerifiedItemBase {
        logical_id: LogicalId::new("item.alpha"),
        source: source.clone(),
        target: target.clone(),
        scope_epoch: ScopeEpoch(3),
        mapping_version: MappingVersion(1),
        policy_version: PolicyVersion(1),
        payload_ref: EncryptedArtifactRef::new("artifact-1", "ab".repeat(32)),
        event_prefix_len: prefix,
        source_readback: ReadbackProof {
            binding: source,
            field_catalog_digest: "cd".repeat(32),
        },
        target_readback: ReadbackProof {
            binding: target,
            field_catalog_digest: "cd".repeat(32),
        },
    }
}

fn store_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "fleet-secrets-inventory-{test}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Headline test 2 (plan-named): an artifact that was staged and
/// renamed into place but never checkpointed is an orphan, not
/// authority. Only the checkpoint commit makes the base loadable.
#[test]
fn renamed_artifact_without_checkpoint_is_not_authority() {
    let dir = store_dir("orphan");
    let store = ItemBaseStore::open(&dir).unwrap();
    let base = sample_base(7);
    let temp = store.write_temp(&base, 1).unwrap();
    store.rename_temp(&temp, &base.logical_id).unwrap();
    assert_eq!(
        store.load_authoritative(&base.logical_id).unwrap(),
        None,
        "a renamed artifact without a checkpoint must not load as authority"
    );
    store.commit_checkpoint(&base).unwrap();
    assert_eq!(
        store.load_authoritative(&base.logical_id).unwrap(),
        Some(base),
        "after the checkpoint commit the same artifact is authority"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The full transaction round-trips a base exactly, and the item
/// base is independent of any scope watermark: storing and
/// loading bases never mints or moves a watermark (watermarks
/// come only from complete inventories, proven above).
#[test]
fn store_roundtrip_preserves_base_exactly() {
    let dir = store_dir("roundtrip");
    let store = ItemBaseStore::open(&dir).unwrap();
    let base = sample_base(11);
    let artifact_ref = store.store_authoritative(&base, 5).unwrap();
    assert_eq!(artifact_ref.artifact_id, "item-base:item.alpha");
    assert_eq!(
        store
            .load_authoritative(&LogicalId::new("item.alpha"))
            .unwrap(),
        Some(base)
    );
    assert_eq!(
        store
            .load_authoritative(&LogicalId::new("item.absent"))
            .unwrap(),
        None
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A checkpoint binds digest and prefix: tampering with the
/// artifact after the commit is an error, never a silent load of
/// drifted state.
#[test]
fn checkpoint_digest_mismatch_is_refused() {
    let dir = store_dir("tamper");
    let store = ItemBaseStore::open(&dir).unwrap();
    let base = sample_base(7);
    store.store_authoritative(&base, 9).unwrap();
    let artifact = dir.join("item.alpha.artifact");
    let mut bytes = std::fs::read(&artifact).unwrap();
    bytes.push(b'\n');
    std::fs::write(&artifact, bytes).unwrap();
    let err = store
        .load_authoritative(&LogicalId::new("item.alpha"))
        .expect_err("tampered artifact must refuse to load");
    assert!(err.0.contains("digest"), "unexpected error: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

proptest::proptest! {
    /// For any page-presence pattern over a five-page listing,
    /// the assembly is complete exactly when every page is
    /// present (the terminal page is page 4 by construction).
    #[test]
    fn any_missing_page_is_never_complete(present in proptest::collection::vec(proptest::bool::ANY, 5)) {
        let (scope_id, epoch) = scope();
        let mut asm = InventoryAssembly::new(scope_id, epoch);
        for (i, p) in present.iter().enumerate() {
            if *p {
                let last = i == 4;
                asm.add_page(page(
                    i as u32,
                    vec![entry(&format!("item.{i}"), "native-x", "rev-1")],
                    if last { None } else { Some("tok") },
                )).unwrap();
            }
        }
        let all_present = present.iter().all(|p| *p);
        proptest::prop_assert_eq!(asm.completeness().is_complete(), all_present);
    }
}
