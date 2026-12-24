//! Cross-module property-based tests for `registry_query`, `server_profile`,
//! and `replay::https` (#4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_query::{attributed_search, list_freshness, staleness_bound};
use id_sync::replay::{ReplayGraph, fetch_https, mirror_https_page};
use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, FlowController, GpuWorkCommit, ServerProfileError,
    gpu_commit_signing_digest, sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

fn arb_chunk_header() -> impl Strategy<Value = ChunkHeader> {
    (
        any::<u64>(),
        any::<u32>(),
        any::<u32>(),
        any::<u64>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
    )
        .prop_map(
            |(stream_id, chunk_index, total_chunks, total_bytes, full_blake3, chunk_blake3)| {
                ChunkHeader {
                    stream_id,
                    chunk_index,
                    total_chunks,
                    total_bytes,
                    full_blake3,
                    chunk_blake3,
                }
            },
        )
}

proptest! {
    #[test]
    fn registry_query_freshness_and_attribution_match_published_list(
        reg_seed in prop::array::uniform32(any::<u8>()),
        world_seed in prop::array::uniform32(any::<u8>()),
        seq in 1_u64..1_000,
        issued_at in 1_000_u64..100_000,
        age in 0_u64..1_000,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let ann = Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: "Cedar Harbor".to_owned(),
            description: "cross-module query world".to_owned(),
            subject: Subject::Program {
                content_hash: [7u8; 32],
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["cedar".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at + 10_000,
            seq,
            facts_hash: None,
        };
        let signed = SignedAnnouncement::sign(&world_key, ann).unwrap();

        let mut reg = Registry::new(reg_key, "policy").unwrap();
        let now = issued_at + age;
        reg.include(signed, issued_at).unwrap();
        let published = reg.publish(issued_at).unwrap();

        prop_assert!(staleness_bound(&published.list) > 0);
        prop_assert!(list_freshness(&published, now).is_ok());

        let lists = [published];
        let rows = attributed_search(&lists, "CEDAR", Some(Occupancy::HasRoom), now);
        prop_assert_eq!(rows.len(), 1);
        let fresh = rows[0].freshness(now);
        prop_assert_eq!(fresh.seq, seq);
        prop_assert_eq!(fresh.age, age);
        prop_assert_eq!(rows[0].listed_by(), vec![reg.registry_key()]);
    }

    #[test]
    fn server_profile_chunk_header_flow_and_gpu_commit_invariants(
        header in arb_chunk_header(),
        worker_seed in prop::array::uniform32(any::<u8>()),
        grant in 1_u64..4_096,
        consume in 0_u64..4_096,
        epoch in 1_u64..1_000,
        input_hash in any::<[u8; 32]>(),
        output_hash in any::<[u8; 32]>(),
    ) {
        // ChunkHeader canonical roundtrip and trailing-byte rejection.
        let bytes = header.encode_canonical().unwrap();
        let decoded = ChunkHeader::decode_canonical(&bytes).unwrap();
        prop_assert_eq!(&decoded, &header);

        let mut trailing = bytes.clone();
        trailing.push(0xAA);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&trailing),
            Err(ServerProfileError::TrailingBytes { .. })
        ));

        // FlowController credit conservation.
        let max_window = grant.max(4_096);
        let mut fc = FlowController::new(header.stream_id, 0, max_window).unwrap();
        fc.apply_credit(&BackpressureCredit {
            stream_id: header.stream_id,
            grant_bytes: grant,
            pause: false,
        })
        .unwrap();
        prop_assert_eq!(fc.available_credit(), grant);
        if consume <= grant {
            prop_assert!(fc.try_consume(consume).is_ok());
            prop_assert_eq!(fc.available_credit(), grant - consume);
        } else {
            prop_assert!(fc.try_consume(consume).is_err());
            prop_assert_eq!(fc.available_credit(), grant);
        }
        prop_assert_eq!(
            fc.available_credit().saturating_add(fc.total_consumed()),
            fc.total_granted()
        );

        // GpuWorkCommit Ed25519 sign/verify, deterministic digest, and JSON roundtrip.
        let sk = SigningKey::from_bytes(&worker_seed);
        let commit = sign_gpu_commit(&sk, header.stream_id, input_hash, output_hash, epoch, 1, 1_000).unwrap();
        prop_assert!(verify_gpu_commit(&commit).is_ok());
        prop_assert_eq!(gpu_commit_signing_digest(&commit), gpu_commit_signing_digest(&commit));
        let commit_json = serde_json::to_vec(&commit).unwrap();
        let decoded_commit: GpuWorkCommit = serde_json::from_slice(&commit_json).unwrap();
        prop_assert_eq!(&decoded_commit, &commit);
        prop_assert!(verify_gpu_commit(&decoded_commit).is_ok());
    }

    #[test]
    fn replay_https_rejects_non_https_or_path_origins_before_network(
        host in "[a-z]{3,12}\\.example",
        bad_path in "[a-z0-9_-]{1,12}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[], &[]).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        // Plain HTTP origin must be refused immediately.
        let http_origin = format!("http://{host}");
        let res_http = rt.block_on(fetch_https(&graph, &http_origin, "00", false));
        prop_assert!(res_http.is_err());

        // HTTPS origin with non-root path must be refused immediately.
        let path_origin = format!("https://{host}/{bad_path}");
        let res_path = rt.block_on(mirror_https_page(&graph, &path_origin, None, false));
        prop_assert!(res_path.is_err());

        // HTTPS origin with control character in cursor must be refused immediately.
        let good_origin = format!("https://{host}");
        let res_cursor = rt.block_on(mirror_https_page(&graph, &good_origin, Some("bad\ncursor"), false));
        prop_assert!(res_cursor.is_err());
    }
}
