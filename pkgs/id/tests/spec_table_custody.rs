//! Spec-derived test table: `custody` wire vocabulary and B19 mapping (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/custody.rs`:
//! - `CUSTODY_STATES` pins the exact four custody states in book order:
//!   `Saved` (`"saved"`), `Pending` (`"pending"`), `Accepted` (`"accepted"`),
//!   and `RetainedUntil` (`"retained-until"`).
//! - `CustodyState::from_wire` fails closed (`None`) for any paraphrase,
//!   casing change, underscore variant, whitespace, or unknown word.
//! - `CustodyState::from_receipt_kind` maps B19 `TAG_ACCEPTED` (`1`) to
//!   `Some(CustodyState::Accepted)` and `TAG_RETAINED_UNTIL` (`2`) to
//!   `Some(CustodyState::RetainedUntil)`, while `TAG_VERIFIED_PRESENT` (`3`)
//!   and all unknown tags return `None`.
//!
//! Coverage statement: covers the ordered vocabulary table, verbatim wire
//! round-trip, fail-closed rejection table, and B19 receipt tag derivation.
//!
//! ABI drift-audit scope (Run 222, 2026-12-31T11:30:08Z):
//! Pure Rust spec-table test suite covering `id_core::custody` wire vocabulary
//! and B19 receipt tag derivation; defines no `extern "C"` FFI exports, host shims,
//! or Roc platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

use id_core::custody::{CUSTODY_STATES, CustodyState};
use id_core::existence_receipt::{TAG_ACCEPTED, TAG_RETAINED_UNTIL, TAG_VERIFIED_PRESENT};

#[test]
fn spec_table_custody_wire_vocabulary_and_order() {
    let expected: [(CustodyState, &str); 4] = [
        (CustodyState::Saved, "saved"),
        (CustodyState::Pending, "pending"),
        (CustodyState::Accepted, "accepted"),
        (CustodyState::RetainedUntil, "retained-until"),
    ];

    assert_eq!(CUSTODY_STATES.len(), expected.len());
    for (idx, (state, wire)) in expected.into_iter().enumerate() {
        assert_eq!(CUSTODY_STATES[idx], state, "order index {idx}");
        assert_eq!(state.as_wire(), wire, "as_wire {wire}");
        assert_eq!(
            CustodyState::from_wire(wire),
            Some(state),
            "from_wire {wire}"
        );
    }
}

#[test]
fn spec_table_custody_from_wire_fails_closed() {
    let rejected = [
        "",
        "Saved",
        "PENDING",
        "retained_until",
        "retained until",
        "stored",
        "delivered",
        "verified_present",
        " saved",
        "saved ",
        "retained-until\n",
    ];

    for word in rejected {
        assert_eq!(
            CustodyState::from_wire(word),
            None,
            "unexpectedly accepted wire word {word:?}"
        );
    }
}

#[test]
fn spec_table_custody_from_receipt_kind_b19_tags() {
    let cases: [(u8, Option<CustodyState>); 7] = [
        (0, None),
        (TAG_ACCEPTED, Some(CustodyState::Accepted)),
        (TAG_RETAINED_UNTIL, Some(CustodyState::RetainedUntil)),
        (TAG_VERIFIED_PRESENT, None),
        (4, None),
        (127, None),
        (255, None),
    ];

    for (tag, expected) in cases {
        assert_eq!(
            CustodyState::from_receipt_kind(tag),
            expected,
            "receipt tag {tag}"
        );
    }
}
