//! Bounded admission for one query listener. All work borrows the same
//! authorization scope and drops with the listener, including pending RPCs.
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Result, anyhow, ensure};
use futures_util::{Stream, StreamExt};
use tokio::time::timeout;

// Match the origin's maximum fan-out. Each call can carry up to 8 MiB
// of response data, so avoid sharing the much larger lifetime quota here.
const IN_FLIGHT: usize = 8;

#[derive(Debug, Default)]
pub(super) struct Reservations(Mutex<BTreeSet<String>>);

impl Reservations {
    /// After authorization and before forwarding, atomically reserve an ID
    /// for the entire host lifetime. Never hold the guard over an await.
    pub(super) fn reserve(&self, id: String) -> Result<()> {
        ensure!(!id.trim().is_empty(), "empty query id");
        let mut seen = self
            .0
            .lock()
            .map_err(|_| anyhow!("replay set unavailable"))?;
        ensure!(seen.insert(id), "duplicate query");
        Ok(())
    }
}

/// Return accepted connections and successful replies, including partial
/// progress at the host deadline. A full buffer stops polling the listener.
pub(super) async fn serve<T, F>(
    incoming: impl Stream<Item = T>,
    budget: usize,
    lifetime: Duration,
    handle: impl Fn(T) -> F,
) -> (usize, usize)
where
    F: Future<Output = Result<()>>,
{
    let mut attempted: usize = 0;
    let mut served: usize = 0;
    let run = async {
        let pending = incoming
            .take(budget)
            .map(|request| {
                attempted = attempted.saturating_add(1);
                timeout(Duration::from_secs(125), handle(request))
            })
            .buffer_unordered(IN_FLIGHT);
        tokio::pin!(pending);
        while let Some(outcome) = pending.next().await {
            match outcome {
                Ok(Ok(())) => served = served.saturating_add(1),
                Ok(Err(e)) => tracing::debug!(error=%e,"refused graph request"),
                Err(_) => tracing::debug!("graph request timed out"),
            }
        }
    };
    let _ = timeout(lifetime, run).await;
    (attempted, served)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;
    use proptest::prelude::*;
    use tokio::sync::Semaphore;

    #[tokio::test(start_paused = true)]
    async fn slow_first_caller_and_refusal_do_not_block_later_replies() {
        // Oracle: one pending, one rejected, all other admitted calls succeed.
        let budget = IN_FLIGHT * 3;
        let counts = serve(
            stream::iter(0..100),
            budget,
            Duration::from_secs(2),
            |id| async move {
                if id == 0 {
                    std::future::pending::<()>().await;
                }
                ensure!(id != 1, "refused");
                Ok(())
            },
        )
        .await;
        assert_eq!(counts, (budget, budget - 2));
    }

    #[tokio::test(start_paused = true)]
    async fn deadline_cancels_exactly_one_full_buffer() {
        // Oracle: no ninth accept while saturated, all permits returned
        // synchronously when the overall deadline drops the listener.
        let slots = Semaphore::new(IN_FLIGHT);
        let counts = serve(
            stream::iter(0..100),
            100,
            Duration::from_secs(2),
            |_| async {
                let _slot = slots.try_acquire()?;
                std::future::pending().await
            },
        )
        .await;
        assert_eq!(counts, (IN_FLIGHT, 0));
        assert_eq!(slots.available_permits(), IN_FLIGHT);
    }

    #[tokio::test(start_paused = true)]
    async fn per_call_expiry_reopens_admission() {
        // Oracle: the ninth call enters only after the 125-second deadlines.
        let start = tokio::time::Instant::now();
        let counts = serve(
            stream::iter(0..=IN_FLIGHT),
            100,
            Duration::from_secs(130),
            |i| async move {
                if i < IN_FLIGHT {
                    std::future::pending::<()>().await;
                }
                Ok(())
            },
        )
        .await;
        assert_eq!(counts, (IN_FLIGHT + 1, 1));
        assert_eq!(start.elapsed(), Duration::from_secs(125));
    }

    #[tokio::test(start_paused = true)]
    async fn duplicate_requests_cannot_both_reach_downstream() {
        // Oracle: one forwarded call per ID even if its reply is still pending.
        let reservations = Reservations::default();
        let counts = serve(
            stream::iter(["a", "a", "b", "b"]),
            4,
            Duration::from_secs(5),
            |id| {
                let reservations = &reservations;
                async move {
                    reservations.reserve(id.to_owned())?;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    Ok(())
                }
            },
        )
        .await;
        assert_eq!(counts, (4, 2));
    }

    #[test]
    fn empty_or_whitespace_query_ids_are_refused() {
        let reservations = Reservations::default();
        for bad in ["", " ", "\t\n"] {
            assert!(reservations.reserve(bad.to_owned()).is_err());
        }
        assert!(reservations.reserve("valid-query-id".to_owned()).is_ok());
        assert!(reservations.reserve("valid-query-id".to_owned()).is_err());
    }

    proptest! {
        #[test]
        fn replay_reservations_match_distinct_ids(ids in prop::collection::vec(0u8..24, 1..128)) {
            // Oracle: a reference set admits exactly the first copy of each ID.
            let reservations = Reservations::default();
            let mut distinct = std::collections::HashSet::new();
            for id in ids {
                prop_assert_eq!(reservations.reserve(id.to_string()).is_ok(), distinct.insert(id));
            }
        }
    }
}
