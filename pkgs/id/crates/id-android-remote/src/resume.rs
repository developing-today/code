//! Bounded resume after a relay drop (#26044).
//!
//! When the relay connection under a remote-drive session drops, the
//! shell should not have to start over from the connection form. The
//! bridge keeps the join descriptor (address, world, capability; the
//! capability in memory only) and joins again with a fixed backoff.
//! Exhausting the budget is a typed failure the shell shows, never a
//! silent hang.
//!
//! Only a transport drop is resumable. A host refusal, a contract
//! violation or a malformed frame ends the session as before, because
//! joining again would meet the same answer.

use std::{fmt, future::Future, time::Duration};

/// The resume budget: one join attempt after each delay, in order.
pub const RESUME_BACKOFF: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_millis(1_000),
    Duration::from_millis(2_000),
];

/// The way a live session's stream ended underneath it.
///
/// Attached as anyhow context at the transport edges of
/// [`crate::RemoteWorldSession`], so [`is_session_drop`] can tell a
/// dropped stream from a refusal without matching message text. The
/// display text is the context message the session used before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionDropped {
    /// Reading the next frame failed.
    Receive,
    /// The host closed the stream before sending an update.
    Closed,
    /// Sending a client frame failed.
    Send,
    /// A screen patch did not apply to the screen the session holds
    /// (#31584); a rejoin without the resume token gets a full screen.
    Patch,
}

impl fmt::Display for SessionDropped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Receive => "receive world-session frame",
            Self::Closed => "world host closed before sending an update",
            Self::Send => "send pointer frame to world host",
            Self::Patch => "screen patch did not apply to the held screen",
        })
    }
}

/// Whether `error` is a transport drop worth resuming.
#[must_use]
pub fn is_session_drop(error: &anyhow::Error) -> bool {
    error.downcast_ref::<SessionDropped>().is_some()
}

/// Every resume attempt failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeExhausted {
    /// How many joins were tried.
    pub attempts: usize,
    /// The last join's error, as the shell shows it.
    pub last_error: String,
}

impl fmt::Display for ResumeExhausted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "relay dropped and {} reconnect attempts failed: {}",
            self.attempts, self.last_error
        )
    }
}

impl std::error::Error for ResumeExhausted {}

/// Join again after each delay in `backoff` until one join succeeds.
///
/// `on_attempt(n)` runs before attempt `n` (from 1), after its delay,
/// so the shell can show which attempt is under way. A `backoff` with
/// no entries tries nothing and fails at once.
///
/// # Errors
///
/// Returns [`ResumeExhausted`] with the last join error once every
/// attempt has failed.
pub async fn resume_with_backoff<T, F, Fut>(
    backoff: &[Duration],
    mut on_attempt: impl FnMut(usize),
    mut join: F,
) -> Result<T, ResumeExhausted>
where
    F: FnMut(usize) -> Fut,
    Fut: Future<Output = anyhow::Result<T>>,
{
    let mut last_error = String::from("no reconnect attempt was allowed");
    for (index, delay) in backoff.iter().enumerate() {
        tokio::time::sleep(*delay).await;
        let attempt = index + 1;
        on_attempt(attempt);
        match join(attempt).await {
            Ok(joined) => return Ok(joined),
            Err(error) => last_error = format!("{error:#}"),
        }
    }
    Err(ResumeExhausted {
        attempts: backoff.len(),
        last_error,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

    use std::time::Duration;

    use anyhow::{Context, anyhow};
    use tokio::time::Instant;

    use super::{
        RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
    };

    #[test]
    fn budget_is_three_growing_delays() {
        // Oracle: #26044 — reconnect with backoff, 3 tries.
        assert_eq!(RESUME_BACKOFF.len(), 3);
        assert!(RESUME_BACKOFF.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn only_a_transport_drop_is_resumable() {
        let dropped: anyhow::Result<()> =
            Err(anyhow!("connection lost")).context(SessionDropped::Receive);
        let dropped = dropped.unwrap_err();
        assert!(is_session_drop(&dropped));
        assert_eq!(dropped.to_string(), "receive world-session frame");

        let closed = None::<()>.context(SessionDropped::Closed).unwrap_err();
        assert!(is_session_drop(&closed));

        // A host refusal or contract error ends the session instead.
        let refused = anyhow!("world host refused the session: no such world");
        assert!(!is_session_drop(&refused));
        let wrapped = refused.context("receive update");
        assert!(!is_session_drop(&wrapped));
    }

    #[tokio::test(start_paused = true)]
    async fn a_drop_resumes_on_the_first_join_that_succeeds() {
        let started = Instant::now();
        let mut shown = Vec::new();
        let resumed = resume_with_backoff(
            &RESUME_BACKOFF,
            |attempt| shown.push(attempt),
            |attempt| async move {
                if attempt < 2 {
                    Err(anyhow!("relay unreachable"))
                } else {
                    Ok(attempt)
                }
            },
        )
        .await;
        assert_eq!(resumed, Ok(2));
        assert_eq!(shown, vec![1, 2]);
        // Two delays elapsed, the third never ran.
        assert_eq!(started.elapsed(), RESUME_BACKOFF[0] + RESUME_BACKOFF[1]);
    }

    #[tokio::test(start_paused = true)]
    async fn exhausting_the_budget_is_a_typed_failure_with_the_last_error() {
        let started = Instant::now();
        let mut joins = 0;
        let failed = resume_with_backoff::<(), _, _>(
            &RESUME_BACKOFF,
            |_| {},
            |attempt| {
                joins += 1;
                async move { Err(anyhow!("attempt {attempt} refused by relay")) }
            },
        )
        .await;
        assert_eq!(joins, 3);
        assert_eq!(
            failed,
            Err(ResumeExhausted {
                attempts: 3,
                last_error: "attempt 3 refused by relay".to_owned(),
            })
        );
        assert_eq!(started.elapsed(), RESUME_BACKOFF.iter().sum::<Duration>());
        assert_eq!(
            failed.unwrap_err().to_string(),
            "relay dropped and 3 reconnect attempts failed: attempt 3 refused by relay"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_budget_fails_without_joining() {
        let failed = resume_with_backoff::<(), _, _>(
            &[],
            |_| unreachable!("an empty budget makes no attempt"),
            |_| async { Err(anyhow!("an empty budget joins nothing")) },
        )
        .await
        .unwrap_err();
        assert_eq!(failed.attempts, 0);
    }
}
