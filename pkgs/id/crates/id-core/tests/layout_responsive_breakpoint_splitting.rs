#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::layout::{
    Breakpoint, collect_slots, preset_id_default_home, preset_multi_side_panel,
    split_for_breakpoint,
};

#[test]
fn split_for_breakpoint_preserves_every_slot_and_session_across_all_breakpoints() {
    for tree in [preset_id_default_home(), preset_multi_side_panel()] {
        let original: BTreeSet<(String, String)> = collect_slots(&tree)
            .into_iter()
            .map(|s| (s.slot_id, s.session_id))
            .collect();

        let xl = split_for_breakpoint(&tree, Breakpoint::XL);
        assert_eq!(xl.len(), 1);
        assert_eq!(xl[0].id, "workspace");

        for bp in [
            Breakpoint::XL,
            Breakpoint::LG,
            Breakpoint::MD,
            Breakpoint::SM,
        ] {
            let pages = split_for_breakpoint(&tree, bp);
            assert_ne!(pages, [] as [id_core::layout::PageView; 0]);
            let mut seen = BTreeSet::new();
            for page in &pages {
                for slot in collect_slots(&page.root) {
                    seen.insert((slot.slot_id, slot.session_id));
                }
            }
            assert_eq!(seen, original, "breakpoint {bp:?} lost or altered slots");
        }

        let sm = split_for_breakpoint(&tree, Breakpoint::SM);
        assert!(sm.len() >= 2);
    }
}
