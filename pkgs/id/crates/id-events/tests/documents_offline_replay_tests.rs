//! Offline-replay verification tests for `id_events::event_store::documents`.
//!
//! Exercises `EventStore::documents` and `EventStore::document_references` under
//! deterministic offline replay: author-signed removals, unauthorized third-party
//! removals, out-of-order orphan removals resolved through the waiting pool,
//! lowest-ID tie-breaking across multiple effective removals, duplicate replays
//! and cold reopen idempotency, unknown-target removals, deterministic sorting,
//! and ungrouped document boundaries.

use anyhow::Result;
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::chain::{ChainExt, Event, sign};
use id_store::documents::{DOCUMENT_KIND, DocumentRef, REMOVAL_KIND};
use p2panda_core::{Hash, SigningKey};
use tempfile::TempDir;

fn open_store() -> Result<(TempDir, EventStore)> {
    let dir = tempfile::tempdir()?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    Ok((dir, store))
}

struct AuthorChain {
    key: SigningKey,
    seq: u32,
    last: Option<Hash>,
}

impl AuthorChain {
    fn new(seed: u8) -> Self {
        Self {
            key: SigningKey::from_bytes(&[seed; 32]),
            seq: 0,
            last: None,
        }
    }

    fn put_document(
        &mut self,
        group: Option<Hash>,
        media_type: &str,
        body: &[u8],
    ) -> Result<(Event, DocumentRef)> {
        let doc_ref = DocumentRef::for_bytes(media_type, body)?;
        let ext = ChainExt {
            kind: DOCUMENT_KIND.to_owned(),
            group,
            after: Vec::new(),
            tag: None,
            document: Some(doc_ref.clone()),
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        };
        let event = sign(&self.key, self.seq, self.last, None, ext)?;
        self.seq += 1;
        self.last = Some(event.id);
        Ok((event, doc_ref))
    }

    fn remove_document(&mut self, group: Option<Hash>, target: Hash) -> Result<Event> {
        let ext = ChainExt {
            kind: REMOVAL_KIND.to_owned(),
            group,
            after: Vec::new(),
            tag: None,
            document: None,
            removes: Some(target),
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        };
        let event = sign(&self.key, self.seq, self.last, None, ext)?;
        self.seq += 1;
        self.last = Some(event.id);
        Ok(event)
    }
}

#[test]
fn test_author_signed_removal_marks_document_and_drops_blob_reference() -> Result<()> {
    let (_dir, mut store) = open_store()?;
    let mut author = AuthorChain::new(11);
    let group = Hash::digest(b"doc-offline-replay-group-alpha");

    let (put_ev, doc_ref) = author.put_document(Some(group), "text/markdown", b"alpha body")?;
    store.ingest(&put_ev.bytes, 1_000)?;

    let docs_before = store.documents()?;
    assert_eq!(docs_before.len(), 1);
    assert_eq!(docs_before[0].id, put_ev.id);
    assert_eq!(docs_before[0].document, doc_ref);
    assert_eq!(docs_before[0].removal, None);
    assert_eq!(
        store.document_references()?,
        vec![(doc_ref.blob_hash(), Some(group))]
    );

    let rem_ev = author.remove_document(Some(group), put_ev.id)?;
    store.ingest(&rem_ev.bytes, 2_000)?;

    let docs_after = store.documents()?;
    assert_eq!(docs_after.len(), 1);
    assert_eq!(docs_after[0].id, put_ev.id);
    assert_eq!(docs_after[0].document, doc_ref);
    assert_eq!(docs_after[0].removal, Some(rem_ev.id));
    assert!(store.document_references()?.is_empty());
    Ok(())
}

#[test]
fn test_unauthorized_third_party_removal_is_stored_but_inert() -> Result<()> {
    let (_dir, mut store) = open_store()?;
    let mut author = AuthorChain::new(21);
    let mut intruder = AuthorChain::new(22);
    let group = Hash::digest(b"doc-offline-replay-group-beta");

    let (doc_grouped, ref_grouped) =
        author.put_document(Some(group), "text/plain", b"grouped content")?;
    let (doc_ungrouped, ref_ungrouped) =
        author.put_document(None, "text/plain", b"ungrouped content")?;

    store.ingest(&doc_grouped.bytes, 1_000)?;
    store.ingest(&doc_ungrouped.bytes, 1_100)?;

    let bad_rem_1 = intruder.remove_document(Some(group), doc_grouped.id)?;
    let bad_rem_2 = intruder.remove_document(None, doc_ungrouped.id)?;
    store.ingest(&bad_rem_1.bytes, 2_000)?;
    store.ingest(&bad_rem_2.bytes, 2_100)?;

    let docs = store.documents()?;
    assert_eq!(docs.len(), 2);
    for rec in &docs {
        assert_eq!(rec.removal, None);
    }

    let mut expected_refs = vec![
        (ref_grouped.blob_hash(), Some(group)),
        (ref_ungrouped.blob_hash(), None),
    ];
    expected_refs.sort_by_key(|(hash, _)| *hash.as_bytes());
    assert_eq!(store.document_references()?, expected_refs);
    Ok(())
}

#[test]
fn test_out_of_order_orphan_removal_applies_when_document_arrives() -> Result<()> {
    let (_dir, mut store) = open_store()?;
    let mut author = AuthorChain::new(31);
    let group = Hash::digest(b"doc-offline-replay-group-gamma");

    let (put_ev, doc_ref) =
        author.put_document(Some(group), "application/octet-stream", b"delayed doc")?;
    let rem_ev = author.remove_document(Some(group), put_ev.id)?;

    // Ingest the removal before its prerequisite `document.put`.
    store.ingest(&rem_ev.bytes, 1_000)?;
    assert!(store.documents()?.is_empty());
    assert!(store.document_references()?.is_empty());

    // Once `document.put` arrives, both apply and the document is marked removed.
    store.ingest(&put_ev.bytes, 2_000)?;
    let docs = store.documents()?;
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].id, put_ev.id);
    assert_eq!(docs[0].document, doc_ref);
    assert_eq!(docs[0].removal, Some(rem_ev.id));
    assert!(store.document_references()?.is_empty());
    Ok(())
}

#[test]
fn test_multiple_effective_removals_deterministically_select_lowest_id_across_orders() -> Result<()>
{
    let mut author = AuthorChain::new(41);
    let group = Hash::digest(b"doc-offline-replay-group-delta");

    let (put_ev, _doc_ref) = author.put_document(Some(group), "text/plain", b"multi-rem")?;
    let rem_first = author.remove_document(Some(group), put_ev.id)?;
    let rem_second = author.remove_document(Some(group), put_ev.id)?;

    let expected_lowest = if rem_first.id.as_bytes() <= rem_second.id.as_bytes() {
        rem_first.id
    } else {
        rem_second.id
    };

    let (_dir_a, mut store_a) = open_store()?;
    store_a.ingest(&put_ev.bytes, 1_000)?;
    store_a.ingest(&rem_first.bytes, 2_000)?;
    store_a.ingest(&rem_second.bytes, 3_000)?;

    let (_dir_b, mut store_b) = open_store()?;
    store_b.ingest(&rem_second.bytes, 1_000)?;
    store_b.ingest(&rem_first.bytes, 2_000)?;
    store_b.ingest(&put_ev.bytes, 3_000)?;

    let docs_a = store_a.documents()?;
    let docs_b = store_b.documents()?;
    assert_eq!(docs_a.len(), 1);
    assert_eq!(docs_a[0].removal, Some(expected_lowest));
    assert_eq!(docs_a, docs_b);
    assert!(store_a.document_references()?.is_empty());
    assert!(store_b.document_references()?.is_empty());
    Ok(())
}

#[test]
fn test_duplicate_replay_and_cold_reopen_preserve_documents_and_references() -> Result<()> {
    let (dir, mut store) = open_store()?;
    let mut author = AuthorChain::new(51);
    let g1 = Hash::digest(b"doc-offline-replay-group-keep");
    let g2 = Hash::digest(b"doc-offline-replay-group-drop");

    let (doc_live, ref_live) = author.put_document(Some(g1), "text/markdown", b"stay live")?;
    let (doc_dead, _ref_dead) = author.put_document(Some(g2), "text/markdown", b"mark removed")?;
    let rem_dead = author.remove_document(Some(g2), doc_dead.id)?;

    store.ingest(&doc_live.bytes, 1_000)?;
    store.ingest(&doc_dead.bytes, 1_100)?;
    store.ingest(&rem_dead.bytes, 1_200)?;

    let dup_live = store.ingest(&doc_live.bytes, 5_000)?;
    let dup_rem = store.ingest(&rem_dead.bytes, 5_100)?;
    assert!(matches!(dup_live, Ingest::Duplicate { .. }));
    assert!(matches!(dup_rem, Ingest::Duplicate { .. }));

    let docs_before = store.documents()?;
    let refs_before = store.document_references()?;
    assert_eq!(docs_before.len(), 2);
    assert_eq!(refs_before, vec![(ref_live.blob_hash(), Some(g1))]);

    drop(store);
    let mut reopened = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    let dup_after_reopen = reopened.ingest(&doc_dead.bytes, 9_000)?;
    assert!(matches!(dup_after_reopen, Ingest::Duplicate { .. }));
    assert_eq!(reopened.documents()?, docs_before);
    assert_eq!(reopened.document_references()?, refs_before);
    Ok(())
}

#[test]
fn test_removal_targeting_unknown_document_creates_no_phantom_records() -> Result<()> {
    let (_dir, mut store) = open_store()?;
    let mut author = AuthorChain::new(61);
    let ghost_target = Hash::digest(b"nonexistent-document-event-id");

    let ghost_rem = author.remove_document(None, ghost_target)?;
    store.ingest(&ghost_rem.bytes, 1_000)?;

    assert!(store.documents()?.is_empty());
    assert!(store.document_references()?.is_empty());

    let (real_doc, real_ref) = author.put_document(None, "text/plain", b"real payload")?;
    store.ingest(&real_doc.bytes, 2_000)?;

    let docs = store.documents()?;
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].id, real_doc.id);
    assert_eq!(docs[0].removal, None);
    assert_eq!(
        store.document_references()?,
        vec![(real_ref.blob_hash(), None)]
    );
    Ok(())
}

#[test]
fn test_documents_and_references_sort_deterministically_across_authors_and_groups() -> Result<()> {
    let mut author_a = AuthorChain::new(71);
    let mut author_b = AuthorChain::new(72);
    let mut author_c = AuthorChain::new(73);
    let g1 = Hash::digest(b"doc-offline-replay-sort-g1");
    let g2 = Hash::digest(b"doc-offline-replay-sort-g2");

    let (doc_a, ref_a) = author_a.put_document(None, "text/plain", b"payload-sort-a")?;
    let (doc_b, ref_b) = author_b.put_document(Some(g1), "text/plain", b"payload-sort-b")?;
    let (doc_c, ref_c) = author_c.put_document(Some(g2), "text/plain", b"payload-sort-c")?;

    let (_dir_1, mut store_1) = open_store()?;
    store_1.ingest(&doc_a.bytes, 1_000)?;
    store_1.ingest(&doc_b.bytes, 2_000)?;
    store_1.ingest(&doc_c.bytes, 3_000)?;

    let (_dir_2, mut store_2) = open_store()?;
    store_2.ingest(&doc_c.bytes, 1_000)?;
    store_2.ingest(&doc_a.bytes, 2_000)?;
    store_2.ingest(&doc_b.bytes, 3_000)?;

    let docs_1 = store_1.documents()?;
    let docs_2 = store_2.documents()?;
    assert_eq!(docs_1.len(), 3);
    assert_eq!(docs_1, docs_2);
    assert!(
        docs_1
            .windows(2)
            .all(|pair| pair[0].id.as_bytes() < pair[1].id.as_bytes())
    );

    let refs_1 = store_1.document_references()?;
    let refs_2 = store_2.document_references()?;
    assert_eq!(refs_1.len(), 3);
    assert_eq!(refs_1, refs_2);
    assert!(
        refs_1
            .windows(2)
            .all(|pair| pair[0].0.as_bytes() < pair[1].0.as_bytes())
    );
    assert!(refs_1.contains(&(ref_a.blob_hash(), None)));
    assert!(refs_1.contains(&(ref_b.blob_hash(), Some(g1))));
    assert!(refs_1.contains(&(ref_c.blob_hash(), Some(g2))));
    Ok(())
}

#[test]
fn test_ungrouped_document_ignores_other_signer_and_accepts_author_removal() -> Result<()> {
    let (_dir, mut store) = open_store()?;
    let mut author = AuthorChain::new(81);
    let mut other = AuthorChain::new(82);
    let decoy_group = Hash::digest(b"doc-offline-replay-decoy-group");

    let (doc_ev, doc_ref) = author.put_document(None, "text/plain", b"ungrouped-only-author")?;
    store.ingest(&doc_ev.bytes, 1_000)?;

    // Another signer attaching a decoy group still cannot remove an ungrouped document.
    let other_rem = other.remove_document(Some(decoy_group), doc_ev.id)?;
    store.ingest(&other_rem.bytes, 2_000)?;
    assert_eq!(store.documents()?[0].removal, None);
    assert_eq!(
        store.document_references()?,
        vec![(doc_ref.blob_hash(), None)]
    );

    // Author's own removal succeeds and drops the ungrouped blob reference.
    let author_rem = author.remove_document(None, doc_ev.id)?;
    store.ingest(&author_rem.bytes, 3_000)?;
    assert_eq!(store.documents()?[0].removal, Some(author_rem.id));
    assert!(store.document_references()?.is_empty());
    Ok(())
}
