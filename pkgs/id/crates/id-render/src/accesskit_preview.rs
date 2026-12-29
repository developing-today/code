//! Convert an existing native accessibility artifact into a headless
//! initial [AccessKit](https://docs.rs/accesskit/0.24.1/accesskit/struct.TreeUpdate.html)
//! snapshot. This does not install an adapter or emit live updates.

use accesskit::{Live, Node, NodeId, Role, Tree, TreeId, TreeUpdate};

use crate::lower_native::{A11yNode, NativeArtefact};

/// Project a fresh tree in document order. IDs are local to this snapshot:
/// do not reuse them for incremental platform updates. Root focus denotes
/// that this offline preview has no observed focused control.
#[must_use]
pub fn initial_tree(artifact: &NativeArtefact) -> TreeUpdate {
    let mut nodes = Vec::new();
    let root = collect(&artifact.a11y, &mut nodes);
    TreeUpdate {
        nodes,
        tree: Some(Tree::new(root)),
        tree_id: TreeId::ROOT,
        focus: root,
    }
}

/// Map a lowered element `kind` and semantic `role` to its AccessKit [`Role`].
#[must_use]
pub fn role_for_node(kind: &str, role: &str) -> Role {
    match kind {
        "button" => Role::Button,
        "heading" => Role::Heading,
        "image" => Role::Image,
        "link" => Role::Link,
        "list" => Role::List,
        "item" => Role::ListItem,
        "table" => Role::Table,
        "row" => Role::Row,
        "cell" if role == "columnheader" => Role::ColumnHeader,
        "cell" => Role::Cell,
        "preference" => match role {
            "checkbox" => Role::CheckBox,
            "combobox" => Role::ComboBox,
            "textbox" => Role::TextInput,
            "spinbutton" => Role::SpinButton,
            _ => Role::Group,
        },
        "status-bar" => Role::Status,
        "text" => Role::Label,
        _ => Role::Group,
    }
}

/// Number of projected AccessKit nodes contained in a snapshot update.
#[must_use]
pub fn node_count(update: &TreeUpdate) -> usize {
    update.nodes.len()
}

fn collect(source: &A11yNode, nodes: &mut Vec<(NodeId, Node)>) -> NodeId {
    let index = nodes.len();
    let id = NodeId(index as u64);
    let role = role_for_node(&source.kind, &source.role);
    let mut node = Node::new(role);
    if role == Role::Heading
        && let Some(level) = source.heading_level
    {
        node.set_level(level.into());
    }
    if role == Role::Status {
        node.set_live(Live::Polite);
        node.set_live_atomic();
    }
    if !source.name.is_empty() {
        if role == Role::Label {
            node.set_value(source.name.clone());
        } else {
            node.set_label(source.name.clone());
        }
    }
    nodes.push((id, node));
    let children: Vec<_> = source
        .children
        .iter()
        // An unnamed leaf image has no spoken content, like HTML alt="".
        // Keep the visual artifact intact and preserve meaningful siblings.
        .filter(|child| {
            !(child.kind == "image" && child.name.trim().is_empty() && child.children.is_empty())
        })
        .map(|child| collect(child, nodes))
        .collect();
    nodes[index].1.set_children(children);
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower_native::NativeElement;

    #[test]
    fn role_for_node_maps_semantic_kinds_and_preferences() {
        assert_eq!(role_for_node("button", "button"), Role::Button);
        assert_eq!(role_for_node("heading", "heading"), Role::Heading);
        assert_eq!(role_for_node("image", "img"), Role::Image);
        assert_eq!(role_for_node("link", "link"), Role::Link);
        assert_eq!(role_for_node("list", "list"), Role::List);
        assert_eq!(role_for_node("item", "listitem"), Role::ListItem);
        assert_eq!(role_for_node("table", "table"), Role::Table);
        assert_eq!(role_for_node("row", "row"), Role::Row);
        assert_eq!(role_for_node("cell", "columnheader"), Role::ColumnHeader);
        assert_eq!(role_for_node("cell", "cell"), Role::Cell);
        assert_eq!(role_for_node("preference", "checkbox"), Role::CheckBox);
        assert_eq!(role_for_node("preference", "combobox"), Role::ComboBox);
        assert_eq!(role_for_node("preference", "textbox"), Role::TextInput);
        assert_eq!(role_for_node("preference", "spinbutton"), Role::SpinButton);
        assert_eq!(role_for_node("preference", "other"), Role::Group);
        assert_eq!(role_for_node("status-bar", "status"), Role::Status);
        assert_eq!(role_for_node("text", "text"), Role::Label);
        assert_eq!(role_for_node("unknown", "group"), Role::Group);
    }

    #[test]
    fn initial_tree_projects_document_order_and_node_count() {
        let artifact = NativeArtefact {
            platform: "mac".to_string(),
            root: NativeElement {
                path: "/0".to_string(),
                kind: "panel".to_string(),
                control: "NSView".to_string(),
                role: "group".to_string(),
                children: Vec::new(),
            },
            control_sequence: Vec::new(),
            a11y: A11yNode {
                path: "/0".to_string(),
                kind: "panel".to_string(),
                role: "group".to_string(),
                name: "Settings".to_string(),
                heading_level: None,
                children: vec![
                    A11yNode {
                        path: "/0/0".to_string(),
                        kind: "heading".to_string(),
                        role: "heading".to_string(),
                        name: "Sync".to_string(),
                        heading_level: Some(1),
                        children: Vec::new(),
                    },
                    A11yNode {
                        path: "/0/1".to_string(),
                        kind: "status-bar".to_string(),
                        role: "status".to_string(),
                        name: "Connected".to_string(),
                        heading_level: None,
                        children: Vec::new(),
                    },
                    A11yNode {
                        path: "/0/2".to_string(),
                        kind: "text".to_string(),
                        role: "text".to_string(),
                        name: "Ready".to_string(),
                        heading_level: None,
                        children: Vec::new(),
                    },
                    A11yNode {
                        path: "/0/3".to_string(),
                        kind: "image".to_string(),
                        role: "img".to_string(),
                        name: " \t ".to_string(),
                        heading_level: None,
                        children: Vec::new(),
                    },
                    A11yNode {
                        path: "/0/4".to_string(),
                        kind: "button".to_string(),
                        role: "button".to_string(),
                        name: "Sync now".to_string(),
                        heading_level: None,
                        children: Vec::new(),
                    },
                    A11yNode {
                        path: "/0/5".to_string(),
                        kind: "image".to_string(),
                        role: "img".to_string(),
                        name: "Connection trend chart".to_string(),
                        heading_level: None,
                        children: Vec::new(),
                    },
                ],
            },
        };

        let update = initial_tree(&artifact);
        assert_eq!(node_count(&update), 6);
        assert_eq!(artifact.a11y.children.len(), 6);
        assert_eq!(update.focus, NodeId(0));
        assert_eq!(update.nodes[0].1.role(), Role::Group);
        assert_eq!(update.nodes[1].1.role(), Role::Heading);
        assert_eq!(update.nodes[1].1.level(), Some(1));
        assert_eq!(update.nodes[2].1.role(), Role::Status);
        assert_eq!(update.nodes[2].1.live(), Some(Live::Polite));
        assert_eq!(update.nodes[3].1.role(), Role::Label);
        assert_eq!(update.nodes[3].1.value(), Some("Ready"));
        assert_eq!(update.nodes[4].1.role(), Role::Button);
        assert_eq!(update.nodes[4].1.label(), Some("Sync now"));
        assert_eq!(update.nodes[5].1.role(), Role::Image);
        assert_eq!(update.nodes[5].1.label(), Some("Connection trend chart"));
    }
}
