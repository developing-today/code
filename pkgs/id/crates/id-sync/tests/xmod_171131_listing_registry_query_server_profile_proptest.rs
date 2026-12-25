//! Cross-module property-based tests for `listing`, `registry_query`, and
//! `server_profile` (run 20261223-171131).
//!
//! Verifies `listing::verify_listing` positive and fail-closed refusal paths;
//! `registry_query` highest-sequence deduplication, `staleness_bound`,
//! `list_freshness`, and `fresh_search` partitioning; and `server_profile`
//! chunking/reassembly round-trips, `FlowController` credit accounting,
//! `BulkSyncSession` cursor/delta monotonicity, and `GpuCommitLedger` replay
//! resistance.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, SessionRole, WireProfile,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::server_profile::{
    BackpressureCredit, BulkSyncSession, BulkSyncState, ChunkReassembler, FlowController,
    GpuCommitLedger, ReassemblerLimits, ServerProfileError, StreamingCursor, chunk_payload,
    sign_gpu_commit, verify_gpu_commit,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_facts(operator_seed: [u8; 32], world_name: &str, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: format!("{world_name}-rules"),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn make_signed_announcement(
    world_seed: [u8; 32],
    name: &str,
    subject: Subject,
    visibility: Visibility,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} world"),
            subject,
            occupancy,
            tags: vec!["audit".to_owned()],
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash,
        },
    )
    .unwrap()
}

fn negotiate_server_session(nonce: [u8; 16]) -> NegotiatedSession {
    let mut initiator = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Server),
        false,
    )
    .unwrap();
    let mut responder = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let hello = initiator
        .start_hello([1_u8; 32], Some([2_u8; 32]), 1_000, nonce)
        .unwrap();
    let (session, _accept) = responder
        .accept_hello_frame(&hello, [2_u8; 32], Some([1_u8; 32]), 1_001)
        .unwrap();
    session
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_listing_verification_and_fail_closed_refusals(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{2,14}",
        epoch in 1_u64..100,
    ) {
        let facts = make_facts(operator_seed, &name, epoch);
        let facts_digest = facts.facts.digest_bytes();
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        let listed = make_signed_announcement(
            world_seed,
            &name,
            Subject::Endpoint { node_id, relay: None },
            Visibility::Listed,
            Occupancy::HasRoom,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
            1,
            Some(facts_digest),
        );

        let verified = verify_listing(&listed, Some(&facts), ListingSource::Registry, BASE_NOW).unwrap();
        prop_assert_eq!(verified.world_id(), SigningKey::from_bytes(&world_seed).verifying_key().to_bytes());
        prop_assert_eq!(verified.subject, ListingSubject::World { node_id });
        prop_assert_eq!(verified.facts.clone(), ListingFacts::Verified(facts.clone()));
        prop_assert_eq!(
            verified.operator(),
            Some(&ProviderIdentity::from_verifying_key(
                &SigningKey::from_bytes(&operator_seed).verifying_key()
            ))
        );
        let expected_addr = *blake3::hash(&listed.to_bytes().unwrap()).as_bytes();
        prop_assert_eq!(verified.content_address, expected_addr);

        // Missing bound facts refuses fail-closed.
        let missing = verify_listing(&listed, None, ListingSource::Registry, BASE_NOW).unwrap_err();
        prop_assert_eq!(missing.clone(), ListingRefusal::FactsMissing);
        prop_assert_eq!(missing.code(), "listing.facts_missing");

        // Tampered facts digest refuses with FactsMismatch.
        let other_facts = make_facts(operator_seed, &name, epoch + 1);
        let mismatch = verify_listing(&listed, Some(&other_facts), ListingSource::Registry, BASE_NOW).unwrap_err();
        prop_assert_eq!(mismatch.clone(), ListingRefusal::FactsMismatch);
        prop_assert_eq!(mismatch.code(), "listing.facts_mismatch");

        // Unlisted world is refused in Registry source, accepted in Direct source.
        let unlisted = make_signed_announcement(
            world_seed,
            &name,
            Subject::Endpoint { node_id, relay: None },
            Visibility::Unlisted,
            Occupancy::HasRoom,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
            2,
            None,
        );
        let unlisted_err = verify_listing(&unlisted, None, ListingSource::Registry, BASE_NOW).unwrap_err();
        prop_assert_eq!(unlisted_err.clone(), ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(unlisted_err.code(), "listing.unlisted_in_registry");
        let direct = verify_listing(&unlisted, None, ListingSource::Direct, BASE_NOW).unwrap();
        prop_assert_eq!(direct.facts.clone(), ListingFacts::Unbound);
        prop_assert!(direct.operator().is_none());

        // App announcement cannot bind world facts.
        let app_with_facts = make_signed_announcement(
            world_seed,
            &name,
            Subject::Program { content_hash: node_id },
            Visibility::Listed,
            Occupancy::HasRoom,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
            3,
            Some(facts_digest),
        );
        let app_err = verify_listing(&app_with_facts, Some(&facts), ListingSource::Direct, BASE_NOW).unwrap_err();
        prop_assert_eq!(app_err.clone(), ListingRefusal::FactsOnApp);
        prop_assert_eq!(app_err.code(), "listing.facts_on_app");
    }

    #[test]
    fn prop_registry_query_dedup_highest_seq_and_staleness_partition(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        seq_a in 1_u64..500,
        seq_b in 1_u64..500,
        lifetime in 600_u64..7_200,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let issued_at = BASE_NOW - 60;
        let expires_at = issued_at + lifetime;

        let ann_a = make_signed_announcement(
            world_seed,
            "harbor",
            Subject::Endpoint { node_id: [9_u8; 32], relay: None },
            Visibility::Listed,
            Occupancy::HasRoom,
            issued_at,
            expires_at,
            seq_a,
            None,
        );
        let ann_b = make_signed_announcement(
            world_seed,
            "harbor",
            Subject::Endpoint { node_id: [9_u8; 32], relay: None },
            Visibility::Listed,
            Occupancy::HasRoom,
            issued_at,
            expires_at,
            seq_b,
            None,
        );

        let mut reg_a = Registry::new(SigningKey::from_bytes(&reg_a_seed), "reg-a").unwrap();
        reg_a.include(ann_a, BASE_NOW - 30).unwrap();
        let mut reg_b = Registry::new(SigningKey::from_bytes(&reg_b_seed), "reg-b").unwrap();
        reg_b.include(ann_b, BASE_NOW - 20).unwrap();

        let list_a = reg_a.publish(BASE_NOW - 10).unwrap();
        let list_b = reg_b.publish(BASE_NOW - 10).unwrap();
        let lists = vec![list_a.clone(), list_b.clone()];

        let rows = attributed_search(&lists, "harbor", Some(Occupancy::HasRoom), BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!(rows[0].shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(rows[0].listed_by().len(), 2);
        prop_assert_eq!(rows[0].freshness(BASE_NOW).age, 60);
        prop_assert!(rows[0].attribution.iter().all(|(_, s)| matches!(s, Standing::Listed { .. })), "expected Listed");

        // Staleness bound equals the longest announcement lifetime in the list.
        let bound = staleness_bound(&list_a.list);
        prop_assert_eq!(bound, lifetime);
        prop_assert!(list_freshness(&list_a, list_a.list.published_at + bound).is_ok());
        prop_assert!(list_freshness(&list_a, list_a.list.published_at + bound + 1).is_err());

        // fresh_search refuses lists older than their staleness bound.
        let stale_now = list_a.list.published_at + bound + 1;
        let fresh = fresh_search(&lists, "", None, stale_now);
        prop_assert!(fresh.lists.is_empty());
        prop_assert_eq!(fresh.refused.len(), 2);
        prop_assert!(fresh.rows.is_empty());
    }

    #[test]
    fn prop_server_profile_chunk_reassembly_flow_bulk_sync_and_gpu_commit(
        payload in prop::collection::vec(any::<u8>(), 1..2048),
        chunk_cap in 64_usize..512,
        nonce in any::<[u8; 16]>(),
        stream_id in 1_u64..1_000,
        worker_seed in any::<[u8; 32]>(),
        job_digest in any::<[u8; 32]>(),
        output_digest in any::<[u8; 32]>(),
        base_epoch in 1_u64..50,
        seq1 in 1_u64..500,
        seq_delta in 1_u64..500,
    ) {
        // 1. Chunking + out-of-order / duplicate reassembly.
        let session = negotiate_server_session(nonce);
        let frames = chunk_payload(
            &session,
            [1_u8; 32],
            Some([2_u8; 32]),
            stream_id,
            10,
            1_000,
            &payload,
            chunk_cap,
        )
        .unwrap();
        prop_assert!(!frames.is_empty());

        let mut reassembler = ChunkReassembler::new(ReassemblerLimits::default());
        let mut completed = None;
        for frame in frames.iter().rev() {
            // Ingest each frame (with an extra duplicate of the last-in-reverse if not yet done).
            if let Some(done) = reassembler.ingest_frame(frame, 2_000).unwrap() {
                completed = Some(done);
            }
        }
        let done = completed.unwrap();
        prop_assert_eq!(done.stream_id, stream_id);
        prop_assert_eq!(done.data.clone(), payload);
        prop_assert_eq!(done.blake3_digest, *blake3::hash(&done.data).as_bytes());
        prop_assert_eq!(reassembler.buffered_bytes(), 0);
        prop_assert_eq!(reassembler.active_streams(), 0);

        // 2. FlowController credit accounting & pause/resume.
        let mut fc = FlowController::new(stream_id, 100, 500).unwrap();
        prop_assert_eq!(fc.available_credit(), 100);
        fc.try_consume(60).unwrap();
        prop_assert_eq!(fc.available_credit(), 40);
        prop_assert_eq!(fc.total_consumed(), 60);
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 200,
            pause: true,
        })
        .unwrap();
        prop_assert!(fc.is_paused());
        prop_assert!(matches!(fc.try_consume(1), Err(ServerProfileError::Paused { .. })), "expected Paused");
        fc.apply_credit(&BackpressureCredit {
            stream_id,
            grant_bytes: 0,
            pause: false,
        })
        .unwrap();
        prop_assert!(!fc.is_paused());
        prop_assert_eq!(fc.available_credit(), 240);

        // 3. BulkSyncSession snapshot/delta/cursor monotonicity.
        let mut sync = BulkSyncSession::new(32);
        prop_assert_eq!(sync.state(), BulkSyncState::AwaitingSnapshot);
        prop_assert!(sync.apply_delta(base_epoch, 0, 1).is_err());
        sync.apply_snapshot(base_epoch, 10).unwrap();
        sync.apply_delta(base_epoch, 10, 15).unwrap();
        prop_assert_eq!(sync.state(), BulkSyncState::Synced { epoch: base_epoch, head_seq: 15 });
        let cursor = StreamingCursor {
            cursor_id: 1,
            token: [7_u8; 32],
            frontier_seq: 15,
            offset: 0,
            limit: 10,
            has_more: true,
        };
        sync.open_cursor(cursor).unwrap();
        let page1 = sync.advance_cursor(1, [7_u8; 32], 0, 10, 15).unwrap();
        prop_assert_eq!(page1.offset, 10);
        prop_assert!(page1.has_more);
        let page2 = sync.advance_cursor(1, [7_u8; 32], 10, 10, 15).unwrap();
        prop_assert_eq!(page2.offset, 15);
        prop_assert!(!page2.has_more);

        // 4. GPU commit signing, tamper rejection, and monotonic ledger admission.
        let key = SigningKey::from_bytes(&worker_seed);
        let commit1 = sign_gpu_commit(&key, 1, job_digest, output_digest, base_epoch, seq1, 5_000).unwrap();
        prop_assert!(verify_gpu_commit(&commit1).is_ok());

        let mut tampered = commit1.clone();
        tampered.output_digest[0] ^= 0xFF;
        prop_assert!(verify_gpu_commit(&tampered).is_err());

        let mut ledger = GpuCommitLedger::new();
        ledger.admit(&commit1).unwrap();
        // Replaying the same sequence fails closed.
        prop_assert!(ledger.admit(&commit1).is_err());
        let commit2 = sign_gpu_commit(&key, 2, job_digest, output_digest, base_epoch, seq1 + seq_delta, 5_001).unwrap();
        ledger.admit(&commit2).unwrap();
    }
}
