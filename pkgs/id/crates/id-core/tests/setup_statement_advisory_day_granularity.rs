//! ## ABI.md Boundary Note
//! Setup-statement advisory-day granularity tests in `id-core` validate pure-Rust timestamp rounding and do not touch Roc platform FFI bindings.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `5e8aba6169de11245558850f7de6124f9be0d3ac` (Refs #20792, Refs #20785).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::setup_statement::{AdvisoryDay, SECONDS_PER_DAY, SetupError};

#[test]
fn advisory_day_rounds_containing_and_enforces_published_granularity() {
    let start = SECONDS_PER_DAY * 20_000;
    assert_eq!(AdvisoryDay::containing(start).unix_seconds(), start);
    assert_eq!(
        AdvisoryDay::containing(start + 12_345).unix_seconds(),
        start
    );
    assert_eq!(
        AdvisoryDay::containing(start + SECONDS_PER_DAY - 1).unix_seconds(),
        start
    );

    assert_eq!(
        AdvisoryDay::from_published(start).unwrap().unix_seconds(),
        start
    );
    assert_eq!(
        AdvisoryDay::from_published(start + 1),
        Err(SetupError::NotDayGranular(start + 1))
    );
    assert_eq!(
        AdvisoryDay::from_published(start + SECONDS_PER_DAY - 1),
        Err(SetupError::NotDayGranular(start + SECONDS_PER_DAY - 1))
    );
}
