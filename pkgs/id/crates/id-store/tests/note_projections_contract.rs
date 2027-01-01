#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! # ABI.md Drift Audit (`2027-01-01T04:11:53Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `bbb63250d731a4375bc39c60fab92102558665ee`.
//!
//! - **Surface**: Pure Rust `id-store` contract test suite for `note_projections` (`CalendarDate`,
//!   `outline_entries`); defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or `roc_alloc`
//!   FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest ABI surface is touched.

use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_projections::{CalendarDate, DateError, outline_entries};

#[test]
fn calendar_date_checks_leap_years_and_bounds() {
    assert!(
        CalendarDate {
            year: 2024,
            month: 2,
            day: 29
        }
        .check()
        .is_ok()
    );
    assert!(
        CalendarDate {
            year: 2000,
            month: 2,
            day: 29
        }
        .check()
        .is_ok()
    );
    assert_eq!(
        CalendarDate {
            year: 2025,
            month: 2,
            day: 29
        }
        .check(),
        Err(DateError::Day(29, 2025, 2))
    );
    assert_eq!(
        CalendarDate {
            year: 1900,
            month: 2,
            day: 29
        }
        .check(),
        Err(DateError::Day(29, 1900, 2))
    );
    assert_eq!(
        CalendarDate {
            year: 2026,
            month: 0,
            day: 1
        }
        .check(),
        Err(DateError::Month(0))
    );
    assert_eq!(
        CalendarDate {
            year: 2026,
            month: 13,
            day: 1
        }
        .check(),
        Err(DateError::Month(13))
    );
    assert_eq!(
        CalendarDate {
            year: 2026,
            month: 4,
            day: 31
        }
        .check(),
        Err(DateError::Day(31, 2026, 4))
    );
}

#[test]
fn outline_entries_walks_blocks_with_depths() {
    let tree = BlockTree {
        blocks: vec![Block {
            id: BlockId("root".to_owned()),
            kind: BlockKind::Paragraph,
            text: "root".to_owned(),
            children: vec![Block {
                id: BlockId("leaf".to_owned()),
                kind: BlockKind::ListItem,
                text: "leaf".to_owned(),
                children: Vec::new(),
            }],
        }],
    };
    let entries = outline_entries(&tree);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].depth, 0);
    assert_eq!(entries[0].block.id, BlockId("root".to_owned()));
    assert_eq!(entries[1].depth, 1);
    assert_eq!(entries[1].block.id, BlockId("leaf".to_owned()));
}
