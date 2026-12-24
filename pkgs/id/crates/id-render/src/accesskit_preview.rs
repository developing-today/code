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

fn collect(source: &A11yNode, nodes: &mut Vec<(NodeId, Node)>) -> NodeId {
    let index = nodes.len();
    let id = NodeId(index as u64);
    let role = match source.kind.as_str() {
        "button" => Role::Button,
        "heading" => Role::Heading,
        "image" => Role::Image,
        "link" => Role::Link,
        "list" => Role::List,
        "item" => Role::ListItem,
        "table" => Role::Table,
        "row" => Role::Row,
        "cell" if source.role == "columnheader" => Role::ColumnHeader,
        "cell" => Role::Cell,
        "preference" => match source.role.as_str() {
            "checkbox" => Role::CheckBox,
            "combobox" => Role::ComboBox,
            "textbox" => Role::TextInput,
            "spinbutton" => Role::SpinButton,
            _ => Role::Group,
        },
        "status-bar" => Role::Status,
        "text" => Role::Label,
        _ => Role::Group,
    };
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
        .map(|child| collect(child, nodes))
        .collect();
    nodes[index].1.set_children(children);
    id
}
