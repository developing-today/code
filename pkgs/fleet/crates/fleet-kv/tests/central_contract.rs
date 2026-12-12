#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::central::{
    BACKOFF_CAP, CentralError, DEFAULT_BLOB_THRESHOLD, MAX_ATTEMPTS, MIGRATIONS, REGISTRY_ID,
    SqlitePrimary,
};
use std::time::Duration;

#[test]
fn central_constants_errors_and_in_memory_primary() {
    assert_eq!(REGISTRY_ID, "fleet-kv-central");
    assert_eq!(DEFAULT_BLOB_THRESHOLD, 256 * 1024);
    assert_eq!(MAX_ATTEMPTS, 5);
    assert_eq!(BACKOFF_CAP, Duration::from_secs(1));
    assert!(!MIGRATIONS.is_empty());

    let unavail = CentralError::Unavailable("offline".to_owned());
    assert!(unavail.is_retryable());
    assert!(!unavail.code().is_empty());

    let malformed = CentralError::Malformed("bad");
    assert!(!malformed.is_retryable());
    assert!(!malformed.code().is_empty());

    let _primary = SqlitePrimary::in_memory().unwrap();
}
