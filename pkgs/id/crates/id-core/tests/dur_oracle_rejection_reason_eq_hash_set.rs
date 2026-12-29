//! Rejection reason oracle: Eq, Copy, and `HashSet` behavior.
//!
//! Refs #10192
//!
//! ABI drift-audit boundary (`Refs #20792`, `Refs #20785`): this Rust
//! oracle test exercises in-process `id-core` rejection reason traits
//! (`pkgs/id/crates/id-core/src/rejection.rs`) with zero `extern "C"`,
//! `#[no_mangle]`, or `roc_fx_*` FFI exports; Roc host ABI contracts remain
//! governed by `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.

use std::collections::HashSet;

use id_core::rejection::Reason;

#[test]
fn rejection_reasons_are_distinct_copy_and_hashable() {
    let all = [Reason::Voided, Reason::Waiting, Reason::Frozen];
    let mut set = HashSet::new();
    for r in all {
        set.insert(r);
        set.insert(r);
    }
    assert_eq!(set.len(), 3);
    assert_ne!(Reason::Voided, Reason::Waiting);
    assert_ne!(Reason::Waiting, Reason::Frozen);
    assert_ne!(Reason::Voided, Reason::Frozen);
}
