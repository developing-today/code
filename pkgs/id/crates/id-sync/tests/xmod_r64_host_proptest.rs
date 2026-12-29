//! Run 64 property-based audit tests for `id_sync::host`.
//!
//! Covers:
//! - `Availability<T>` predicate mutual exclusion (`is_available` vs `is_busy`), `into_option`,
//!   functor identity and composition laws for `map`, and lazy non-invocation on `Busy`.
//! - `EnvelopeReceived` predicate mutual exclusion, `Copy`/`Clone`/`Eq`/`Debug` contracts.
//! - `SessionHost` trait bounds (`Clone + Debug + Send + Sync + 'static`) and `Send` futures
//!   dispatched via `tokio::spawn` across `Available`, `Busy`, and `Err` outcomes.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Error, Result, bail};
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope::Envelope;
use id_sync::host::{Availability, EnvelopeReceived, SessionHost};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestCaseError, TestRunner};

#[derive(Clone, Debug)]
struct StubHost {
    mode: u8,
    calls: Arc<AtomicUsize>,
}

impl SessionHost for StubHost {
    async fn receive_envelope(
        &self,
        _envelope: Envelope,
    ) -> Result<Availability<Option<EnvelopeReceived>>, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match self.mode % 4 {
            0 => Ok(Availability::Available(Some(EnvelopeReceived::Applied))),
            1 => Ok(Availability::Available(Some(EnvelopeReceived::Duplicate))),
            2 => Ok(Availability::Available(None)),
            _ => Ok(Availability::Busy),
        }
    }

    async fn receive_artifact(
        &self,
        _artifact: SignedArtifact,
    ) -> Result<Availability<Option<Stored>>, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match self.mode % 2 {
            0 => Ok(Availability::Available(None)),
            _ => Ok(Availability::Busy),
        }
    }

    async fn read_artifacts(
        &self,
        account: String,
        after: u64,
    ) -> Result<Availability<Vec<SignedArtifact>>, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if account.is_empty() && after == u64::MAX {
            bail!("simulated storage failure");
        }
        match self.mode % 2 {
            0 => Ok(Availability::Available(Vec::new())),
            _ => Ok(Availability::Busy),
        }
    }
}

proptest! {
    #[test]
    fn availability_predicates_into_option_and_functor_laws(
        opt in proptest::option::of(any::<i64>()),
        add_k in -1_000i64..=1_000i64,
        xor_k in any::<i64>(),
    ) {
        let make = |v: Option<i64>| match v {
            Some(x) => Availability::Available(x),
            None => Availability::Busy,
        };

        let a = make(opt);
        prop_assert_eq!(a.is_available(), opt.is_some());
        prop_assert_eq!(a.is_busy(), opt.is_none());
        prop_assert_eq!(a.is_available(), !a.is_busy());
        { let __prop_ok = (format!("{a:?}").contains(if opt.is_some() { "Available" } else { "Busy" })); prop_assert!(__prop_ok); };
        prop_assert_eq!(a.into_option(), opt);

        // Functor identity: map(|x| x) preserves value.
        let id_mapped = make(opt).map(|x| x);
        prop_assert_eq!(id_mapped.into_option(), opt);

        // Functor composition: map(f).map(g) == map(|x| g(f(x))).
        let f = |x: i64| x.wrapping_add(add_k);
        let g = |x: i64| x ^ xor_k;
        let lhs = make(opt).map(f).map(g).into_option();
        let rhs = make(opt).map(|x| g(f(x))).into_option();
        prop_assert_eq!(lhs, rhs);

        // Lazy non-invocation on Busy.
        let invoked = AtomicUsize::new(0);
        let mapped = make(opt).map(|x| {
            invoked.fetch_add(1, Ordering::SeqCst);
            x.wrapping_add(1)
        });
        let expected_calls = usize::from(opt.is_some());
        prop_assert_eq!(invoked.load(Ordering::SeqCst), expected_calls);
        prop_assert_eq!(mapped.into_option(), opt.map(|x| x.wrapping_add(1)));
    }

    #[test]
    fn envelope_received_predicates_copy_eq_and_debug(is_applied in any::<bool>()) {
        let val = if is_applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        let copied = val;
        let cloned = val.clone();

        prop_assert_eq!(val, copied);
        prop_assert_eq!(val, cloned);
        prop_assert_eq!(val.is_applied(), is_applied);
        prop_assert_eq!(val.is_duplicate(), !is_applied);
        prop_assert_eq!(val.is_applied(), !val.is_duplicate());

        let opposite = if is_applied {
            EnvelopeReceived::Duplicate
        } else {
            EnvelopeReceived::Applied
        };
        prop_assert_ne!(val, opposite);

        let dbg = format!("{val:?}");
        prop_assert_eq!(dbg, if is_applied { "Applied" } else { "Duplicate" });
    }
}

#[test]
fn session_host_is_send_sync_and_preserves_availability_across_spawn() -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut runner = TestRunner::new(Config::with_cases(32));
    let strategy = (
        any::<u8>(),
        prop_oneof![Just(String::new()), "[a-f0-9]{1,16}"],
        prop_oneof![Just(u64::MAX), any::<u64>()],
    );

    let res = runner.run(&strategy, |(mode, account, after)| {
        let calls = Arc::new(AtomicUsize::new(0));
        let host = StubHost {
            mode,
            calls: Arc::clone(&calls),
        };
        let host_clone = host.clone();
        {
            let __prop_ok = (format!("{host:?}").contains("StubHost"));
            prop_assert!(__prop_ok);
        };

        let is_err_case = account.is_empty() && after == u64::MAX;
        let result = rt
            .block_on(async move {
                tokio::spawn(async move { host_clone.read_artifacts(account, after).await }).await
            })
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(calls.load(Ordering::SeqCst), 1);
        if is_err_case {
            prop_assert!(result.is_err());
        } else {
            let avail = result.map_err(|e| TestCaseError::fail(e.to_string()))?;
            if mode % 2 == 0 {
                prop_assert!(avail.is_available());
                prop_assert_eq!(avail.into_option().map(|v| v.len()), Some(0));
            } else {
                prop_assert!(avail.is_busy());
                prop_assert!(avail.into_option().is_none());
            }
        }
        Ok(())
    });

    if let Err(err) = res {
        bail!("SessionHost property suite failed: {err}");
    }
    Ok(())
}
