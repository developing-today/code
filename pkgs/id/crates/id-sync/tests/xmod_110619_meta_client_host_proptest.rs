//! Cross-module property-based tests for `meta_client` and `host`
//! (audit batch `20261223-110619`, slice `meta_client_host`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Error;
use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::host::{Availability, EnvelopeReceived, SessionHost};
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

#[derive(Clone, Debug)]
struct StubSessionHost {
    busy: bool,
    seen_envelopes: Arc<Mutex<BTreeSet<String>>>,
}

impl StubSessionHost {
    fn new(busy: bool) -> Self {
        Self {
            busy,
            seen_envelopes: Arc::new(Mutex::new(BTreeSet::new())),
        }
    }
}

impl SessionHost for StubSessionHost {
    async fn receive_envelope(
        &self,
        envelope: Envelope,
    ) -> Result<Availability<Option<EnvelopeReceived>>, Error> {
        if self.busy {
            return Ok(Availability::Busy);
        }
        let mut guard = self
            .seen_envelopes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let outcome = if guard.insert(envelope.id) {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        Ok(Availability::Available(Some(outcome)))
    }

    async fn receive_artifact(
        &self,
        _artifact: SignedArtifact,
    ) -> Result<Availability<Option<Stored>>, Error> {
        if self.busy {
            return Ok(Availability::Busy);
        }
        Ok(Availability::Available(None))
    }

    async fn read_artifacts(
        &self,
        _account: String,
        _after: u64,
    ) -> Result<Availability<Vec<SignedArtifact>>, Error> {
        if self.busy {
            return Ok(Availability::Busy);
        }
        Ok(Availability::Available(Vec::new()))
    }
}

#[test]
fn meta_client_constants_and_capped_response_error_invariants() {
    assert!(MAX_RESPONSE_BYTES >= 64 * 1024 * 1024);
    assert!(META_RESPONSE_TIMEOUT > Duration::ZERO);

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(rendered.contains("response too large"));
    assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_expect_ok_maps_error_and_preserves_ok_variants(
        msg in "[a-zA-Z0-9 _.:-]{1,64}",
        flag in any::<bool>(),
        deleted in any::<u32>(),
    ) {
        let err = expect_ok(MetaResponse::Error { message: msg.clone() }).unwrap_err();
        prop_assert_eq!(err.to_string(), msg);

        let put = expect_ok(MetaResponse::Put { success: flag }).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(put, MetaResponse::Put { success } if success == flag), "expected Put");

        let del = expect_ok(MetaResponse::Delete { success: flag }).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(del, MetaResponse::Delete { success } if success == flag), "expected Delete");

        let ren = expect_ok(MetaResponse::Rename { success: flag }).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(ren, MetaResponse::Rename { success } if success == flag), "expected Rename");

        let cpy = expect_ok(MetaResponse::Copy { success: flag }).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(cpy, MetaResponse::Copy { success } if success == flag), "expected Copy");

        let set_tag = expect_ok(MetaResponse::SetTag { success: flag }).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(set_tag, MetaResponse::SetTag { success } if success == flag), "expected SetTag");

        let del_tag = expect_ok(MetaResponse::DelTag { success: flag, deleted }).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(
            del_tag,
            MetaResponse::DelTag { success, deleted: d } if success == flag && d == deleted
        ), "expected DelTag");

        let get_none = expect_ok(MetaResponse::Get { hash: None }).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(get_none, MetaResponse::Get { hash: None }), "expected Get");

        let list_empty = expect_ok(MetaResponse::List { items: Vec::new() }).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(matches!(list_empty, MetaResponse::List { items } if items.is_empty()), "expected List");
    }

    #[test]
    fn prop_session_host_availability_and_envelope_idempotency(
        key_seed in any::<[u8; 32]>(),
        at_ms in 1_000_u64..10_000_000_u64,
        busy in any::<bool>(),
        after_seq in any::<u64>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let signer = SigningKey::from_bytes(&key_seed);
        let from = hex_encode(&signer.verifying_key().to_bytes());
        let to = hex_encode(&[0x44; 32]);
        let env = Envelope::signed(
            &signer,
            EnvelopeKind::FriendRequest,
            &from,
            &to,
            "world-host",
            None,
            at_ms,
        ).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let host = StubSessionHost::new(busy);

        rt.block_on(async {
            let first = host.receive_envelope(env.clone()).await.map_err(|e| TestCaseError::fail(e.to_string()))?;
            let second = host.receive_envelope(env).await.map_err(|e| TestCaseError::fail(e.to_string()))?;
            let page = host.read_artifacts(from, after_seq).await.map_err(|e| TestCaseError::fail(e.to_string()))?;

            if busy {
                prop_assert!(matches!(first, Availability::Busy));
                prop_assert!(matches!(second, Availability::Busy));
                prop_assert!(matches!(page, Availability::Busy));
            } else {
                prop_assert!(matches!(
                    first,
                    Availability::Available(Some(EnvelopeReceived::Applied))
                ));
                prop_assert!(matches!(
                    second,
                    Availability::Available(Some(EnvelopeReceived::Duplicate))
                ));
                prop_assert!(matches!(page, Availability::Available(ref v) if v.is_empty()));
            }
            Ok::<(), proptest::test_runner::TestCaseError>(())
        }).map_err(|e| TestCaseError::fail(e.to_string()))?;
    }
}
