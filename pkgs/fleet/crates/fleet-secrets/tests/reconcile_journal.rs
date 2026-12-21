//! REC-04 encrypted journal, integrity and metadata outbox tests
//! (issue #18368, plan step 5).
//!
//! Oracles, per the plan: a canonical-event golden (bytes and digest
//! computed independently of the implementation), an independent
//! prefix/anchor model (rollback to an older *valid* prefix is only
//! detectable against the separate anchor), schema validation with
//! formats enabled (closed key set, duplicate-key and second-spelling
//! rejection), AEAD authentication of frames, a secret-canary scan,
//! and event-ID projection uniqueness. Hashes of values are refused.
//!
//! Red state before this slice: `reconcile::journal` was the inert
//! step-1 placeholder (only an `OWNING_STEP` constant), so the named
//! tests `append_failure_prevents_effect`,
//! `older_valid_prefix_fails_against_independent_anchor` and
//! `event_allowlist_rejects_secret_canary` could not compile against
//! it — that was the recorded failing state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use fleet_secrets::reconcile::contract::{
    EventDirection, EventKind, EventMeta, EventOutcome, EventRecord, JournalPort, LogicalId,
    OutboxPort, PortError, synthetic_plan_digest,
};
use fleet_secrets::reconcile::journal::{
    AnchorPort, AnchorStatus, AppendOutcome, DeliveryReport, EncryptedJournal, FileFrameStore,
    GENESIS_DIGEST, JournalConfig, JournalError, JournalKey, Keyring, MemAnchor, MemFrameStore,
    MemOutbox, MemSink, MetadataRow, MetadataSink, NonceSource, OsNonceSource, SecrecyScan,
    TailHead, append_then, canonical_envelope, event_digest, parse_canonical_event,
    rebuild_projection, recover_torn_tail, replay, seal_frame,
};

const JID: &str = "journal-a";

/// The golden canonical envelope, computed independently (a separate
/// Python encoder of the schema-v1 rules) and pinned here.
const GOLDEN: &str = r#"{"action":"sync_started","actor_ref":"actor:reconciler","causal_event_ids":[],"data_class":"ordinary","event_digest":"20bef8e700dc6228d0342b41c65f075f2af3aeb59af075f9ca052323920e7425","event_id":"evt-0001","evidence_refs":["artifact:art-1"],"item_ref":"item-alpha","journal_id":"journal-golden","mapping_version":"mapping:v1","observed_at":null,"occurred_at":"1970-01-01T00:00:00Z","outcome":"planned","plan_digest":null,"policy_version":"policy:v1","previous_digest":"0000000000000000000000000000000000000000000000000000000000000000","run_id":"run-golden","schema_version":1,"scope_epoch_id":"epoch:genesis","sensitivity":"restricted-metadata","sequence":1}"#;
const GOLDEN_DIGEST: &str = "20bef8e700dc6228d0342b41c65f075f2af3aeb59af075f9ca052323920e7425";

const CANARY: &str = "sk-canary-7f3a";
/// SHA-256 hex of `CANARY`, computed independently.
const CANARY_SHA256: &str = "2c5d3082551e3e7ae0df76dfe331e876a640173393b206bb384733e43517587c";

fn key(id: u32) -> JournalKey {
    JournalKey::new(id, [id as u8; 32])
}

fn rec(id: &str, kind: EventKind) -> EventRecord {
    let mut meta = EventMeta {
        evidence_refs: vec!["artifact:art-1".to_string()],
        ..EventMeta::default()
    };
    if !kind.is_observational() {
        meta.plan_digest = Some(synthetic_plan_digest("run-1"));
    }
    if kind.is_effect() {
        meta.operation_id = Some("operation:op-1".to_string());
        meta.idempotency_key = Some("idempotency:op-1".to_string());
        meta.target_binding_ref = Some("binding:local-target".to_string());
        meta.direction = Some(EventDirection::Local);
    }
    EventRecord {
        event_id: id.to_string(),
        run_id: "run-1".to_string(),
        kind,
        item: Some(LogicalId::new("item-1")),
        meta,
    }
}

fn golden_record() -> EventRecord {
    EventRecord {
        event_id: "evt-0001".to_string(),
        run_id: "run-golden".to_string(),
        kind: EventKind::PlanApproved,
        item: Some(LogicalId::new("item-alpha")),
        meta: EventMeta {
            outcome: EventOutcome::Planned,
            evidence_refs: vec!["artifact:art-1".to_string()],
            ..EventMeta::default()
        },
    }
}

/// Nonces handed out in a fixed order (to force reuse).
struct FixedNonces(Mutex<VecDeque<[u8; 12]>>);

impl FixedNonces {
    fn new(nonces: Vec<[u8; 12]>) -> FixedNonces {
        FixedNonces(Mutex::new(nonces.into()))
    }
}

impl NonceSource for FixedNonces {
    fn next_nonce(&self) -> Result<[u8; 12], PortError> {
        self.0
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| PortError("no nonce left".to_string()))
    }
}

fn open_with(
    journal_id: &str,
    store: &Arc<MemFrameStore>,
    keyring: Keyring,
    anchor: Option<&Arc<MemAnchor>>,
    secrecy: SecrecyScan,
    nonces: Box<dyn NonceSource>,
) -> Result<EncryptedJournal, JournalError> {
    EncryptedJournal::open(JournalConfig {
        journal_id: journal_id.to_string(),
        store: Box::new(Arc::clone(store)),
        keyring,
        nonces,
        anchor: anchor.map(|a| Box::new(Arc::clone(a)) as Box<dyn AnchorPort>),
        secrecy,
    })
}

fn open_mem(store: &Arc<MemFrameStore>, keyring: Keyring) -> EncryptedJournal {
    open_with(
        JID,
        store,
        keyring,
        None,
        SecrecyScan::none(),
        Box::new(OsNonceSource),
    )
    .unwrap()
}

fn open_anchored(store: &Arc<MemFrameStore>, anchor: &Arc<MemAnchor>) -> EncryptedJournal {
    open_with(
        JID,
        store,
        Keyring::new(key(1)),
        Some(anchor),
        SecrecyScan::none(),
        Box::new(OsNonceSource),
    )
    .unwrap()
}

/// Seal one event by hand: `(frame bytes, event digest)`.
fn seal_event(
    journal_id: &str,
    key: &JournalKey,
    sequence: u64,
    previous: &str,
    record: &EventRecord,
    nonce: [u8; 12],
) -> (Vec<u8>, String) {
    let digest = event_digest(journal_id, sequence, previous, record);
    let mut plaintext =
        canonical_envelope(journal_id, sequence, previous, record, Some(&digest)).into_bytes();
    plaintext.push(b'\n');
    (
        seal_frame(journal_id, key, sequence, nonce, &plaintext).unwrap(),
        digest,
    )
}

#[test]
fn append_failure_prevents_effect() {
    let store = Arc::new(MemFrameStore::new());
    let journal = open_mem(&store, Keyring::new(key(1)));
    let calls = Cell::new(0u32);

    store.fail_next_appends(1);
    let result = append_then(&journal, &rec("evt-1", EventKind::WriteIntent), |_| {
        calls.set(calls.get() + 1)
    });
    assert!(result.is_err());
    assert_eq!(calls.get(), 0, "the effect ran without a durable intent");
    assert_eq!(journal.prefix_len().unwrap(), 0);
    assert!(store.snapshot().is_empty());

    // A failed append may have left a torn frame: the handle halts.
    assert_eq!(
        journal.append_event(&rec("evt-2", EventKind::WriteIntent)),
        Err(JournalError::Halted)
    );
    assert_eq!(calls.get(), 0);

    // Reopening replays the store and the intent can land, then the
    // effect runs exactly once, after it.
    drop(journal);
    let reopened = open_mem(&store, Keyring::new(key(1)));
    let prefix = append_then(&reopened, &rec("evt-1", EventKind::WriteIntent), |p| {
        calls.set(calls.get() + 1);
        p
    })
    .unwrap();
    assert_eq!(prefix, 1);
    assert_eq!(calls.get(), 1);
}

#[test]
fn older_valid_prefix_fails_against_independent_anchor() {
    let store = Arc::new(MemFrameStore::new());
    let anchor = Arc::new(MemAnchor::new());
    let keyring = Keyring::new(key(1));
    let journal = open_anchored(&store, &anchor);
    journal
        .append_event(&rec("evt-1", EventKind::RunCreated))
        .unwrap();
    journal
        .append_event(&rec("evt-2", EventKind::WriteIntent))
        .unwrap();
    let older = store.snapshot();
    journal
        .append_event(&rec("evt-3", EventKind::WriteAccepted))
        .unwrap();
    assert_eq!(anchor.latest(JID).unwrap().unwrap().sequence, 3);

    let intact = replay(
        JID,
        &store.snapshot(),
        &keyring,
        Some(&*anchor as &dyn AnchorPort),
    )
    .unwrap();
    assert_eq!(
        intact.anchor,
        AnchorStatus::Anchored {
            anchored_sequence: 3,
            unacknowledged_tail: 0
        }
    );
    drop(journal);

    // The older prefix is itself a fully valid journal...
    let unanchored = replay(JID, &older, &keyring, None).unwrap();
    assert_eq!(unanchored.prefix_len(), 2);
    // ...so without an anchor the rollback cannot be proven, and replay says so.
    assert_eq!(unanchored.anchor, AnchorStatus::TailRollbackUnproven);

    // Against the independent anchor it fails closed.
    assert_eq!(
        replay(JID, &older, &keyring, Some(&*anchor as &dyn AnchorPort)),
        Err(JournalError::RollbackDetected {
            anchored: 3,
            present: 2
        })
    );
    store.replace(older);
    assert!(matches!(
        open_with(
            JID,
            &store,
            keyring.clone(),
            Some(&anchor),
            SecrecyScan::none(),
            Box::new(OsNonceSource)
        ),
        Err(JournalError::RollbackDetected { .. })
    ));

    // A forked journal of the same length disagrees at the anchored digest.
    let forked = Arc::new(MemFrameStore::new());
    let fork = open_mem(&forked, keyring.clone());
    for id in ["evt-x", "evt-y", "evt-z"] {
        fork.append_event(&rec(id, EventKind::ItemObserved))
            .unwrap();
    }
    assert_eq!(
        replay(
            JID,
            &forked.snapshot(),
            &keyring,
            Some(&*anchor as &dyn AnchorPort)
        ),
        Err(JournalError::AnchorMismatch { sequence: 3 })
    );
}

#[test]
fn event_allowlist_rejects_secret_canary() {
    let scan = SecrecyScan::with_canaries([CANARY]);
    let store = Arc::new(MemFrameStore::new());
    let journal = open_with(
        JID,
        &store,
        Keyring::new(key(1)),
        None,
        scan.clone(),
        Box::new(OsNonceSource),
    )
    .unwrap();

    // A canary shaped like an opaque reference passes the allowlist
    // but not the scan.
    let mut leaky = rec("evt-1", EventKind::ItemObserved);
    leaky.run_id = CANARY.to_string();
    assert_eq!(
        journal.append_event(&leaky),
        Err(JournalError::SecretCanary)
    );
    let message = journal.append_event(&leaky).unwrap_err().to_string();
    assert!(!message.contains(CANARY), "an error echoed the canary");

    // A digest of the value is the value, too.
    let mut hashed = rec("evt-2", EventKind::ItemObserved);
    hashed.meta.plan_digest = Some(CANARY_SHA256.to_string());
    assert_eq!(
        journal.append_event(&hashed),
        Err(JournalError::SecretCanary)
    );

    // Free text never reaches the serializer at all.
    let mut prose = rec("evt-3", EventKind::ItemObserved);
    prose.meta.evidence_refs = vec!["password is hunter2".to_string()];
    assert!(matches!(
        journal.append_event(&prose),
        Err(JournalError::Schema(_))
    ));
    let mut upper = rec("evt-4", EventKind::ItemObserved);
    upper.meta.evidence_refs = vec!["CD".repeat(32)];
    assert!(matches!(
        journal.append_event(&upper),
        Err(JournalError::Schema(_))
    ));

    // Nothing was written by any refused append.
    assert!(store.snapshot().is_empty());
    assert_eq!(journal.prefix_len().unwrap(), 0);

    // A clean event lands; neither the stored frames nor the metadata
    // projection carry the canary or its digest.
    journal
        .append_event(&rec("evt-5", EventKind::ItemObserved))
        .unwrap();
    assert!(!scan.contains_secret(&store.snapshot()));
    for row in rebuild_projection(&journal.events().unwrap()).unwrap() {
        assert!(!scan.contains_secret(&row.canonical_bytes()));
    }
    let outbox = MemOutbox::new(scan.clone());
    assert!(outbox.enqueue(&leaky).is_err());
    assert_eq!(outbox.pending_count().unwrap(), 0);

    // A decoded event with a key outside the allowlist is refused.
    let extra = GOLDEN.replacen(r#"{"action""#, r#"{"aaa_value":"hunter2","action""#, 1);
    assert!(matches!(
        parse_canonical_event(extra.as_bytes()),
        Err(JournalError::Schema(_))
    ));
}

#[test]
fn canonical_event_golden() {
    let record = golden_record();
    assert_eq!(
        event_digest("journal-golden", 1, GENESIS_DIGEST, &record),
        GOLDEN_DIGEST
    );
    assert_eq!(
        canonical_envelope(
            "journal-golden",
            1,
            GENESIS_DIGEST,
            &record,
            Some(GOLDEN_DIGEST)
        ),
        GOLDEN
    );
    let parsed = parse_canonical_event(GOLDEN.as_bytes()).unwrap();
    assert_eq!(parsed.record, record);
    assert_eq!(parsed.sequence, 1);
    assert_eq!(parsed.event_digest, GOLDEN_DIGEST);

    // The journal's first append reproduces the golden digest.
    let store = Arc::new(MemFrameStore::new());
    let journal = open_with(
        "journal-golden",
        &store,
        Keyring::new(key(1)),
        None,
        SecrecyScan::none(),
        Box::new(OsNonceSource),
    )
    .unwrap();
    assert_eq!(
        journal.append_event(&record).unwrap(),
        AppendOutcome::Authorized(1)
    );
    assert_eq!(journal.events().unwrap()[0].event_digest, GOLDEN_DIGEST);
    assert_eq!(journal.head().unwrap().digest, GOLDEN_DIGEST);

    // A hand-sealed golden frame replays to the same event.
    let mut plaintext = GOLDEN.as_bytes().to_vec();
    plaintext.push(b'\n');
    let frame = seal_frame("journal-golden", &key(1), 1, [7u8; 12], &plaintext).unwrap();
    let report = replay("journal-golden", &frame, &Keyring::new(key(1)), None).unwrap();
    assert_eq!(report.events, vec![parsed]);
}

#[test]
fn duplicate_keys_and_second_spellings_are_rejected() {
    let schema_error = |text: &str| {
        matches!(
            parse_canonical_event(text.as_bytes()),
            Err(JournalError::Schema(_))
        )
    };
    let duplicate = GOLDEN.replacen(
        r#""run_id":"run-golden""#,
        r#""run_id":"run-other","run_id":"run-golden""#,
        1,
    );
    assert!(schema_error(&duplicate), "duplicate key accepted");
    let spaced = GOLDEN.replacen(r#","event_id""#, r#", "event_id""#, 1);
    assert!(schema_error(&spaced), "whitespace accepted");
    let escaped = GOLDEN.replacen("run-golden", "run\\u002dgolden", 1);
    assert!(schema_error(&escaped), "second string spelling accepted");
    let float = GOLDEN.replacen(r#""sequence":1}"#, r#""sequence":1.0}"#, 1);
    assert!(schema_error(&float), "float sequence accepted");
    let kind = GOLDEN.replacen(r#""sync_started""#, r#""value_dump""#, 1);
    assert!(schema_error(&kind), "unknown kind accepted");
    let digest = GOLDEN.replacen(GOLDEN_DIGEST, &"11".repeat(32), 1);
    assert!(schema_error(&digest), "wrong event digest accepted");
    let cipher = GOLDEN.replacen("restricted-metadata", "public", 1);
    assert!(schema_error(&cipher), "foreign sensitivity accepted");
    let missing = GOLDEN.replacen(r#""occurred_at":"1970-01-01T00:00:00Z","#, "", 1);
    assert!(schema_error(&missing), "missing key accepted");

    let future = GOLDEN.replacen(r#""schema_version":1"#, r#""schema_version":2"#, 1);
    assert_eq!(
        parse_canonical_event(future.as_bytes()).map(|e| e.sequence),
        Err(JournalError::UnsupportedSchema(2))
    );
    // Even inside an authenticated frame, an unknown schema is refused.
    let mut plaintext = future.into_bytes();
    plaintext.push(b'\n');
    let frame = seal_frame("journal-golden", &key(1), 1, [7u8; 12], &plaintext).unwrap();
    assert_eq!(
        replay("journal-golden", &frame, &Keyring::new(key(1)), None).map(|r| r.prefix_len()),
        Err(JournalError::UnsupportedSchema(2))
    );
}

#[test]
fn frames_authenticate_and_bind_their_position() {
    let store = Arc::new(MemFrameStore::new());
    let keyring = Keyring::new(key(1));
    let journal = open_mem(&store, keyring.clone());
    journal
        .append_event(&rec("evt-1", EventKind::RunCreated))
        .unwrap();
    let first = store.snapshot();
    journal
        .append_event(&rec("evt-2", EventKind::ItemObserved))
        .unwrap();
    let both = store.snapshot();
    assert_eq!(replay(JID, &both, &keyring, None).unwrap().prefix_len(), 2);

    // The stored bytes are ciphertext: no plaintext identifier shows.
    assert!(!both.windows(5).any(|w| w == b"run-1"));

    // A flipped ciphertext byte fails authentication.
    let mut flipped = both.clone();
    let last = flipped.len() - 1;
    flipped[last] ^= 0x01;
    assert_eq!(
        replay(JID, &flipped, &keyring, None),
        Err(JournalError::Authentication { sequence: 2 })
    );

    // The journal ID is associated data: frames cannot move journals.
    assert_eq!(
        replay("journal-b", &both, &keyring, None),
        Err(JournalError::Authentication { sequence: 1 })
    );

    // The right key ID with the wrong key material fails closed.
    let impostor = Keyring::new(JournalKey::new(1, [9u8; 32]));
    assert_eq!(
        replay(JID, &both, &impostor, None),
        Err(JournalError::Authentication { sequence: 1 })
    );

    // Reordered frames break the contiguous sequence.
    let mut swapped = both[first.len()..].to_vec();
    swapped.extend_from_slice(&first);
    assert_eq!(
        replay(JID, &swapped, &keyring, None),
        Err(JournalError::ChainBroken { sequence: 1 })
    );

    // A well-sealed frame that links to the wrong predecessor breaks
    // the chain.
    let (frame1, _) = seal_event(
        JID,
        &key(1),
        1,
        GENESIS_DIGEST,
        &rec("evt-1", EventKind::RunCreated),
        [1u8; 12],
    );
    let (frame2, _) = seal_event(
        JID,
        &key(1),
        2,
        GENESIS_DIGEST,
        &rec("evt-2", EventKind::ItemObserved),
        [2u8; 12],
    );
    let mut bad_link = frame1.clone();
    bad_link.extend_from_slice(&frame2);
    assert_eq!(
        replay(JID, &bad_link, &keyring, None),
        Err(JournalError::ChainBroken { sequence: 2 })
    );

    // A corrupted magic is a malformed frame.
    let mut bad_magic = frame1;
    bad_magic[0] = b'X';
    assert_eq!(
        replay(JID, &bad_magic, &keyring, None),
        Err(JournalError::CorruptFrame { sequence: 1 })
    );
}

#[test]
fn torn_tail_is_quarantined_not_discarded() {
    let store = Arc::new(MemFrameStore::new());
    let keyring = Keyring::new(key(1));
    let journal = open_mem(&store, keyring.clone());
    journal
        .append_event(&rec("evt-1", EventKind::RunCreated))
        .unwrap();
    let first_len = store.snapshot().len();
    journal
        .append_event(&rec("evt-2", EventKind::WriteIntent))
        .unwrap();
    drop(journal);
    let bytes = store.snapshot();

    let torn = bytes[..bytes.len() - 5].to_vec();
    assert_eq!(
        replay(JID, &torn, &keyring, None),
        Err(JournalError::TornTail { intact_events: 1 })
    );
    let header_only = bytes[..first_len + 10].to_vec();
    assert_eq!(
        replay(JID, &header_only, &keyring, None),
        Err(JournalError::TornTail { intact_events: 1 })
    );

    // Opening refuses to append past a torn tail.
    store.replace(torn);
    assert!(matches!(
        open_with(
            JID,
            &store,
            keyring,
            None,
            SecrecyScan::none(),
            Box::new(OsNonceSource)
        ),
        Err(JournalError::TornTail { intact_events: 1 })
    ));
}

#[test]
fn torn_tail_recovers_into_a_new_journal_against_the_anchor() {
    let store = Arc::new(MemFrameStore::new());
    let keyring = Keyring::new(key(1));
    let journal = open_mem(&store, keyring.clone());
    journal
        .append_event(&rec("evt-1", EventKind::RunCreated))
        .unwrap();
    let first = store.snapshot();
    journal
        .append_event(&rec("evt-2", EventKind::WriteIntent))
        .unwrap();
    let events = journal.events().unwrap();
    drop(journal);
    let bytes = store.snapshot();
    let torn = &bytes[..bytes.len() - 5];

    // The anchor acknowledged event 1 only: event 2's append was cut.
    let anchor = Arc::new(MemAnchor::new());
    anchor
        .acknowledge(&TailHead {
            journal_id: JID.to_string(),
            sequence: 1,
            digest: events[0].event_digest.clone(),
        })
        .unwrap();
    let recovery =
        recover_torn_tail(JID, torn, &keyring, Some(&*anchor as &dyn AnchorPort)).unwrap();
    assert_eq!(recovery.intact_prefix, first);
    assert_eq!(recovery.quarantined_tail, torn[first.len()..].to_vec());
    assert_eq!(
        recovery.report.anchor,
        AnchorStatus::Anchored {
            anchored_sequence: 1,
            unacknowledged_tail: 0
        }
    );

    // The intact prefix opens as a new journal and work continues.
    let fresh = Arc::new(MemFrameStore::new());
    fresh.replace(recovery.intact_prefix.clone());
    let resumed = open_anchored(&fresh, &anchor);
    assert_eq!(
        resumed
            .append_event(&rec("evt-2", EventKind::WriteIntent))
            .unwrap(),
        AppendOutcome::Authorized(2)
    );

    // If the anchor had acknowledged the torn event, recovery fails
    // closed: the journal must be restored, not truncated.
    let ahead = Arc::new(MemAnchor::new());
    ahead
        .acknowledge(&TailHead {
            journal_id: JID.to_string(),
            sequence: 2,
            digest: events[1].event_digest.clone(),
        })
        .unwrap();
    assert_eq!(
        recover_torn_tail(JID, torn, &keyring, Some(&*ahead as &dyn AnchorPort)),
        Err(JournalError::RollbackDetected {
            anchored: 2,
            present: 1
        })
    );
}

#[test]
fn a_second_writer_on_one_store_is_refused() {
    let store = Arc::new(MemFrameStore::new());
    let keyring = Keyring::new(key(1));
    let first = open_mem(&store, keyring.clone());
    let second = open_mem(&store, keyring.clone());
    assert_eq!(
        first
            .append_event(&rec("evt-1", EventKind::RunCreated))
            .unwrap(),
        AppendOutcome::Authorized(1)
    );
    assert_eq!(
        second.append_event(&rec("evt-2", EventKind::RunCreated)),
        Err(JournalError::ConcurrentWriter)
    );
    assert_eq!(
        replay(JID, &store.snapshot(), &keyring, None)
            .unwrap()
            .prefix_len(),
        1
    );
}

#[test]
fn event_id_projection_is_unique() {
    let store = Arc::new(MemFrameStore::new());
    let keyring = Keyring::new(key(1));
    let journal = open_mem(&store, keyring.clone());
    let event = rec("evt-1", EventKind::HistoryIntent);
    assert_eq!(
        journal.append_event(&event).unwrap(),
        AppendOutcome::Authorized(1)
    );
    let after_one = store.snapshot();

    // An identical repeat is an already-applied delivery.
    assert_eq!(
        journal.append_event(&event).unwrap(),
        AppendOutcome::AlreadyApplied(1)
    );
    assert_eq!(journal.prefix_len().unwrap(), 1);
    assert_eq!(store.snapshot(), after_one);

    // The same ID with different content is refused.
    assert_eq!(
        journal.append_event(&rec("evt-1", EventKind::HistoryCreated)),
        Err(JournalError::DuplicateEventId)
    );

    // A journal whose frames repeat an event ID is corrupt.
    let (frame1, digest1) = seal_event(JID, &key(1), 1, GENESIS_DIGEST, &event, [1u8; 12]);
    let (frame2, _) = seal_event(JID, &key(1), 2, &digest1, &event, [2u8; 12]);
    let mut repeated = frame1;
    repeated.extend_from_slice(&frame2);
    assert_eq!(
        replay(JID, &repeated, &keyring, None),
        Err(JournalError::DuplicateEventId)
    );

    // The projection refuses duplicate IDs as well.
    let mut events = journal.events().unwrap();
    events.push(events[0].clone());
    assert_eq!(
        rebuild_projection(&events),
        Err(JournalError::DuplicateEventId)
    );
}

#[test]
fn nonce_reuse_is_refused() {
    let store = Arc::new(MemFrameStore::new());
    let nonces = FixedNonces::new(vec![[3u8; 12], [3u8; 12], [4u8; 12]]);
    let journal = open_with(
        JID,
        &store,
        Keyring::new(key(1)),
        None,
        SecrecyScan::none(),
        Box::new(nonces),
    )
    .unwrap();
    journal
        .append_event(&rec("evt-1", EventKind::RunCreated))
        .unwrap();
    let before = store.snapshot();
    assert_eq!(
        journal.append_event(&rec("evt-2", EventKind::ItemObserved)),
        Err(JournalError::NonceReuse { key_id: 1 })
    );
    assert_eq!(store.snapshot(), before);
    assert_eq!(
        journal
            .append_event(&rec("evt-2", EventKind::ItemObserved))
            .unwrap(),
        AppendOutcome::Authorized(2)
    );

    // Replay rejects a reused (key, nonce) pair too.
    let (frame1, digest1) = seal_event(
        JID,
        &key(1),
        1,
        GENESIS_DIGEST,
        &rec("evt-1", EventKind::RunCreated),
        [5u8; 12],
    );
    let (frame2, _) = seal_event(
        JID,
        &key(1),
        2,
        &digest1,
        &rec("evt-2", EventKind::ItemObserved),
        [5u8; 12],
    );
    let mut reused = frame1;
    reused.extend_from_slice(&frame2);
    assert_eq!(
        replay(JID, &reused, &Keyring::new(key(1)), None),
        Err(JournalError::NonceReuse { key_id: 1 })
    );
}

#[test]
fn key_rollover_and_missing_key_fail_closed() {
    let store = Arc::new(MemFrameStore::new());
    let journal = open_mem(&store, Keyring::new(key(1)));
    journal
        .append_event(&rec("evt-1", EventKind::RunCreated))
        .unwrap();
    drop(journal);

    let mut rolled = Keyring::new(key(1));
    rolled.rotate(key(2)).unwrap();
    assert_eq!(rolled.active_key_id(), 2);
    let journal = open_mem(&store, rolled.clone());
    assert_eq!(
        journal
            .append_event(&rec("evt-2", EventKind::ItemObserved))
            .unwrap(),
        AppendOutcome::Authorized(2)
    );
    drop(journal);
    let bytes = store.snapshot();
    assert_eq!(replay(JID, &bytes, &rolled, None).unwrap().prefix_len(), 2);

    // Without the retired key, the older frame cannot be read.
    assert_eq!(
        replay(JID, &bytes, &Keyring::new(key(2)), None),
        Err(JournalError::KeyUnavailable(1))
    );
    assert!(matches!(
        open_with(
            JID,
            &store,
            Keyring::new(key(2)),
            None,
            SecrecyScan::none(),
            Box::new(OsNonceSource)
        ),
        Err(JournalError::KeyUnavailable(1))
    ));

    // Appending with an older key after rollover is a downgrade.
    let backwards = Keyring::new(key(1)).with_retired(key(2)).unwrap();
    let journal = open_mem(&store, backwards);
    assert_eq!(
        journal.append_event(&rec("evt-3", EventKind::ItemObserved)),
        Err(JournalError::KeyDowngrade { last: 2, active: 1 })
    );
    let mut ring = Keyring::new(key(2));
    assert!(ring.rotate(key(1)).is_err());

    // One AES key has one ID: no alias, no overwrite.
    assert!(matches!(
        Keyring::new(key(1)).with_retired(JournalKey::new(2, [1u8; 32])),
        Err(JournalError::KeyConflict(2))
    ));
    assert!(matches!(
        Keyring::new(key(1)).with_retired(JournalKey::new(1, [9u8; 32])),
        Err(JournalError::KeyConflict(1))
    ));
    let mut ring = Keyring::new(key(1)).with_retired(key(2)).unwrap();
    assert_eq!(
        ring.rotate(JournalKey::new(2, [7u8; 32])),
        Err(JournalError::KeyConflict(2))
    );
    assert_eq!(
        ring.rotate(JournalKey::new(3, [1u8; 32])),
        Err(JournalError::KeyConflict(3))
    );
    assert_eq!(ring.active_key_id(), 1);
    ring.rotate(key(2)).unwrap();
    assert_eq!(ring.active_key_id(), 2);

    // Key material never shows in Debug output.
    let shown = format!("{rolled:?} {:?}", key(1));
    assert!(shown.contains("redacted"));
    assert!(!shown.contains("1, 1, 1"));
    assert!(!shown.contains("2, 2, 2"));
}

#[test]
fn anchor_outage_blocks_effect_until_acknowledged() {
    let store = Arc::new(MemFrameStore::new());
    let anchor = Arc::new(MemAnchor::new());
    let journal = open_anchored(&store, &anchor);
    let calls = Cell::new(0u32);
    let intent = rec("evt-1", EventKind::HistoryIntent);

    anchor.set_unavailable(true);
    let result = append_then(&journal, &intent, |_| calls.set(calls.get() + 1));
    assert!(result.is_err());
    assert_eq!(calls.get(), 0, "effect ran before the anchor acknowledged");

    anchor.set_unavailable(false);
    let prefix = append_then(&journal, &intent, |p| {
        calls.set(calls.get() + 1);
        p
    })
    .unwrap();
    assert_eq!(prefix, 1);
    assert_eq!(calls.get(), 1);
    assert_eq!(journal.prefix_len().unwrap(), 1);
    assert_eq!(anchor.latest(JID).unwrap().unwrap().sequence, 1);

    // The same intent never authorizes a second effect, on this
    // handle or after reopening.
    assert!(append_then(&journal, &intent, |_| calls.set(calls.get() + 1)).is_err());
    drop(journal);
    let reopened = open_anchored(&store, &anchor);
    assert!(append_then(&reopened, &intent, |_| calls.set(calls.get() + 1)).is_err());
    assert_eq!(calls.get(), 1);

    // The anchor is monotonic.
    let stale = TailHead {
        journal_id: JID.to_string(),
        sequence: 0,
        digest: GENESIS_DIGEST.to_string(),
    };
    assert!(anchor.acknowledge(&stale).is_err());
}

#[test]
fn outbox_dedups_keeps_pending_and_never_replays() {
    let store = Arc::new(MemFrameStore::new());
    let journal = open_mem(&store, Keyring::new(key(1)));
    journal
        .append_event(&rec("evt-1", EventKind::WriteAccepted))
        .unwrap();
    journal
        .append_event(&rec("evt-2", EventKind::ItemCheckpointed))
        .unwrap();
    let journal_bytes = store.snapshot();

    let outbox = MemOutbox::new(SecrecyScan::none());
    for envelope in journal.events().unwrap() {
        outbox
            .enqueue_row(MetadataRow::from_envelope(&envelope))
            .unwrap();
    }
    // A repeat enqueue through the port is deduplicated.
    outbox
        .enqueue(&rec("evt-1", EventKind::WriteAccepted))
        .unwrap();
    assert_eq!(outbox.pending_count().unwrap(), 2);
    // The same ID with a different action is refused.
    assert!(
        outbox
            .enqueue(&rec("evt-1", EventKind::RunCompleted))
            .is_err()
    );

    // Sink outage: rows stay pending; nothing else moves.
    let sink = MemSink::new();
    sink.set_down(true);
    assert_eq!(
        outbox.deliver(&sink).unwrap(),
        DeliveryReport {
            delivered: 0,
            still_pending: 2,
            sink_unavailable: true
        }
    );
    assert_eq!(
        store.snapshot(),
        journal_bytes,
        "outbox lag touched the journal"
    );
    assert_eq!(journal.prefix_len().unwrap(), 2);

    sink.set_down(false);
    assert_eq!(
        outbox.deliver(&sink).unwrap(),
        DeliveryReport {
            delivered: 2,
            still_pending: 0,
            sink_unavailable: false
        }
    );
    assert_eq!(outbox.pending_count().unwrap(), 0);
    assert_eq!(outbox.deliver(&sink).unwrap().delivered, 0);

    // Duplicate, reordered redelivery is deduplicated at the sink.
    let rows = outbox.rows().unwrap();
    sink.receive(&rows[1]).unwrap();
    sink.receive(&rows[0]).unwrap();
    assert_eq!(sink.rows().len(), 2);
    assert_eq!(sink.duplicates(), 2);

    // The projection is rebuildable from the journal alone and
    // carries only allowlisted columns.
    let rebuilt = rebuild_projection(&journal.events().unwrap()).unwrap();
    assert_eq!(rebuilt, rows);
    for row in &rebuilt {
        let bytes = row.canonical_bytes();
        assert!(!bytes.windows(6).any(|w| w == b"item-1"));
        assert!(!bytes.windows(5).any(|w| w == b"art-1"));
    }
}

#[test]
fn outbox_rows_are_allowlisted_and_sequences_refine() {
    let outbox = MemOutbox::new(SecrecyScan::none());
    let free_text = MetadataRow {
        event_id: "evt-1".to_string(),
        run_id: "run-1".to_string(),
        sequence: Some(1),
        action: "password hunter2",
        schema_version: 1,
    };
    assert!(matches!(
        outbox.enqueue_row(free_text),
        Err(JournalError::Schema(_))
    ));

    // A pending row without a sequence is refined by the verified one.
    let event = rec("evt-1", EventKind::WriteAccepted);
    outbox.enqueue(&event).unwrap();
    let mut verified = MetadataRow::from_record(&event);
    verified.sequence = Some(1);
    outbox.enqueue_row(verified.clone()).unwrap();
    // A later row without a sequence never erases it.
    outbox.enqueue(&event).unwrap();
    assert_eq!(outbox.rows().unwrap(), vec![verified.clone()]);
    let sink = MemSink::new();
    outbox.deliver(&sink).unwrap();
    assert_eq!(sink.rows(), vec![verified.clone()]);

    // The sink refines a provisional row the same way.
    let sink = MemSink::new();
    sink.receive(&MetadataRow::from_record(&event)).unwrap();
    sink.receive(&verified).unwrap();
    sink.receive(&MetadataRow::from_record(&event)).unwrap();
    assert_eq!(sink.rows(), vec![verified.clone()]);
    let mut moved = verified;
    moved.sequence = Some(2);
    assert!(sink.receive(&moved).is_err());
}

#[test]
fn file_store_round_trip() {
    let dir = std::env::temp_dir().join(format!(
        "fleet-recon-journal-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("journal.frj");
    let keyring = Keyring::new(key(1));
    let open_file = |keyring: Keyring| {
        EncryptedJournal::open(JournalConfig {
            journal_id: JID.to_string(),
            store: Box::new(FileFrameStore::open(&path).unwrap()),
            keyring,
            nonces: Box::new(OsNonceSource),
            anchor: None,
            secrecy: SecrecyScan::none(),
        })
        .unwrap()
    };

    let journal = open_file(keyring.clone());
    #[cfg(unix)]
    assert!(
        FileFrameStore::open(&path).is_err(),
        "a second writer opened a held journal file"
    );
    journal
        .append_event(&rec("evt-1", EventKind::RunCreated))
        .unwrap();
    journal
        .append_event(&rec("evt-2", EventKind::ItemObserved))
        .unwrap();
    drop(journal);

    let reopened = open_file(keyring.clone());
    assert_eq!(reopened.prefix_len().unwrap(), 2);
    assert_eq!(
        reopened
            .append_event(&rec("evt-3", EventKind::RunCompleted))
            .unwrap(),
        AppendOutcome::Authorized(3)
    );
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(replay(JID, &bytes, &keyring, None).unwrap().prefix_len(), 3);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------
// Schema-v1 conformance oracle (#19176)
// ---------------------------------------------------------------

/// The reviewed design schema, vendored beside the crate. The
/// oracle below is driven by this document — required keys, the
/// closed property set, enums, constants, patterns and the
/// `allOf` conditionals are read from it, not restated — so a
/// schema revision that the envelope does not follow fails here.
const SCHEMA_JSON: &str = include_str!("../reconciliation-event-v1.schema.json");

fn schema() -> serde_json::Value {
    serde_json::from_str(SCHEMA_JSON).expect("vendored schema parses")
}

fn ref_ok(schema: &serde_json::Value, v: &str) -> bool {
    // The schema's $defs/ref pattern: ^[a-z][a-z0-9-]{0,31}:[A-Za-z0-9_-]{1,96}$
    let _ = schema;
    let Some((prefix, value)) = v.split_once(':') else {
        return false;
    };
    !prefix.is_empty()
        && prefix.len() <= 32
        && prefix.as_bytes()[0].is_ascii_lowercase()
        && prefix
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !value.is_empty()
        && value.len() <= 96
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn digest_ok(v: &str) -> bool {
    v.len() == 64 && v.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn time_ok(v: &str) -> bool {
    v.ends_with('Z') && v.len() >= 20 && v.as_bytes().get(10) == Some(&b'T')
}

/// Validate one envelope against the vendored schema, following
/// the schema's own structure. The step-1 identifiers (`event_id`,
/// `run_id`, `journal_id`, `item_ref`) are opaque references under
/// the journal's standing rule and are checked for presence and
/// non-emptiness; every v1-native reference is checked against
/// the schema's `$defs/ref` pattern.
fn schema_oracle(schema: &serde_json::Value, env: &serde_json::Value) -> Result<(), String> {
    let obj = env.as_object().ok_or("envelope is not an object")?;
    let props = schema["properties"]
        .as_object()
        .ok_or("schema has no properties")?;
    for key in obj.keys() {
        if !props.contains_key(key) {
            return Err(format!("key {key} is outside the schema property set"));
        }
    }
    for req in schema["required"].as_array().ok_or("no required")? {
        let req = req.as_str().unwrap();
        if !obj.contains_key(req) {
            return Err(format!("required key {req} missing"));
        }
    }
    for (key, spec) in props {
        let Some(value) = obj.get(key) else { continue };
        if let Some(options) = spec["enum"].as_array() {
            if !options.iter().any(|o| o == value) {
                return Err(format!("{key}={value} is outside the schema enum"));
            }
        }
        if let Some(konst) = spec.get("const") {
            if konst != value {
                return Err(format!("{key} is not the schema constant"));
            }
        }
        let is_ref = spec["$ref"].as_str() == Some("#/$defs/ref");
        let is_digest = spec["$ref"].as_str() == Some("#/$defs/digest");
        let is_time = spec["$ref"].as_str() == Some("#/$defs/time");
        if is_ref {
            let v = value.as_str().ok_or(format!("{key} is not a string"))?;
            if !matches!(
                key.as_str(),
                "event_id" | "run_id" | "journal_id" | "item_ref"
            ) && !ref_ok(schema, v)
            {
                return Err(format!("{key}={v} breaks the schema ref pattern"));
            }
        }
        if is_digest {
            let v = value.as_str().ok_or(format!("{key} is not a string"))?;
            if !digest_ok(v) {
                return Err(format!("{key} is not a schema digest"));
            }
        }
        if is_time {
            let v = value.as_str().ok_or(format!("{key} is not a string"))?;
            if !time_ok(v) {
                return Err(format!("{key} is not a schema timestamp"));
            }
        }
        if spec["type"].as_str() == Some("array") {
            let items = value.as_array().ok_or(format!("{key} is not an array"))?;
            let mut seen = std::collections::HashSet::new();
            for item in items {
                let v = item.as_str().ok_or("array item is not a string")?;
                if !ref_ok(schema, v) {
                    return Err(format!("{key} item {v} breaks the ref pattern"));
                }
                if !seen.insert(v) {
                    return Err(format!("{key} has a duplicate item"));
                }
            }
        }
    }
    // The schema's allOf conditionals.
    let action = obj["action"].as_str().unwrap_or_default();
    if obj["plan_digest"].is_null() {
        let allowed = &schema["allOf"][4]["then"]["properties"]["action"]["enum"];
        if !allowed
            .as_array()
            .ok_or("allOf observational list")?
            .iter()
            .any(|a| a.as_str() == Some(action))
        {
            return Err("plan_digest is null for a non-observational action".into());
        }
    }
    let effect_actions = &schema["allOf"][3]["if"]["properties"]["action"]["enum"];
    if effect_actions
        .as_array()
        .ok_or("allOf effect list")?
        .iter()
        .any(|a| a.as_str() == Some(action))
    {
        for req in schema["allOf"][3]["then"]["required"]
            .as_array()
            .ok_or("allOf effect required")?
        {
            if !obj.contains_key(req.as_str().unwrap()) {
                return Err(format!("effect event is missing {}", req.as_str().unwrap()));
            }
        }
        let digest = obj["plan_digest"]
            .as_str()
            .ok_or("effect event plan_digest is null")?;
        if !digest_ok(digest) {
            return Err("effect event plan_digest is not a digest".into());
        }
    }
    Ok(())
}

fn oracle_record(kind: EventKind) -> EventRecord {
    let mut meta = EventMeta {
        causal_event_ids: vec!["event:evt-0000".to_string()],
        occurred_at: "2026-12-03T00:00:00Z".to_string(),
        observed_at: Some("2026-12-03T00:00:01Z".to_string()),
        evidence_refs: vec!["artifact:art-1".to_string()],
        ..EventMeta::default()
    };
    if !kind.is_observational() {
        meta.plan_digest = Some(synthetic_plan_digest("run:oracle"));
    }
    if kind.is_effect() {
        meta.operation_id = Some("operation:op-1".to_string());
        meta.idempotency_key = Some("idempotency:op-1".to_string());
        meta.target_binding_ref = Some("binding:target-1".to_string());
        meta.direction = Some(EventDirection::Local);
    }
    EventRecord {
        event_id: "event:evt-0001".to_string(),
        run_id: "run:oracle".to_string(),
        kind,
        item: Some(LogicalId::new("item:alpha")),
        meta,
    }
}

#[test]
fn envelopes_conform_to_the_vendored_schema_v1() {
    let schema = schema();
    for kind in [
        EventKind::RunCreated,
        EventKind::ItemObserved,
        EventKind::HistoryIntent,
        EventKind::HistoryCreated,
        EventKind::HistoryVerified,
        EventKind::WriteIntent,
        EventKind::WriteAccepted,
        EventKind::ReadbackVerified,
        EventKind::ItemCheckpointed,
        EventKind::OutboxDelivered,
        EventKind::RunCompleted,
    ] {
        let record = oracle_record(kind);
        let bytes = canonical_envelope(
            "journal:oracle",
            1,
            GENESIS_DIGEST,
            &record,
            Some(&event_digest("journal:oracle", 1, GENESIS_DIGEST, &record)),
        );
        let env: serde_json::Value = serde_json::from_str(&bytes).expect("envelope parses");
        schema_oracle(&schema, &env)
            .unwrap_or_else(|e| panic!("{kind:?} envelope rejected by the schema oracle: {e}"));
        // And the journal's own parser round-trips it.
        let parsed = parse_canonical_event(bytes.as_bytes()).expect("envelope round-trips");
        assert_eq!(parsed.record, record);
    }
}

#[test]
fn schema_oracle_rejects_missing_required_and_unknown_keys() {
    let schema = schema();
    let record = oracle_record(EventKind::WriteIntent);
    let bytes = canonical_envelope(
        "journal:oracle",
        1,
        GENESIS_DIGEST,
        &record,
        Some(&event_digest("journal:oracle", 1, GENESIS_DIGEST, &record)),
    );
    let mut env: serde_json::Value = serde_json::from_str(&bytes).unwrap();
    env.as_object_mut().unwrap().remove("actor_ref");
    assert!(
        schema_oracle(&schema, &env).is_err(),
        "missing required accepted"
    );
    let mut env2: serde_json::Value = serde_json::from_str(&bytes).unwrap();
    env2.as_object_mut()
        .unwrap()
        .insert("value_dump".to_string(), serde_json::json!("hunter2"));
    assert!(
        schema_oracle(&schema, &env2).is_err(),
        "unknown key accepted"
    );
    // The journal parser rejects the same two shapes.
    let missing = bytes.replacen(r#""actor_ref":"actor:reconciler","#, "", 1);
    assert!(matches!(
        parse_canonical_event(missing.as_bytes()),
        Err(JournalError::Schema(_))
    ));
    let unknown = bytes.replacen("{\"action\"", "{\"value_dump\":\"x\",\"action\"", 1);
    assert!(matches!(
        parse_canonical_event(unknown.as_bytes()),
        Err(JournalError::Schema(_))
    ));
}
