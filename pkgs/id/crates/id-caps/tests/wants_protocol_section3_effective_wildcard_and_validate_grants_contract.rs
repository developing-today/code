//! Contract tests for `WANTS_PROTOCOL.md` §3 (`Response Events and Error Codes` —
//! `CapLedger::effective` wildcard expansion and `validate_grant_names`):
//! - Wildcard `"*"` expands to every `allowed` non-sensor capability, never sensor caps
//! - Explicitly granted sensor caps that are in `allowed` appear in `effective()`
//! - `validate_grant_names` accepts `"*"` and known capability names, and rejects typos
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{CapLedger, validate_grant_names};

#[test]
fn effective_wildcard_excludes_ungranted_sensors_and_validate_grant_names_checks_catalog() {
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), false);
    ledger.set_allowed(BTreeSet::from([
        "time.now".to_owned(),
        "loc.position".to_owned(),
        "speech.capture".to_owned(),
    ]));

    assert_eq!(ledger.effective(), BTreeSet::from(["time.now".to_owned()]));

    ledger.set_granted(BTreeSet::from([
        "*".to_owned(),
        "loc.position".to_owned(),
    ]));
    assert_eq!(
        ledger.effective(),
        BTreeSet::from(["loc.position".to_owned(), "time.now".to_owned()])
    );

    assert!(validate_grant_names(&["*".to_owned(), "time.now".to_owned()]).is_ok());
    assert!(validate_grant_names(&["not.a.real.cap".to_owned()]).is_err());
}
