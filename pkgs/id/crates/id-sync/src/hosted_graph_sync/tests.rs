#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use anyhow::bail;
use ed25519_dalek::SigningKey;
use id_core::custody::CustodyState;
use serde_json::json;

use crate::bridge::{BridgeLimits, BridgeStore, Head, decode_batch, encode_batch};
use crate::bridge_http::{BridgeHttp, BridgeHttpClient, HttpRequest, HttpResponse};
use crate::hex::hex_encode;
use id_store::event_types::Ingest;
use id_store::range::{Id, Key};

use super::*;

struct MockBridgeHttp {
    online: bool,
    refuse_contains: Option<Vec<u8>>,
    stored_hashes: BTreeSet<String>,
    nonce_counter: u64,
    push_calls: usize,
    pull_calls: usize,
}

impl MockBridgeHttp {
    fn new(online: bool) -> Self {
        Self {
            online,
            refuse_contains: None,
            stored_hashes: BTreeSet::new(),
            nonce_counter: 0,
            push_calls: 0,
            pull_calls: 0,
        }
    }
}

impl BridgeHttp for MockBridgeHttp {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        if !self.online {
            bail!("network offline: hosted bridge unreachable");
        }
        if request.url.ends_with("/v1/bridge/challenge") {
            self.nonce_counter += 1;
            let body = serde_json::to_vec(&json!({
                "nonce": format!("{:032x}", self.nonce_counter),
                "expires_at": "2026-12-20T00:00:00Z"
            }))
            .unwrap();
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body,
            });
        }
        if request.url.ends_with("/v1/bridge/push") {
            self.push_calls += 1;
            let events = decode_batch(&request.body, &BridgeLimits::default()).unwrap();
            let mut outcomes = Vec::with_capacity(events.len());
            for ev in events {
                if let Some(bad) = &self.refuse_contains
                    && ev == *bad
                {
                    outcomes.push(json!({
                        "kind": "refused",
                        "reason": "signature_invalid",
                        "message": "forged event payload"
                    }));
                    continue;
                }
                let id = hex_encode(blake3::hash(&ev).as_bytes());
                if self.stored_hashes.insert(id.clone()) {
                    outcomes.push(json!({
                        "kind": "accepted",
                        "id": id,
                        "released": []
                    }));
                } else {
                    outcomes.push(json!({
                        "kind": "duplicate",
                        "id": id
                    }));
                }
            }
            let body = serde_json::to_vec(&json!({
                "outcomes": outcomes,
                "heads": [{
                    "author": "aa".repeat(32),
                    "next_seq": self.stored_hashes.len() as u64,
                    "head": self.stored_hashes.iter().next_back().cloned()
                }]
            }))
            .unwrap();
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body,
            });
        }
        if request.url.ends_with("/v1/bridge/heads") {
            let body = serde_json::to_vec(&json!({ "heads": [] })).unwrap();
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body,
            });
        }
        if request.url.ends_with("/v1/bridge/pull") {
            self.pull_calls += 1;
            let empty_batch = encode_batch(&[]);
            return Ok(HttpResponse {
                status: 200,
                headers: vec![
                    ("x-bridge-heads".to_owned(), "[]".to_owned()),
                    ("x-bridge-more".to_owned(), "0".to_owned()),
                ],
                body: empty_batch,
            });
        }
        bail!("unexpected mock bridge route: {}", request.url)
    }
}

struct MockBridgeStore {
    entries: Vec<(Key, Id, Vec<u8>)>,
}

impl BridgeStore for MockBridgeStore {
    fn bridge_heads(&self) -> Result<Vec<Head>> {
        Ok(Vec::new())
    }

    fn bridge_sync_entries(&self) -> Result<Vec<(Key, Id)>> {
        Ok(self.entries.iter().map(|(k, id, _)| (*k, *id)).collect())
    }

    fn bridge_event_bytes(&self, id: &Id) -> Result<Option<Vec<u8>>> {
        Ok(self
            .entries
            .iter()
            .find(|(_, entry_id, _)| entry_id == id)
            .map(|(_, _, bytes)| bytes.clone()))
    }

    fn bridge_ingest(&mut self, _batch: &[Vec<u8>], _now_ms: u64) -> Result<Vec<Ingest>> {
        Ok(Vec::new())
    }

    fn bridge_chain_next_seq(&self, _author: &[u8; 32]) -> Result<u64> {
        Ok(0)
    }
}

#[tokio::test]
async fn offline_to_online_sync_advances_verbatim_custody_and_is_idempotent() {
    let key = SigningKey::from_bytes(&[5u8; 32]);
    let client = BridgeHttpClient::new(
        "0123456789abcdef0123456789abcdef",
        key,
        "https://hosted.example",
    );
    let mut coord = HostedGraphSyncCoordinator::new(
        "0123456789abcdef0123456789abcdef",
        "https://hosted.example",
    );

    // 1. Local-first commit -> verbatim `saved`.
    let rec = coord.record_local_commit("ev-001", b"game-move-1".to_vec(), 1_000);
    assert_eq!(rec.state, CustodyState::Saved);
    assert_eq!(rec.wire_state(), "saved");

    // 2. Queue for sync -> verbatim `pending`.
    let rec = coord.queue_for_sync("ev-001", 1_100).unwrap();
    assert_eq!(rec.state, CustodyState::Pending);
    assert_eq!(rec.wire_state(), "pending");

    // 3. Offline sync defers cleanly without losing outbox items.
    let mut mock = MockBridgeHttp::new(false);
    let offline = coord
        .sync_outbox_with_bridge(&client, &mut mock, &BridgeLimits::default(), 1_200)
        .await;
    assert!(offline.offline_deferred);
    assert_eq!(offline.pending_remaining, 1);
    assert_eq!(coord.custody_of("ev-001").unwrap().wire_state(), "pending");

    // 4. Online sync succeeds -> verbatim `accepted`.
    mock.online = true;
    let online = coord
        .sync_outbox_with_bridge(&client, &mut mock, &BridgeLimits::default(), 2_000)
        .await;
    assert!(!online.offline_deferred);
    assert_eq!(online.pushed_events, 1);
    assert_eq!(online.accepted, 1);
    assert_eq!(online.pending_remaining, 0);
    assert_eq!(online.refused, Vec::<String>::new());
    let accepted = coord.custody_of("ev-001").unwrap();
    assert_eq!(accepted.state, CustodyState::Accepted);
    assert_eq!(accepted.wire_state(), "accepted");

    // 5. Idempotent duplicate commit does not downgrade Accepted.
    let again = coord.record_local_commit("ev-001", b"game-move-1".to_vec(), 2_500);
    assert_eq!(again.state, CustodyState::Accepted);

    // 6. Retention commitment advances to verbatim `retained-until`.
    assert!(
        coord
            .record_retention_commitment("ev-001", "hosted.example", 2_000, 2_600)
            .is_none(),
        "expired retention timestamp must fail closed"
    );
    let retained = coord
        .record_retention_commitment("ev-001", "hosted.example", 9_999_000, 2_600)
        .unwrap();
    assert_eq!(retained.state, CustodyState::RetainedUntil);
    assert_eq!(retained.wire_state(), "retained-until");
    assert_eq!(retained.retained_until_ms, Some(9_999_000));

    // JSON wire serialization preserves verbatim hyphenated `retained-until`.
    let serialized = serde_json::to_value(&retained).unwrap();
    assert_eq!(serialized["state"], "retained-until");
}

#[tokio::test]
async fn refused_event_fails_closed_and_never_claims_accepted() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let client = BridgeHttpClient::new(
        "fedcba9876543210fedcba9876543210",
        key,
        "https://hosted.example",
    );
    let mut coord = HostedGraphSyncCoordinator::new(
        "fedcba9876543210fedcba9876543210",
        "https://hosted.example",
    );

    let _ = coord.commit_and_queue("ev-good", b"valid-event".to_vec(), 1_000);
    let _ = coord.commit_and_queue("ev-bad", b"forged-event".to_vec(), 1_001);

    let mut mock = MockBridgeHttp::new(true);
    mock.refuse_contains = Some(b"forged-event".to_vec());

    let outcome = coord
        .sync_outbox_with_bridge(&client, &mut mock, &BridgeLimits::default(), 2_000)
        .await;
    assert_eq!(outcome.accepted, 1);
    assert_eq!(outcome.refused.len(), 1);
    assert!(outcome.refused[0].contains("signature_invalid"));

    assert_eq!(
        coord.custody_of("ev-good").unwrap().state,
        CustodyState::Accepted
    );
    let bad = coord.custody_of("ev-bad").unwrap();
    assert_eq!(bad.state, CustodyState::Saved);
    assert!(bad.last_refusal.is_some());
    // Refused item cannot be promoted to RetainedUntil.
    assert!(
        coord
            .record_retention_commitment("ev-bad", "hosted.example", 9_999, 2_100)
            .is_none()
    );
}

#[test]
fn p2p_frontier_ack_and_backup_manifest_custody_hook() {
    let mut coord = HostedGraphSyncCoordinator::new(
        "00112233445566778899aabbccddeeff",
        "https://hosted.example",
    );

    let _ = coord.commit_and_queue("ev-lan-1", b"lan-turn-1".to_vec(), 500);
    let acked = coord
        .record_p2p_frontier_ack("ev-lan-1", "peer-bob", 4, 600)
        .unwrap();
    assert_eq!(acked.state, CustodyState::Accepted);
    assert_eq!(acked.peer_or_host.as_deref(), Some("peer-bob"));
    assert_eq!(coord.p2p_peer_frontiers().get("peer-bob"), Some(&4));

    let manifest_digest = *blake3::hash(b"idbundle-v2-manifest-01").as_bytes();
    let queued = coord.enqueue_backup_manifest(manifest_digest, 700);
    assert_eq!(queued.kind, TrackedItemKind::BackupManifest);
    assert_eq!(queued.wire_state(), "pending");

    let accepted = coord
        .mark_backup_manifest_accepted(manifest_digest, "central-hosted", 800)
        .unwrap();
    assert_eq!(accepted.wire_state(), "accepted");

    let summary = coord.summary();
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.refused, 0);
}

#[tokio::test]
async fn refused_items_cannot_be_requeued_acked_or_retained_and_retention_is_monotonic() {
    let key = SigningKey::from_bytes(&[19u8; 32]);
    let client = BridgeHttpClient::new(
        "0123456789abcdef0123456789abcdef",
        key,
        "https://hosted.example",
    );
    let mut coord = HostedGraphSyncCoordinator::new(
        "0123456789abcdef0123456789abcdef",
        "https://hosted.example",
    );

    let _ = coord.commit_and_queue("ev-refused", b"bad-payload".to_vec(), 1_000);
    let mut mock = MockBridgeHttp::new(true);
    mock.refuse_contains = Some(b"bad-payload".to_vec());
    let _ = coord
        .sync_outbox_with_bridge(&client, &mut mock, &BridgeLimits::default(), 1_500)
        .await;

    // Refused event stays Saved with last_refusal intact; cannot be re-queued, P2P-acked, or retained.
    assert!(coord.queue_for_sync("ev-refused", 1_600).is_none());
    assert!(
        coord
            .record_p2p_frontier_ack("ev-refused", "peer-z", 9, 1_700)
            .is_none()
    );
    assert!(
        coord
            .record_retention_commitment("ev-refused", "hosted.example", 999_999, 1_800)
            .is_none()
    );
    let refused_rec = coord.custody_of("ev-refused").unwrap();
    assert_eq!(refused_rec.state, CustodyState::Saved);
    assert!(refused_rec.last_refusal.is_some());

    // Saved -> RetainedUntil and Pending -> RetainedUntil must both fail closed without Accepted.
    let _ = coord.record_local_commit("ev-saved", b"local-only".to_vec(), 2_000);
    assert!(
        coord
            .record_retention_commitment("ev-saved", "hosted.example", 100_000, 2_100)
            .is_none()
    );
    let _ = coord.queue_for_sync("ev-saved", 2_200).unwrap();
    assert!(
        coord
            .record_retention_commitment("ev-saved", "hosted.example", 100_000, 2_300)
            .is_none()
    );

    // Once Accepted, retention commitment succeeds and refuses expiry downgrade.
    let _ = coord
        .record_p2p_frontier_ack("ev-saved", "peer-a", 1, 2_400)
        .unwrap();
    let r1 = coord
        .record_retention_commitment("ev-saved", "hosted.example", 100_000, 2_500)
        .unwrap();
    assert_eq!(r1.retained_until_ms, Some(100_000));
    assert!(
        coord
            .record_retention_commitment("ev-saved", "hosted.example", 5_000, 2_600)
            .is_none(),
        "retention expiry downgrade must fail closed"
    );
    assert_eq!(
        coord.custody_of("ev-saved").unwrap().retained_until_ms,
        Some(100_000)
    );
    // Extending retention monotonically succeeds.
    let r2 = coord
        .record_retention_commitment("ev-saved", "hosted.example", 200_000, 2_700)
        .unwrap();
    assert_eq!(r2.retained_until_ms, Some(200_000));
}

#[tokio::test]
async fn sync_store_with_bridge_honors_push_pull_and_both_directions() {
    use std::sync::{Arc, Mutex};

    use crate::admission::BridgeBatchAdmission;
    use crate::federation::slices::b02_key_revocation::RevocationRegistry;

    let key = SigningKey::from_bytes(&[23u8; 32]);
    let binding = "0123456789abcdef0123456789abcdef";
    let admission = Arc::new(BridgeBatchAdmission::memory(
        binding,
        Arc::new(Mutex::new(RevocationRegistry::new())),
    ));
    let client =
        BridgeHttpClient::new(binding, key, "https://hosted.example").with_admission(admission);
    let mut coord = HostedGraphSyncCoordinator::new(binding, "https://hosted.example");
    let mut store = MockBridgeStore {
        entries: vec![([1u8; 72], [2u8; 32], b"local-event-bytes".to_vec())],
    };

    // Pull-only must issue ZERO push requests.
    let mut mock_pull = MockBridgeHttp::new(true);
    let pull_out = coord
        .sync_store_with_bridge(
            &client,
            &mut mock_pull,
            &mut store,
            SyncDirection::Pull,
            3_000,
        )
        .await
        .unwrap();
    assert_eq!(mock_pull.push_calls, 0);
    assert_eq!(mock_pull.pull_calls, 1);
    assert_eq!(pull_out.pushed_events, 0);

    // Push-only must issue ZERO pull requests.
    let mut mock_push = MockBridgeHttp::new(true);
    let push_out = coord
        .sync_store_with_bridge(
            &client,
            &mut mock_push,
            &mut store,
            SyncDirection::Push,
            3_100,
        )
        .await
        .unwrap();
    assert_eq!(mock_push.push_calls, 1);
    assert_eq!(mock_push.pull_calls, 0);
    assert_eq!(push_out.pushed_events, 1);

    // Both executes push and pull.
    let mut mock_both = MockBridgeHttp::new(true);
    let _ = coord
        .sync_store_with_bridge(
            &client,
            &mut mock_both,
            &mut store,
            SyncDirection::Both,
            3_200,
        )
        .await
        .unwrap();
    assert_eq!(mock_both.push_calls, 1);
    assert_eq!(mock_both.pull_calls, 1);
}

#[tokio::test]
async fn cross_kind_custody_isolation_refusal_preservation_and_retained_monotonicity() {
    let key = SigningKey::from_bytes(&[31u8; 32]);
    let binding = "0123456789abcdef0123456789abcdef";
    let client = BridgeHttpClient::new(binding, key, "https://hosted.example");
    let mut coord = HostedGraphSyncCoordinator::new(binding, "https://hosted.example");

    // (a) Unrefused GraphEvent with a 32-byte hex digest cannot be accepted via
    // mark_backup_manifest_accepted or queried via custody_of_manifest.
    let unrefused_digest = [0x11u8; 32];
    let unrefused_id = hex_encode(&unrefused_digest);
    let queued_ev = coord.commit_and_queue(unrefused_id.clone(), b"valid-turn".to_vec(), 1_000);
    assert_eq!(queued_ev.kind, TrackedItemKind::GraphEvent);
    assert_eq!(queued_ev.state, CustodyState::Pending);
    assert!(coord.custody_of_manifest(&unrefused_digest).is_none());
    assert!(
        coord
            .mark_backup_manifest_accepted(unrefused_digest, "evil-host", 1_100)
            .is_none(),
        "mark_backup_manifest_accepted must refuse GraphEvent records"
    );
    let still_pending = coord.custody_of(&unrefused_id).unwrap();
    assert_eq!(still_pending.kind, TrackedItemKind::GraphEvent);
    assert_eq!(still_pending.state, CustodyState::Pending);
    assert_eq!(still_pending.peer_or_host, None);
    assert_eq!(coord.pending_count(), 1);

    // (b) Bridge-refused GraphEvent with a 32-byte hex digest fails closed on
    // mark_backup_manifest_accepted, enqueue_backup_manifest, and retention.
    let forged_digest = [0x42u8; 32];
    let forged_id = hex_encode(&forged_digest);
    let _ = coord.commit_and_queue(forged_id.clone(), b"forged-event".to_vec(), 1_200);
    let mut mock = MockBridgeHttp::new(true);
    mock.refuse_contains = Some(b"forged-event".to_vec());
    let sync_out = coord
        .sync_outbox_with_bridge(&client, &mut mock, &BridgeLimits::default(), 1_500)
        .await;
    assert_eq!(sync_out.accepted, 1);
    assert_eq!(sync_out.refused.len(), 1);
    assert_eq!(coord.pending_count(), 0);

    assert!(
        coord
            .mark_backup_manifest_accepted(forged_digest, "evil-host", 1_900)
            .is_none(),
        "F-NEW-1: refused GraphEvent must not be accepted via backup manifest hook"
    );
    let refused_after_mark = coord.custody_of(&forged_id).unwrap();
    assert_eq!(refused_after_mark.kind, TrackedItemKind::GraphEvent);
    assert_eq!(refused_after_mark.state, CustodyState::Saved);
    assert!(refused_after_mark.last_refusal.is_some());
    assert!(
        coord
            .record_retention_commitment(&forged_id, "evil-host", 99_999, 1_950)
            .is_none(),
        "refused GraphEvent must still fail closed on retention commitment"
    );

    // (c) enqueue_backup_manifest on an existing refused GraphEvent digest must NOT
    // clobber kind/state/last_refusal or re-enter the outbox.
    let clobber_attempt = coord.enqueue_backup_manifest(forged_digest, 2_000);
    assert_eq!(clobber_attempt.kind, TrackedItemKind::GraphEvent);
    assert_eq!(clobber_attempt.state, CustodyState::Saved);
    assert!(clobber_attempt.last_refusal.is_some());
    assert_eq!(coord.pending_count(), 0);
    assert!(coord.custody_of_manifest(&forged_digest).is_none());
    assert!(
        coord
            .mark_backup_manifest_accepted(forged_digest, "evil-host", 2_050)
            .is_none()
    );
    assert!(
        coord
            .record_retention_commitment(&forged_id, "evil-host", 99_999, 2_060)
            .is_none()
    );

    // Reverse cross-kind isolation: BackupManifest cannot be clobbered by GraphEvent APIs.
    let manifest_digest = [0x77u8; 32];
    let manifest_id = hex_encode(&manifest_digest);
    let queued_manifest = coord.enqueue_backup_manifest(manifest_digest, 2_100);
    assert_eq!(queued_manifest.kind, TrackedItemKind::BackupManifest);
    assert_eq!(queued_manifest.state, CustodyState::Pending);
    assert_eq!(
        coord.custody_of_manifest(&manifest_digest).unwrap().kind,
        TrackedItemKind::BackupManifest
    );

    let event_clobber = coord.commit_and_queue(manifest_id.clone(), b"spoof-ev".to_vec(), 2_150);
    assert_eq!(event_clobber.kind, TrackedItemKind::BackupManifest);
    assert_eq!(event_clobber.state, CustodyState::Pending);
    assert_eq!(event_clobber.updated_at_ms, 2_100);
    assert_eq!(coord.outbox[&manifest_id].queued_at_ms, 2_100);
    assert_eq!(coord.outbox[&manifest_id].event_bytes, None);
    assert!(coord.queue_for_sync(&manifest_id, 2_160).is_none());
    assert_eq!(coord.outbox[&manifest_id].queued_at_ms, 2_100);
    assert!(
        coord
            .record_p2p_frontier_ack(&manifest_id, "peer-spoof", 99, 2_170)
            .is_none(),
        "P2P graph event ack must fail closed on BackupManifest"
    );
    assert!(!coord.p2p_peer_frontiers().contains_key("peer-spoof"));
    assert_eq!(
        coord.custody_of(&manifest_id).unwrap().state,
        CustodyState::Pending
    );

    // sync_store_with_bridge push with colliding IDs must NOT promote a BackupManifest
    // or a refused GraphEvent to Accepted or drop the BackupManifest from the outbox.
    let mut colliding_store = MockBridgeStore {
        entries: vec![
            (
                [1u8; 72],
                manifest_digest,
                b"colliding-manifest-ev".to_vec(),
            ),
            ([2u8; 72], forged_digest, b"colliding-refused-ev".to_vec()),
        ],
    };
    let mut clean_mock = MockBridgeHttp::new(true);
    let _ = coord
        .sync_store_with_bridge(
            &client,
            &mut clean_mock,
            &mut colliding_store,
            SyncDirection::Push,
            2_180,
        )
        .await
        .unwrap();
    assert_eq!(
        coord.custody_of(&manifest_id).unwrap().state,
        CustodyState::Pending
    );
    assert!(coord.outbox.contains_key(&manifest_id));
    let still_refused = coord.custody_of(&forged_id).unwrap();
    assert_eq!(still_refused.state, CustodyState::Saved);
    assert!(still_refused.last_refusal.is_some());

    // (d) mark_backup_manifest_accepted on a BackupManifest already in RetainedUntil
    // must NOT downgrade RetainedUntil -> Accepted.
    let accepted_manifest = coord
        .mark_backup_manifest_accepted(manifest_digest, "central-hosted", 2_200)
        .unwrap();
    assert_eq!(accepted_manifest.state, CustodyState::Accepted);
    let retained_manifest = coord
        .record_retention_commitment(&manifest_id, "central-hosted", 500_000, 2_300)
        .unwrap();
    assert_eq!(retained_manifest.state, CustodyState::RetainedUntil);
    assert_eq!(retained_manifest.retained_until_ms, Some(500_000));

    let reaccepted = coord
        .mark_backup_manifest_accepted(manifest_digest, "other-host", 2_400)
        .unwrap();
    assert_eq!(reaccepted.state, CustodyState::RetainedUntil);
    assert_eq!(reaccepted.retained_until_ms, Some(500_000));
    assert_eq!(reaccepted.peer_or_host.as_deref(), Some("central-hosted"));

    // A BackupManifest carrying a recorded refusal must also fail closed on
    // mark_backup_manifest_accepted.
    let refused_manifest = [0x88u8; 32];
    let refused_manifest_id = hex_encode(&refused_manifest);
    let _ = coord.enqueue_backup_manifest(refused_manifest, 2_500);
    coord
        .records
        .get_mut(&refused_manifest_id)
        .unwrap()
        .last_refusal = Some("manifest_corrupt: digest mismatch".to_owned());
    assert!(
        coord
            .mark_backup_manifest_accepted(refused_manifest, "central-hosted", 2_600)
            .is_none(),
        "refused BackupManifest must fail closed on mark_backup_manifest_accepted"
    );
    let refused_m_rec = coord.custody_of_manifest(&refused_manifest).unwrap();
    assert_eq!(refused_m_rec.state, CustodyState::Pending);
    assert!(refused_m_rec.last_refusal.is_some());
}

#[test]
fn record_retention_commitment_for_kind_enforces_kind_and_monotonicity() {
    let mut coord = HostedGraphSyncCoordinator::new(
        "0123456789abcdef0123456789abcdef",
        "https://hosted.example",
    );

    // Unknown item fails closed.
    assert!(
        coord
            .record_retention_commitment_for_kind(
                "missing-item",
                TrackedItemKind::GraphEvent,
                "hosted.example",
                500_000,
                1_000,
            )
            .is_none()
    );

    // Accepted GraphEvent: BackupManifest retention MUST fail closed with zero mutation.
    let ev_digest = [0x33u8; 32];
    let ev_id = hex_encode(&ev_digest);
    let _ = coord.commit_and_queue(ev_id.clone(), b"graph-payload".to_vec(), 1_000);
    // Pending GraphEvent fails closed even with matching expected_kind.
    assert!(
        coord
            .record_retention_commitment_for_kind(
                &ev_id,
                TrackedItemKind::GraphEvent,
                "hosted.example",
                500_000,
                1_100,
            )
            .is_none()
    );
    let ev_accepted = coord
        .record_p2p_frontier_ack(&ev_id, "p2p-peer-1", 1, 1_200)
        .unwrap();
    assert_eq!(ev_accepted.state, CustodyState::Accepted);

    assert!(
        coord
            .record_retention_commitment_for_kind(
                &ev_id,
                TrackedItemKind::BackupManifest,
                "rogue-backup-host",
                500_000,
                1_300,
            )
            .is_none(),
        "BackupManifest retention must be rejected on an Accepted GraphEvent"
    );
    let ev_after_wrong_kind = coord.custody_of(&ev_id).unwrap();
    assert_eq!(ev_after_wrong_kind.kind, TrackedItemKind::GraphEvent);
    assert_eq!(ev_after_wrong_kind.state, CustodyState::Accepted);
    assert_eq!(
        ev_after_wrong_kind.peer_or_host.as_deref(),
        Some("p2p-peer-1")
    );
    assert_eq!(ev_after_wrong_kind.retained_until_ms, None);
    assert_eq!(ev_after_wrong_kind.updated_at_ms, 1_200);

    // Matching kind succeeds, preserves non-future / downgrade refusal, and allows monotonic extension.
    assert!(
        coord
            .record_retention_commitment_for_kind(
                &ev_id,
                TrackedItemKind::GraphEvent,
                "hosted.example",
                1_400,
                1_400,
            )
            .is_none(),
        "non-future retention timestamp must fail closed"
    );
    let ev_retained = coord
        .record_retention_commitment_for_kind(
            &ev_id,
            TrackedItemKind::GraphEvent,
            "hosted.example",
            500_000,
            1_400,
        )
        .unwrap();
    assert_eq!(ev_retained.kind, TrackedItemKind::GraphEvent);
    assert_eq!(ev_retained.state, CustodyState::RetainedUntil);
    assert_eq!(ev_retained.retained_until_ms, Some(500_000));
    assert_eq!(ev_retained.peer_or_host.as_deref(), Some("hosted.example"));

    assert!(
        coord
            .record_retention_commitment_for_kind(
                &ev_id,
                TrackedItemKind::GraphEvent,
                "hosted.example",
                400_000,
                1_500,
            )
            .is_none(),
        "retention expiry downgrade must fail closed"
    );
    assert!(
        coord
            .record_retention_commitment_for_kind(
                &ev_id,
                TrackedItemKind::BackupManifest,
                "rogue-backup-host",
                900_000,
                1_550,
            )
            .is_none(),
        "wrong kind must also fail closed on an already RetainedUntil GraphEvent"
    );
    let ev_extended = coord
        .record_retention_commitment_for_kind(
            &ev_id,
            TrackedItemKind::GraphEvent,
            "hosted-ext.example",
            800_000,
            1_600,
        )
        .unwrap();
    assert_eq!(ev_extended.retained_until_ms, Some(800_000));
    assert_eq!(
        ev_extended.peer_or_host.as_deref(),
        Some("hosted-ext.example")
    );

    // Accepted BackupManifest: GraphEvent retention MUST fail closed with zero mutation.
    let manifest_digest = [0x44u8; 32];
    let manifest_id = hex_encode(&manifest_digest);
    let _ = coord.enqueue_backup_manifest(manifest_digest, 2_000);
    let m_accepted = coord
        .mark_backup_manifest_accepted(manifest_digest, "backup-host-1", 2_100)
        .unwrap();
    assert_eq!(m_accepted.state, CustodyState::Accepted);

    assert!(
        coord
            .record_retention_commitment_for_kind(
                &manifest_id,
                TrackedItemKind::GraphEvent,
                "rogue-p2p",
                600_000,
                2_200,
            )
            .is_none(),
        "GraphEvent retention must be rejected on an Accepted BackupManifest"
    );
    let m_after_wrong_kind = coord.custody_of(&manifest_id).unwrap();
    assert_eq!(m_after_wrong_kind.kind, TrackedItemKind::BackupManifest);
    assert_eq!(m_after_wrong_kind.state, CustodyState::Accepted);
    assert_eq!(
        m_after_wrong_kind.peer_or_host.as_deref(),
        Some("backup-host-1")
    );
    assert_eq!(m_after_wrong_kind.retained_until_ms, None);
    assert_eq!(m_after_wrong_kind.updated_at_ms, 2_100);

    // Matching kind succeeds on BackupManifest, and wrong kind fails closed on extension.
    let m_retained = coord
        .record_retention_commitment_for_kind(
            &manifest_id,
            TrackedItemKind::BackupManifest,
            "backup-host-1",
            600_000,
            2_300,
        )
        .unwrap();
    assert_eq!(m_retained.kind, TrackedItemKind::BackupManifest);
    assert_eq!(m_retained.state, CustodyState::RetainedUntil);
    assert_eq!(m_retained.retained_until_ms, Some(600_000));
    assert!(
        coord
            .record_retention_commitment_for_kind(
                &manifest_id,
                TrackedItemKind::GraphEvent,
                "rogue-p2p",
                900_000,
                2_400,
            )
            .is_none()
    );
    let m_extended = coord
        .record_retention_commitment_for_kind(
            &manifest_id,
            TrackedItemKind::BackupManifest,
            "backup-host-2",
            950_000,
            2_500,
        )
        .unwrap();
    assert_eq!(m_extended.retained_until_ms, Some(950_000));
    assert_eq!(m_extended.peer_or_host.as_deref(), Some("backup-host-2"));

    // Refused item fails closed even with matching kind.
    let refused_id = hex_encode(&[0x55u8; 32]);
    let _ = coord.commit_and_queue(refused_id.clone(), b"bad".to_vec(), 3_000);
    let _ = coord
        .record_p2p_frontier_ack(&refused_id, "p2p-1", 2, 3_100)
        .unwrap();
    coord.records.get_mut(&refused_id).unwrap().last_refusal = Some("refused: forged".to_owned());
    assert!(
        coord
            .record_retention_commitment_for_kind(
                &refused_id,
                TrackedItemKind::GraphEvent,
                "hosted.example",
                999_999,
                3_200,
            )
            .is_none(),
        "refused item must fail closed on record_retention_commitment_for_kind"
    );
}
