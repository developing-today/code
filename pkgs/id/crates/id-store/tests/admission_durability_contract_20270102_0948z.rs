//! Contract tests for `id_store::admission` durability primitives (Refs #17179).

use std::fs;

use anyhow::Result;
use id_core::admission_gate::{AdmissionReceipt, MAX_CONTEXT_BYTES};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, PayloadId};
use id_store::admission::{
    AdmissionClaims, Annotation, FileOutboxJournal, FilePolicyEpochSource, HookId,
    LifecycleRejection, OperationId, OutboxEvent, OutboxJournal, PendingDelivery, PolicyEpochError,
    PolicyEpochSource,
};

fn sample_pending(
    event_id: &str,
    hook: &str,
    op: &str,
    attempts: u32,
    err: &str,
) -> Result<PendingDelivery> {
    let envelope_id =
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0x22_u8; 32]));
    let payload_id =
        PayloadId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0x33_u8; 32]));
    let receipt = AdmissionReceipt::from_recorded(
        envelope_id.clone(),
        payload_id,
        "alice".to_owned(),
        "tenant-a".to_owned(),
        16,
    );
    let hook_id = HookId::new(hook)?;
    let operation_id = OperationId::new(op)?;
    let annotations = vec![Annotation::new("ns/audit", "trace", vec![0x01, 0x02])?];
    Ok(PendingDelivery {
        event_id: event_id.to_owned(),
        hook_id,
        event: OutboxEvent {
            event_id: event_id.to_owned(),
            operation_id,
            envelope_id,
            receipt,
            annotations,
        },
        last_error: err.to_owned(),
        attempts,
    })
}

#[test]
fn labels_and_bridge_claims_enforce_visible_ascii_and_canonical_author_keys() -> Result<()> {
    let max_label = "a".repeat(MAX_CONTEXT_BYTES);
    let over_label = "a".repeat(MAX_CONTEXT_BYTES + 1);

    assert_eq!(OperationId::new(max_label.clone())?.as_str(), max_label);
    assert_eq!(HookId::new(max_label.clone())?.as_str(), max_label);
    let ann = Annotation::new("ns/ok", "key-1", b"val".to_vec())?;
    assert_eq!(ann.namespace(), "ns/ok");
    assert_eq!(ann.key(), "key-1");
    assert_eq!(ann.value(), b"val");

    for bad in [
        "",
        over_label.as_str(),
        "has space",
        "line\nbreak",
        "caf\u{e9}",
    ] {
        let op_err = OperationId::new(bad);
        assert!(matches!(
            op_err,
            Err(LifecycleRejection::InvalidLabel { .. })
        ));
        if let Err(rej) = op_err {
            assert_eq!(rej.stage(), "input");
            assert_eq!(rej.class(), "malformed");
        }
        assert!(HookId::new(bad).is_err());
        assert!(Annotation::new(bad, "k", Vec::new()).is_err());
        assert!(Annotation::new("ns", bad, Vec::new()).is_err());
    }

    let key_a = [0x01_u8; 32];
    let key_b = [0x02_u8; 32];
    let claims = AdmissionClaims::bridge(
        "peer-1",
        "binding-1",
        "topic/ingest",
        Some(key_a),
        vec![key_b, key_a, key_b],
    )?;
    assert_eq!(claims.peer_id(), "peer-1");
    assert_eq!(claims.binding_id(), "binding-1");
    assert_eq!(claims.topic(), "topic/ingest");
    assert_eq!(claims.peer_key(), Some(&key_a));
    assert_eq!(claims.author_keys(), &[key_a, key_b]);

    assert!(AdmissionClaims::bridge("", "b", "t", None, Vec::new()).is_err());
    assert!(AdmissionClaims::bridge("p", "bad space", "t", None, Vec::new()).is_err());
    assert!(AdmissionClaims::bridge("p", "b", "bad\ntopic", None, Vec::new()).is_err());
    Ok(())
}

#[test]
fn file_policy_epoch_source_enforces_monotonicity_and_fail_closed_corruption() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("policy.epoch");

    let source = FilePolicyEpochSource::new(&path);
    assert_eq!(source.path(), path.as_path());
    assert_eq!(source.current_epoch(), Err(PolicyEpochError::Missing));

    assert_eq!(source.advance_to(1), Ok(1));
    assert_eq!(source.advance_to(5), Ok(5));
    assert_eq!(
        source.advance_to(5),
        Err(PolicyEpochError::Regression {
            current: 5,
            attempted: 5,
        })
    );
    assert_eq!(
        source.advance_to(2),
        Err(PolicyEpochError::Regression {
            current: 5,
            attempted: 2,
        })
    );

    // Fresh handle observes persisted epoch.
    let reopened = FilePolicyEpochSource::new(&path);
    assert_eq!(reopened.current_epoch(), Ok(5));
    assert_eq!(reopened.advance_to(6), Ok(6));

    // Corrupt records fail closed and are never clobbered by advance_to.
    for corrupt in [
        "",
        "abc\n",
        "-1\n",
        "12\n\n",
        "99999999999999999999999999999\n",
    ] {
        fs::write(&path, corrupt)?;
        assert!(matches!(
            reopened.current_epoch(),
            Err(PolicyEpochError::Corrupt { .. })
        ));
        assert!(matches!(
            reopened.advance_to(10),
            Err(PolicyEpochError::Corrupt { .. })
        ));
        assert_eq!(fs::read_to_string(&path)?, corrupt);
    }
    Ok(())
}

#[test]
fn file_outbox_journal_persists_deduplicates_clears_and_fails_closed_on_corrupt_read() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("outbox.log");

    let journal = FileOutboxJournal::new(&path);
    assert_eq!(journal.path(), path.as_path());
    assert!(journal.pending().map_err(anyhow::Error::msg)?.is_empty());

    let p1 = sample_pending("ev-1:mailer", "mailer", "op-1", 1, "timeout")?;
    let p2 = sample_pending("ev-2:webhook", "webhook", "op-2", 1, "503")?;
    journal.record_pending(p1);
    journal.record_pending(p2);

    // Retry attempt replaces the prior pending snapshot (last-record-wins).
    let p1_retry = sample_pending("ev-1:mailer", "mailer", "op-1", 2, "still-down")?;
    journal.record_pending(p1_retry);
    drop(journal);

    let reopened = FileOutboxJournal::new(&path);
    let pending = reopened.pending().map_err(anyhow::Error::msg)?;
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0].event_id, "ev-1:mailer");
    assert_eq!(pending[0].attempts, 2);
    assert_eq!(pending[0].last_error, "still-down");
    assert_eq!(pending[0].event.annotations.len(), 1);
    assert_eq!(pending[1].event_id, "ev-2:webhook");

    // Clearing one entry leaves the other intact across reopen.
    reopened.clear("ev-1:mailer", &HookId::new("mailer")?);
    let after_clear = FileOutboxJournal::new(&path)
        .pending()
        .map_err(anyhow::Error::msg)?;
    assert_eq!(after_clear.len(), 1);
    assert_eq!(after_clear[0].event_id, "ev-2:webhook");

    // Corrupt read surfaces Err without panicking (issue #20568).
    fs::write(&path, "adm-outbox-v1 kind=unknown evid=00 hook=00\n")?;
    assert!(FileOutboxJournal::new(&path).pending().is_err());
    Ok(())
}
