//! End-to-end tests of server-to-server file transfer (#5345), ported
//! from the transfer module's unit tests: two in-process `LocalNode`s,
//! the source sends with its own server identity, and the destination's
//! write policy decides.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::access::AccessPolicy;
use id::commands::put::add_raw;
use id::local::LocalNode;
use id::transfer::send_file;
use id::{MetaRequest, MetaResponse};
use iroh_blobs::Hash;

/// Put `data` on `node` under `name`; returns the content hash.
async fn put_named(node: &LocalNode, name: &str, data: &[u8]) -> Hash {
    let (hash, _guard) = add_raw(&node.blobs(), data.to_vec()).await.unwrap();
    node.ops().put(name, hash).await.unwrap();
    hash
}

async fn dest_hash(node: &LocalNode, name: &str) -> Option<Hash> {
    node.blobs().tags().get(name).await.unwrap().map(|t| t.hash)
}

#[tokio::test]
async fn send_copies_blob_registers_name_and_stamps_source_as_origin() {
    let source = LocalNode::open(true).await.unwrap();
    let dest = LocalNode::open(true).await.unwrap();
    // The destination admits the source server (and only it) as writer.
    let dest_router = dest.serve(AccessPolicy::restricted([source.node_id()]));
    let hash = put_named(&source, "report.txt", b"hello transfer").await;

    let receipt = send_file(
        &source.blobs(),
        source.endpoint(),
        dest.addr(),
        "report.txt",
        hash,
        "report.txt",
        false,
    )
    .await
    .unwrap();

    assert_eq!(receipt.hash, hash);
    assert!(!receipt.already_present);
    assert!(!receipt.replaced);
    assert_eq!(dest_hash(&dest, "report.txt").await, Some(hash));

    // Listing contract (#4973): the copy's origin is the authenticated
    // sending server, not the initiating user.
    let resp = dest.request(MetaRequest::List).await;
    match resp {
        MetaResponse::List { items } => {
            let entry = items.iter().find(|i| i.name == "report.txt").unwrap();
            assert_eq!(
                entry.origin.as_deref(),
                Some(source.node_id().to_string().as_str())
            );
            assert!(entry.uploaded_at.is_some());
        }
        _ => panic!("unexpected list response"),
    }

    // The source is untouched: a send is a copy, never a move.
    assert_eq!(dest_hash(&source, "report.txt").await, Some(hash));

    dest_router.shutdown().await.unwrap();
    source.shutdown().await.unwrap();
    dest.shutdown().await.unwrap();
}

#[tokio::test]
async fn resend_is_idempotent() {
    let source = LocalNode::open(true).await.unwrap();
    let dest = LocalNode::open(true).await.unwrap();
    let router = dest.serve(AccessPolicy::restricted([source.node_id()]));
    let hash = put_named(&source, "a.txt", b"same bytes").await;

    let first = send_file(
        &source.blobs(),
        source.endpoint(),
        dest.addr(),
        "a.txt",
        hash,
        "a.txt",
        false,
    )
    .await
    .unwrap();
    assert!(!first.already_present);

    let second = send_file(
        &source.blobs(),
        source.endpoint(),
        dest.addr(),
        "a.txt",
        hash,
        "a.txt",
        false,
    )
    .await
    .unwrap();
    assert!(second.already_present);
    assert_eq!(dest_hash(&dest, "a.txt").await, Some(hash));

    router.shutdown().await.unwrap();
    source.shutdown().await.unwrap();
    dest.shutdown().await.unwrap();
}

#[tokio::test]
async fn conflict_refuses_by_default_and_replace_archives_the_old_file() {
    let source = LocalNode::open(true).await.unwrap();
    let dest = LocalNode::open(true).await.unwrap();
    let router = dest.serve(AccessPolicy::restricted([source.node_id()]));
    let new_hash = put_named(&source, "data.bin", b"new content").await;
    let old_hash = put_named(&dest, "data.bin", b"old content").await;

    let refused = send_file(
        &source.blobs(),
        source.endpoint(),
        dest.addr(),
        "data.bin",
        new_hash,
        "data.bin",
        false,
    )
    .await;
    assert!(refused.is_err(), "conflict without replace must refuse");
    // The refused send changed nothing on the destination.
    assert_eq!(dest_hash(&dest, "data.bin").await, Some(old_hash));

    let receipt = send_file(
        &source.blobs(),
        source.endpoint(),
        dest.addr(),
        "data.bin",
        new_hash,
        "data.bin",
        true,
    )
    .await
    .unwrap();
    assert!(receipt.replaced);
    assert_eq!(dest_hash(&dest, "data.bin").await, Some(new_hash));
    // The replaced file survives under an archive name, and the
    // staging duplicate used during the replacement is gone.
    let resp = dest.request(MetaRequest::List).await;
    match resp {
        MetaResponse::List { items } => {
            assert!(
                items
                    .iter()
                    .any(|i| i.name.starts_with("data.bin.archive.") && i.hash == old_hash),
                "old file must be preserved under an archive name: {items:?}"
            );
            assert!(
                !items
                    .iter()
                    .any(|i| i.name.starts_with("data.bin.incoming.")),
                "staging duplicate must be cleaned up: {items:?}"
            );
        }
        _ => panic!("unexpected list response"),
    }

    router.shutdown().await.unwrap();
    source.shutdown().await.unwrap();
    dest.shutdown().await.unwrap();
}

/// Oracle: each transfer's receipt hash is installed at its commit point:
/// after both commits one is live and the other is archived, along with old.
#[tokio::test]
async fn concurrent_replacements_preserve_both_committed_hashes() {
    let source = LocalNode::open(true).await.unwrap();
    let dest = LocalNode::open(true).await.unwrap();
    let router = dest.serve(AccessPolicy::restricted([source.node_id()]));
    let a = put_named(&source, "a", b"A").await;
    let b = put_named(&source, "b", b"B").await;
    let old = put_named(&dest, "report", b"old").await;
    let source_store = source.blobs();
    let (a_receipt, b_receipt) = tokio::join!(
        send_file(
            &source_store,
            source.endpoint(),
            dest.addr(),
            "a",
            a,
            "report",
            true
        ),
        send_file(
            &source_store,
            source.endpoint(),
            dest.addr(),
            "b",
            b,
            "report",
            true
        ),
    );
    assert_eq!(a_receipt.unwrap().hash, a);
    assert_eq!(b_receipt.unwrap().hash, b);
    match dest.request(MetaRequest::List).await {
        MetaResponse::List { items } => {
            for hash in [old, a, b] {
                assert!(items.iter().any(|i| (i.name == "report"
                    || i.name.starts_with("report.archive."))
                    && i.hash == hash));
            }
            assert!(!items.iter().any(|i| i.name.starts_with("report.incoming.")));
        }
        _ => panic!("unexpected response"),
    }
    router.shutdown().await.unwrap();
    source.shutdown().await.unwrap();
    dest.shutdown().await.unwrap();
}

/// Oracle: each acknowledged commit installs its explicit hash; neither failure,
/// retry nor a second transfer can mutate an unrelated incoming name or metadata.
#[tokio::test]
async fn replacement_commits_are_hash_bound_and_have_no_shared_cleanup() {
    let dest = LocalNode::open(true).await.unwrap();
    let old = put_named(&dest, "report", b"old").await;
    let unrelated = put_named(&dest, "report.incoming.42", b"unrelated").await;
    assert!(matches!(
        dest.request(MetaRequest::SetTag {
            subject: b"report.incoming.42".to_vec(),
            key: b"owner".to_vec(),
            value: Some(b"unrelated user".to_vec()),
        })
        .await,
        MetaResponse::SetTag { .. }
    ));
    let metadata_before = dest
        .request(MetaRequest::GetTags {
            subject: Some(b"report.incoming.42".to_vec()),
        })
        .await;
    // Both uploads finish before either registration: the problematic A/B
    // interleaving used to share one mutable staging alias at this point.
    let (a, _a_guard) = add_raw(&dest.blobs(), b"transfer A".to_vec())
        .await
        .unwrap();
    let (b, _b_guard) = add_raw(&dest.blobs(), b"transfer B".to_vec())
        .await
        .unwrap();
    let missing = Hash::new(b"not uploaded");
    assert!(matches!(
        dest.request(MetaRequest::PutReplacing {
            filename: "report".into(),
            hash: missing,
        })
        .await,
        MetaResponse::Error { .. }
    ));
    assert_eq!(dest_hash(&dest, "report").await, Some(old));

    // Commit A, commit B, then retry A after its acknowledgement was lost.
    // No cleanup is necessary, and B cannot substitute its bytes into A.
    for hash in [a, b, a, a] {
        assert!(matches!(
            dest.request(MetaRequest::PutReplacing {
                filename: "report".into(),
                hash,
            })
            .await,
            MetaResponse::Put { success: true }
        ));
        assert_eq!(dest_hash(&dest, "report").await, Some(hash));
        assert_eq!(
            dest_hash(&dest, "report.incoming.42").await,
            Some(unrelated)
        );
        let metadata_after = dest
            .request(MetaRequest::GetTags {
                subject: Some(b"report.incoming.42".to_vec()),
            })
            .await;
        assert_eq!(
            format!("{metadata_after:?}"),
            format!("{metadata_before:?}")
        );
    }
    match dest.request(MetaRequest::List).await {
        MetaResponse::List { items } => {
            for hash in [old, a, b] {
                assert!(
                    items
                        .iter()
                        .any(|i| i.name.starts_with("report.archive.") && i.hash == hash)
                );
            }
        }
        _ => panic!("unexpected response"),
    }
    dest.shutdown().await.unwrap();
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(8))]
    /// Model oracle: the last successful explicit hash wins; failed missing-byte
    /// commits do not change it, and all superseded distinct hashes are archived.
    #[test]
    fn replacement_schedule_matches_hash_model(schedule in proptest::collection::vec(0u8..3, 1..12)) {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let dest = LocalNode::open(true).await.unwrap();
            let old = put_named(&dest, "model", b"old").await;
            let unrelated = put_named(&dest, "model.incoming.42", b"user").await;
            let (a, _a_guard) = add_raw(&dest.blobs(), b"A".to_vec()).await.unwrap();
            let (b, _b_guard) = add_raw(&dest.blobs(), b"B".to_vec()).await.unwrap();
            let hashes = [a, b, Hash::new(b"missing")];
            let mut current = old;
            let mut archived = std::collections::HashSet::new();
            for step in schedule {
                let hash = hashes[usize::from(step)];
                let response = dest.request(MetaRequest::PutReplacing {
                    filename: "model".into(), hash,
                }).await;
                if step == 2 {
                    assert!(matches!(response, MetaResponse::Error { .. }));
                } else {
                    assert!(matches!(response, MetaResponse::Put { success: true }));
                    if current != hash { archived.insert(current); }
                    current = hash;
                }
                assert_eq!(dest_hash(&dest, "model").await, Some(current));
                assert_eq!(dest_hash(&dest, "model.incoming.42").await, Some(unrelated));
                if let MetaResponse::List { items } = dest.request(MetaRequest::List).await {
                    let actual: std::collections::HashSet<_> = items.iter()
                        .filter(|i| i.name.starts_with("model.archive."))
                        .map(|i| i.hash).collect();
                    assert_eq!(actual, archived);
                } else { panic!("unexpected list response"); }
            }
            dest.shutdown().await.unwrap();
        });
    }
}

#[tokio::test]
async fn destination_that_does_not_allow_the_source_denies_the_send() {
    let source = LocalNode::open(true).await.unwrap();
    let dest = LocalNode::open(true).await.unwrap();
    // Nobody may write to this destination.
    let router = dest.serve(AccessPolicy::restricted([]));
    let hash = put_named(&source, "secret.txt", b"classified").await;

    let denied = send_file(
        &source.blobs(),
        source.endpoint(),
        dest.addr(),
        "secret.txt",
        hash,
        "secret.txt",
        false,
    )
    .await;
    assert!(
        denied.is_err(),
        "a destination that does not allowlist the source must deny the send"
    );
    assert_eq!(dest_hash(&dest, "secret.txt").await, None);

    router.shutdown().await.unwrap();
    source.shutdown().await.unwrap();
    dest.shutdown().await.unwrap();
}
