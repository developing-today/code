//! Keep the failing input available to proptest for shrinking and replay.

use proptest::test_runner::TestCaseError;
use std::fmt::Debug;

/// Attach an operation name and the underlying error to a failed case.
pub fn failed<E: Debug>(operation: &'static str) -> impl FnOnce(E) -> TestCaseError {
    move |err| TestCaseError::fail(format!("{operation}: {err:?}"))
}
