//! The seam between the wire protocols and the world host (seam 9 of the
//! crate-split design, #4406): the host publishes whether it can take a
//! request; the transfer protocols in this crate consume that and nothing
//! else. `id-worlds` implements [`SessionHost`] for its `WorldHub`
//! (`crates/id-worlds/src/session_host.rs`), running each request as a
//! directory action under the hub's lease; the errors it
//! returns keep the directory's `Refusal` in their chain, so the wire
//! layer's refused-vs-retry mapping is unchanged.

use std::future::Future;

use anyhow::Error;

use crate::artifact::{SignedArtifact, Stored};
use crate::envelope::Envelope;

/// Whether the host could take a request at all.
#[derive(Debug)]
pub enum Availability<T> {
    /// The host took the request and produced this outcome.
    Available(T),
    /// The host is busy (its world lease is contended); trying again later
    /// may succeed.
    Busy,
}

impl<T> Availability<T> {
    /// Whether the host took the request and produced a value.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    /// Whether the host was busy and could not take the request.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(self, Self::Busy)
    }

    /// Convert into `Some(value)` when available, or `None` when busy.
    #[must_use]
    pub fn into_option(self) -> Option<T> {
        match self {
            Self::Available(value) => Some(value),
            Self::Busy => None,
        }
    }

    /// Transform the contained value if available, preserving [`Self::Busy`].
    #[must_use]
    pub fn map<U, F>(self, f: F) -> Availability<U>
    where
        F: FnOnce(T) -> U,
    {
        match self {
            Self::Available(value) => Availability::Available(f(value)),
            Self::Busy => Availability::Busy,
        }
    }
}

/// What receiving an envelope did, as the wire answer needs it. The
/// directory's own `Received` also carries the journal entry it appended,
/// which the wire never sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeReceived {
    /// The envelope changed the directory.
    Applied,
    /// The envelope was already applied, so nothing changed.
    Duplicate,
}

impl EnvelopeReceived {
    /// Whether the envelope mutated the directory.
    #[must_use]
    pub const fn is_applied(self) -> bool {
        matches!(self, Self::Applied)
    }

    /// Whether the envelope had already been applied.
    #[must_use]
    pub const fn is_duplicate(self) -> bool {
        matches!(self, Self::Duplicate)
    }
}

/// The directory operations the envelope and artifact protocols need from
/// the world host. `Ok(Available(None))` means the action ran but had
/// nothing to report (the envelope or artifact was not received/stored).
pub trait SessionHost: Clone + std::fmt::Debug + Send + Sync + 'static {
    /// Receive one friend envelope into the hosted world.
    fn receive_envelope(
        &self,
        envelope: Envelope,
    ) -> impl Future<Output = Result<Availability<Option<EnvelopeReceived>>, Error>> + Send;

    /// Store one pushed artifact in the hosted world.
    fn receive_artifact(
        &self,
        artifact: SignedArtifact,
    ) -> impl Future<Output = Result<Availability<Option<Stored>>, Error>> + Send;

    /// Read one page of `account`'s artifacts after sequence `after`.
    fn read_artifacts(
        &self,
        account: String,
        after: u64,
    ) -> impl Future<Output = Result<Availability<Vec<SignedArtifact>>, Error>> + Send;
}

/// Test support: a host that must never be reached, for gate tests that
/// prove a refused body never gets as far as the hub.
#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) struct UnreachedHost;

#[cfg(test)]
#[allow(clippy::panic, clippy::unused_async_trait_impl)]
impl SessionHost for UnreachedHost {
    async fn receive_envelope(
        &self,
        _envelope: Envelope,
    ) -> Result<Availability<Option<EnvelopeReceived>>, Error> {
        panic!("a refused envelope reached the host")
    }

    async fn receive_artifact(
        &self,
        _artifact: SignedArtifact,
    ) -> Result<Availability<Option<Stored>>, Error> {
        panic!("a refused artifact reached the host")
    }

    async fn read_artifacts(
        &self,
        _account: String,
        _after: u64,
    ) -> Result<Availability<Vec<SignedArtifact>>, Error> {
        panic!("the host was read")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn availability_predicates_and_combinators_work() {
        let avail = Availability::Available(21_u32);
        assert!(avail.is_available());
        assert!(!avail.is_busy());
        let doubled = avail.map(|v| v * 2);
        assert_eq!(doubled.into_option(), Some(42));

        let busy: Availability<u32> = Availability::Busy;
        assert!(!busy.is_available());
        assert!(busy.is_busy());
        let mapped_busy = busy.map(|v| v + 1);
        assert!(mapped_busy.is_busy());
        assert_eq!(mapped_busy.into_option(), None);
    }

    #[test]
    fn envelope_received_predicates_match_variants() {
        assert!(EnvelopeReceived::Applied.is_applied());
        assert!(!EnvelopeReceived::Applied.is_duplicate());
        assert!(EnvelopeReceived::Duplicate.is_duplicate());
        assert!(!EnvelopeReceived::Duplicate.is_applied());
    }
}
