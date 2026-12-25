//! Layout-tree helpers for the mux: finding, binding, splitting and
//! sizing leaves (F11.10 split).

use super::*;
use id_core::layout::LeafData;

pub(super) fn first_slot_id(tree: &LayoutNode) -> Option<String> {
    collect_slots(tree).first().map(|leaf| leaf.slot_id.clone())
}

pub(super) fn leaf_count(node: &LayoutNode) -> usize {
    match node {
        LayoutNode::Leaf(_) => 1,
        LayoutNode::Split {
            children: nodes, ..
        }
        | LayoutNode::Grid { cells: nodes, .. } => nodes.iter().map(leaf_count).sum(),
        LayoutNode::SidePanel { sides, center } => {
            sides.iter().map(|s| leaf_count(&s.node)).sum::<usize>() + leaf_count(center)
        }
        LayoutNode::Tabs { tabs, .. } => tabs.iter().map(|t| leaf_count(&t.node)).sum(),
    }
}

pub(super) fn contains_slot(node: &LayoutNode, slot_id: &str) -> bool {
    find_leaf(node, slot_id).is_some()
}

pub(super) fn has_unoccupied_leaf(
    node: &LayoutNode,
    sessions: &BTreeMap<String, ChildPaneSession>,
) -> bool {
    find_first_unoccupied_leaf(node, sessions).is_some()
}

pub(super) fn occupied_slot_count(
    node: &LayoutNode,
    sessions: &BTreeMap<String, ChildPaneSession>,
) -> usize {
    collect_slots(node)
        .into_iter()
        .filter(|leaf| !leaf.app_id.is_empty() && sessions.contains_key(&leaf.session_id))
        .count()
}

pub(super) fn leaf_depth(node: &LayoutNode, slot_id: &str) -> Option<usize> {
    leaf_depth_inner(node, slot_id, 0)
}

pub(super) fn leaf_depth_inner(node: &LayoutNode, slot_id: &str, depth: usize) -> Option<usize> {
    if depth >= MAX_DEPTH {
        return None;
    }
    match node {
        LayoutNode::Leaf(leaf) => (leaf.slot_id == slot_id).then_some(depth),
        LayoutNode::Split {
            children: nodes, ..
        }
        | LayoutNode::Grid { cells: nodes, .. } => nodes
            .iter()
            .find_map(|c| leaf_depth_inner(c, slot_id, depth + 1)),
        LayoutNode::SidePanel { sides, center } => sides
            .iter()
            .find_map(|s| leaf_depth_inner(&s.node, slot_id, depth + 1))
            .or_else(|| leaf_depth_inner(center, slot_id, depth + 1)),
        LayoutNode::Tabs { tabs, .. } => tabs
            .iter()
            .find_map(|t| leaf_depth_inner(&t.node, slot_id, depth + 1)),
    }
}

pub(super) fn find_leaf<'a>(node: &'a LayoutNode, slot_id: &str) -> Option<&'a LeafData> {
    match node {
        LayoutNode::Leaf(leaf) => (leaf.slot_id == slot_id).then_some(leaf),
        LayoutNode::Split {
            children: nodes, ..
        }
        | LayoutNode::Grid { cells: nodes, .. } => nodes.iter().find_map(|c| find_leaf(c, slot_id)),
        LayoutNode::SidePanel { sides, center } => sides
            .iter()
            .find_map(|s| find_leaf(&s.node, slot_id))
            .or_else(|| find_leaf(center, slot_id)),
        LayoutNode::Tabs { tabs, .. } => tabs.iter().find_map(|t| find_leaf(&t.node, slot_id)),
    }
}

pub(super) fn find_leaf_mut<'a>(
    node: &'a mut LayoutNode,
    slot_id: &str,
) -> Option<&'a mut LeafData> {
    match node {
        LayoutNode::Leaf(leaf) => (leaf.slot_id == slot_id).then_some(leaf),
        LayoutNode::Split {
            children: nodes, ..
        }
        | LayoutNode::Grid { cells: nodes, .. } => {
            nodes.iter_mut().find_map(|c| find_leaf_mut(c, slot_id))
        }
        LayoutNode::SidePanel { sides, center } => sides
            .iter_mut()
            .find_map(|s| find_leaf_mut(&mut s.node, slot_id))
            .or_else(|| find_leaf_mut(center, slot_id)),
        LayoutNode::Tabs { tabs, .. } => tabs
            .iter_mut()
            .find_map(|t| find_leaf_mut(&mut t.node, slot_id)),
    }
}

pub(super) fn find_first_unoccupied_leaf(
    node: &LayoutNode,
    sessions: &BTreeMap<String, ChildPaneSession>,
) -> Option<String> {
    collect_slots(node)
        .into_iter()
        .find(|leaf| leaf.app_id.is_empty() || !sessions.contains_key(&leaf.session_id))
        .map(|leaf| leaf.slot_id)
}

pub(super) fn bind_leaf(
    node: &mut LayoutNode,
    slot_id: &str,
    app_id: &str,
    session_id: &str,
    title: &str,
    mode: EmbedMode,
) {
    if let Some(leaf) = find_leaf_mut(node, slot_id) {
        app_id.clone_into(&mut leaf.app_id);
        session_id.clone_into(&mut leaf.session_id);
        title.clone_into(&mut leaf.title);
        leaf.mode = mode;
    }
}

pub(super) fn clear_leaf_binding(node: &mut LayoutNode, slot_id: &str) {
    if let Some(leaf) = find_leaf_mut(node, slot_id) {
        leaf.app_id.clear();
        leaf.session_id.clear();
        leaf.title.clear();
    }
}

pub(super) fn clear_all_leaf_bindings(node: &mut LayoutNode) {
    match node {
        LayoutNode::Leaf(leaf) => {
            leaf.app_id.clear();
            leaf.session_id.clear();
            leaf.title.clear();
        }
        LayoutNode::Split {
            children: nodes, ..
        }
        | LayoutNode::Grid { cells: nodes, .. } => {
            nodes.iter_mut().for_each(clear_all_leaf_bindings);
        }
        LayoutNode::SidePanel { sides, center } => {
            for side in sides {
                clear_all_leaf_bindings(&mut side.node);
            }
            clear_all_leaf_bindings(center);
        }
        LayoutNode::Tabs { tabs, .. } => {
            for tab in tabs {
                clear_all_leaf_bindings(&mut tab.node);
            }
        }
    }
}

pub(super) fn split_leaf_in_tree(
    node: &mut LayoutNode,
    target_slot_id: &str,
    dir: SplitDir,
    new_leaf: LeafData,
    depth: usize,
) -> Result<bool, LayoutError> {
    if depth >= MAX_DEPTH {
        return Err(LayoutError::MaxDepthExceeded);
    }
    match node {
        LayoutNode::Leaf(leaf) => {
            if leaf.slot_id != target_slot_id {
                return Ok(false);
            }
            if depth + 1 >= MAX_DEPTH {
                return Err(LayoutError::MaxDepthExceeded);
            }
            *node = LayoutNode::Split {
                dir,
                weights: vec![50, 50],
                children: vec![LayoutNode::Leaf(leaf.clone()), LayoutNode::Leaf(new_leaf)],
            };
            Ok(true)
        }
        LayoutNode::Split {
            children: nodes, ..
        }
        | LayoutNode::Grid { cells: nodes, .. } => {
            for child in nodes {
                if leaf_depth_inner(child, target_slot_id, depth + 1).is_some() {
                    return split_leaf_in_tree(child, target_slot_id, dir, new_leaf, depth + 1);
                }
            }
            Ok(false)
        }
        LayoutNode::SidePanel { sides, center } => {
            for side in sides {
                if leaf_depth_inner(&side.node, target_slot_id, depth + 1).is_some() {
                    return split_leaf_in_tree(
                        &mut side.node,
                        target_slot_id,
                        dir,
                        new_leaf,
                        depth + 1,
                    );
                }
            }
            split_leaf_in_tree(center, target_slot_id, dir, new_leaf, depth + 1)
        }
        LayoutNode::Tabs { tabs, .. } => {
            for tab in tabs {
                if leaf_depth_inner(&tab.node, target_slot_id, depth + 1).is_some() {
                    return split_leaf_in_tree(
                        &mut tab.node,
                        target_slot_id,
                        dir,
                        new_leaf,
                        depth + 1,
                    );
                }
            }
            Ok(false)
        }
    }
}

pub(super) fn activate_tab_containing(node: &mut LayoutNode, target_slot: &str) -> bool {
    match node {
        LayoutNode::Leaf(leaf) => leaf.slot_id == target_slot,
        LayoutNode::Split {
            children: nodes, ..
        }
        | LayoutNode::Grid { cells: nodes, .. } => nodes
            .iter_mut()
            .any(|c| activate_tab_containing(c, target_slot)),
        LayoutNode::SidePanel { sides, center } => {
            sides
                .iter_mut()
                .any(|s| activate_tab_containing(&mut s.node, target_slot))
                || activate_tab_containing(center, target_slot)
        }
        LayoutNode::Tabs {
            active_idx, tabs, ..
        } => {
            for (idx, tab) in tabs.iter_mut().enumerate() {
                if activate_tab_containing(&mut tab.node, target_slot) {
                    if let Ok(i) = u32::try_from(idx) {
                        *active_idx = i;
                    }
                    return true;
                }
            }
            false
        }
    }
}

pub(super) fn slot_viewport_in_tree(
    tree: &LayoutNode,
    slot_id: &str,
    vp: (u16, u16),
) -> (u16, u16) {
    solve(
        tree,
        LayoutRect::new(0, 0, u32::from(vp.0), u32::from(vp.1)),
    )
    .into_iter()
    .find(|s| s.slot_id == slot_id && s.active && s.rect.width > 0 && s.rect.height > 0)
    .map_or_else(
        || ChildPaneSession::clamp_viewport(vp),
        |s| rect_inner_vp(s.rect),
    )
}

pub(super) fn make_leaf(
    slot_id: String,
    app_id: &str,
    session_id: &str,
    title: &str,
    mode: EmbedMode,
) -> LeafData {
    LeafData {
        slot_id,
        app_id: app_id.to_owned(),
        session_id: session_id.to_owned(),
        title: title.to_owned(),
        min_w: 0,
        min_h: 0,
        mode,
    }
}

pub(super) fn apply_launch_placement(
    tree: &mut LayoutNode,
    placement: &LaunchPlacement,
    app_id: &str,
    session_id: &str,
    title: &str,
    mode: EmbedMode,
) -> anyhow::Result<(String, bool)> {
    match placement {
        LaunchPlacement::ExistingSlot(slot_id) => {
            bind_leaf(tree, slot_id, app_id, session_id, title, mode);
            Ok((slot_id.clone(), false))
        }
        LaunchPlacement::AutoSplit {
            parent_slot,
            dir,
            new_slot,
        } => {
            let leaf = make_leaf(new_slot.clone(), app_id, session_id, title, mode);
            split_leaf_in_tree(tree, parent_slot, *dir, leaf, 0).map_err(anyhow::Error::new)?;
            Ok((new_slot.clone(), true))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use id_core::layout::{TabBarPos, TabSpec};

    fn empty_leaf(slot_id: &str) -> LayoutNode {
        LayoutNode::Leaf(make_leaf(slot_id.to_owned(), "", "", "", EmbedMode::Embed))
    }

    #[test]
    fn leaf_count_and_contains_slot_traverse_nested_layouts() {
        let tree = LayoutNode::Split {
            dir: SplitDir::Horizontal,
            weights: vec![50, 50],
            children: vec![
                empty_leaf("left"),
                LayoutNode::Tabs {
                    bar_pos: TabBarPos::Top,
                    active_idx: 0,
                    tabs: vec![
                        TabSpec {
                            id: "t1".to_owned(),
                            label: "One".to_owned(),
                            badge: String::new(),
                            node: empty_leaf("tab-a"),
                        },
                        TabSpec {
                            id: "t2".to_owned(),
                            label: "Two".to_owned(),
                            badge: String::new(),
                            node: empty_leaf("tab-b"),
                        },
                    ],
                },
            ],
        };

        assert_eq!(leaf_count(&tree), 3);
        assert!(contains_slot(&tree, "left"));
        assert!(contains_slot(&tree, "tab-b"));
        assert!(!contains_slot(&tree, "missing"));
        assert_eq!(leaf_depth(&tree, "left"), Some(1));
        assert_eq!(leaf_depth(&tree, "tab-b"), Some(2));
        assert_eq!(leaf_depth(&tree, "missing"), None);
    }

    #[test]
    fn bind_clear_and_clear_all_update_leaf_bindings() {
        let mut tree = LayoutNode::Split {
            dir: SplitDir::Vertical,
            weights: vec![50, 50],
            children: vec![empty_leaf("a"), empty_leaf("b")],
        };

        bind_leaf(
            &mut tree,
            "a",
            "files",
            "sess-1",
            "Files",
            EmbedMode::Integrate,
        );
        bind_leaf(&mut tree, "b", "notes", "sess-2", "Notes", EmbedMode::Embed);

        let a = find_leaf(&tree, "a").unwrap();
        assert_eq!(a.app_id, "files");
        assert_eq!(a.session_id, "sess-1");
        assert_eq!(a.title, "Files");
        assert_eq!(a.mode, EmbedMode::Integrate);

        clear_leaf_binding(&mut tree, "a");
        let a_cleared = find_leaf(&tree, "a").unwrap();
        assert!(a_cleared.app_id.is_empty());
        assert!(a_cleared.session_id.is_empty());
        assert!(a_cleared.title.is_empty());
        assert_eq!(find_leaf(&tree, "b").unwrap().app_id, "notes");

        clear_all_leaf_bindings(&mut tree);
        assert!(find_leaf(&tree, "b").unwrap().app_id.is_empty());
    }

    #[test]
    fn split_leaf_in_tree_splits_target_and_enforces_max_depth() {
        let mut tree = empty_leaf("root");
        let new_leaf = make_leaf("pane-2".to_owned(), "term", "s2", "Term", EmbedMode::Embed);
        let split = split_leaf_in_tree(&mut tree, "root", SplitDir::Horizontal, new_leaf, 0)
            .expect("root split should succeed");
        assert!(split);
        assert_eq!(leaf_count(&tree), 2);
        assert!(contains_slot(&tree, "root"));
        assert!(contains_slot(&tree, "pane-2"));

        let missing = split_leaf_in_tree(
            &mut tree,
            "unknown",
            SplitDir::Vertical,
            make_leaf("pane-3".to_owned(), "", "", "", EmbedMode::Embed),
            0,
        )
        .expect("missing slot should return Ok(false)");
        assert!(!missing);

        let err = split_leaf_in_tree(
            &mut tree,
            "root",
            SplitDir::Vertical,
            make_leaf("pane-4".to_owned(), "", "", "", EmbedMode::Embed),
            MAX_DEPTH,
        )
        .unwrap_err();
        assert!(matches!(err, LayoutError::MaxDepthExceeded));
    }

    #[test]
    fn activate_tab_containing_selects_matching_tab_index() {
        let mut tree = LayoutNode::Tabs {
            bar_pos: TabBarPos::Top,
            active_idx: 0,
            tabs: vec![
                TabSpec {
                    id: "t0".to_owned(),
                    label: "First".to_owned(),
                    badge: String::new(),
                    node: empty_leaf("slot-0"),
                },
                TabSpec {
                    id: "t1".to_owned(),
                    label: "Second".to_owned(),
                    badge: String::new(),
                    node: empty_leaf("slot-1"),
                },
            ],
        };

        assert!(activate_tab_containing(&mut tree, "slot-1"));
        match &tree {
            LayoutNode::Tabs { active_idx, .. } => assert_eq!(*active_idx, 1),
            _ => panic!("expected Tabs node"),
        }
        assert!(!activate_tab_containing(&mut tree, "nonexistent"));
    }
}
