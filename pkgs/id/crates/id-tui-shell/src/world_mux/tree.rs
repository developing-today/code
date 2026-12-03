//! Workspace layout-tree helpers for [`super::WorldPaneMux`]: finding,
//! binding, splitting and activating leaves in the recursive
//! [`LayoutNode`] tree. Split out of `world_mux.rs` to keep it under the
//! F11.10 production-line limit (#1411).

use std::collections::BTreeMap;

use id_core::layout::{
    EmbedMode, LayoutError, LayoutNode, LeafData, MAX_DEPTH, Rect as LayoutRect, SplitDir,
    collect_slots, solve,
};

use super::{ChildPaneSession, LaunchPlacement, rect_inner_vp};

pub(super) fn first_slot_id(tree: &LayoutNode) -> Option<String> {
    collect_slots(tree).first().map(|leaf| leaf.slot_id.clone())
}

pub(super) fn leaf_depth(node: &LayoutNode, slot_id: &str) -> Option<usize> {
    leaf_depth_inner(node, slot_id, 0)
}

fn leaf_depth_inner(node: &LayoutNode, slot_id: &str, depth: usize) -> Option<usize> {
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

fn find_leaf_mut<'a>(node: &'a mut LayoutNode, slot_id: &str) -> Option<&'a mut LeafData> {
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
