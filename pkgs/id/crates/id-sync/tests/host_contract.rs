#![allow(clippy::unwrap_used, clippy::expect_used)]

use anyhow::Error;
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope::Envelope;
use id_sync::host::{Availability, EnvelopeReceived, SessionHost};

#[derive(Clone, Debug)]
struct BusyHost;

impl SessionHost for BusyHost {
    async fn receive_envelope(
        &self,
        _envelope: Envelope,
    ) -> Result<Availability<Option<EnvelopeReceived>>, Error> {
        Ok(Availability::Busy)
    }

    async fn receive_artifact(
        &self,
        _artifact: SignedArtifact,
    ) -> Result<Availability<Option<Stored>>, Error> {
        Ok(Availability::Busy)
    }

    async fn read_artifacts(
        &self,
        _account: String,
        _after: u64,
    ) -> Result<Availability<Vec<SignedArtifact>>, Error> {
        Ok(Availability::Available(Vec::new()))
    }
}

#[tokio::test]
async fn session_host_seam_reports_availability_and_receipt_states() {
    assert_ne!(EnvelopeReceived::Applied, EnvelopeReceived::Duplicate);

    let host = BusyHost;
    let page = host.read_artifacts("acct-1".to_owned(), 0).await.unwrap();
    assert!(matches!(page, Availability::Available(items) if items.is_empty()));
}
