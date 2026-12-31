//! `BlockList` oracle: default `lookup()` derives from `is_blocked()`.
//!
//! Refs #10192
//!
//! ## ABI.md Boundary Note
//! BlockList default-lookup oracle tests in `id-core` operate purely in Rust without exporting or consuming `roc_fx_*` / `roc_alloc` FFI symbols.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `1c776abfa5e186098a811d7620631a273aa339fc` (Refs #20792, Refs #20785).

use id_core::block_list::{BlockKind, BlockList, BlockLookup};

#[derive(Debug)]
struct StaticTagBlock(&'static [u8]);

impl BlockList for StaticTagBlock {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        kind == BlockKind::TopicTag && value == self.0
    }
}

#[test]
fn default_lookup_maps_bool_to_definite_outcomes() {
    let list = StaticTagBlock(b"spam");
    assert_eq!(
        list.lookup(BlockKind::TopicTag, b"spam"),
        BlockLookup::Blocked
    );
    assert_eq!(
        list.lookup(BlockKind::TopicTag, b"clean"),
        BlockLookup::Unblocked
    );
}
