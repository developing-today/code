#![cfg(feature = "accesskit-preview")]
#![allow(clippy::unwrap_used)]

//! Headless evidence for initial AccessKit tree shape, not a platform test.

use accesskit::{Live, NodeId, Role, TreeId};
use id_render::accesskit_preview::initial_tree;
use id_render::tooling::{Artefact, TargetOutcome, TargetPlan, preview};

#[test]
fn accesskit_preview_keeps_order_and_named_controls_without_live_focus() {
    let fixture = r#"<document version="1"><page title="Settings">
        <heading level="1">Settings</heading>
        <form action="save"><button action="save">Save</button></form>
    </page></document>"#;
    let result = preview(fixture, &[TargetPlan::new("mac")]).unwrap();
    let artifact = match result.outcome("mac").unwrap() {
        TargetOutcome::Rendered {
            artefact: Artefact::Native(artifact),
            ..
        } => artifact,
        other => unreachable!("unexpected result: {other:?}"),
    };
    let update = initial_tree(artifact);
    assert_eq!(update.tree_id, TreeId::ROOT);
    assert_eq!(update.tree.unwrap().root, NodeId(0));
    assert_eq!(update.focus, NodeId(0));
    assert_eq!(update.nodes.len(), 5);
    assert_eq!(update.nodes[0].1.children(), [NodeId(1)]);
    assert_eq!(update.nodes[1].1.children(), [NodeId(2), NodeId(3)]);
    assert_eq!(update.nodes[2].1.role(), Role::Heading);
    assert_eq!(update.nodes[2].1.label(), Some("Settings"));
    assert_eq!(update.nodes[3].1.children(), [NodeId(4)]);
    assert_eq!(update.nodes[4].1.role(), Role::Button);
    assert_eq!(update.nodes[4].1.label(), Some("Save"));
}

#[test]
fn accesskit_preview_preserves_list_structure_and_item_order() {
    let fixture = r#"<document version="1"><page title="Checklist">
        <list kind="ordered"><item>Pack radio</item><item>Check battery</item></list>
    </page></document>"#;
    let result = preview(fixture, &[TargetPlan::new("mac")]).unwrap();
    let artifact = match result.outcome("mac").unwrap() {
        TargetOutcome::Rendered {
            artefact: Artefact::Native(artifact),
            ..
        } => artifact,
        other => unreachable!("unexpected result: {other:?}"),
    };
    let update = initial_tree(artifact);
    let list = &update.nodes[2].1;
    assert_eq!(list.role(), Role::List);
    assert_eq!(list.children(), [NodeId(3), NodeId(4)]);
    let entries = &update.nodes[3..5];
    assert_eq!(entries[0].1.role(), Role::ListItem);
    assert_eq!(entries[0].1.label(), Some("Pack radio"));
    assert_eq!(entries[1].1.role(), Role::ListItem);
    assert_eq!(entries[1].1.label(), Some("Check battery"));
}

#[test]
fn accesskit_preview_preserves_table_and_header_roles() {
    use id_render::tooling::compare_web_native_roles;

    let fixture = r#"<document version="1"><page title="Inventory">
        <table title="Counts">
            <row><cell kind="header">Item</cell></row>
            <row><cell kind="data">Radio</cell></row>
        </table>
    </page></document>"#;
    let result = preview(fixture, &[TargetPlan::new("mac"), TargetPlan::new("web")]).unwrap();
    let native = match result.outcome("mac").unwrap() {
        TargetOutcome::Rendered {
            artefact: Artefact::Native(artifact),
            ..
        } => artifact,
        other => unreachable!("unexpected result: {other:?}"),
    };
    let web = match result.outcome("web").unwrap() {
        TargetOutcome::Rendered {
            artefact: Artefact::Web(artifact),
            ..
        } => artifact,
        other => unreachable!("unexpected result: {other:?}"),
    };
    assert!(compare_web_native_roles(web, native).is_empty());
    let update = initial_tree(native);
    assert_eq!(update.nodes[2].1.role(), Role::Table);
    assert_eq!(update.nodes[2].1.label(), Some("Counts"));
    assert_eq!(update.nodes[2].1.children(), [NodeId(3), NodeId(5)]);
    assert_eq!(update.nodes[3].1.role(), Role::Row);
    assert_eq!(update.nodes[4].1.role(), Role::ColumnHeader);
    assert_eq!(update.nodes[4].1.label(), Some("Item"));
    assert_eq!(update.nodes[5].1.role(), Role::Row);
    assert_eq!(update.nodes[6].1.role(), Role::Cell);
    assert_eq!(update.nodes[6].1.label(), Some("Radio"));
}

#[test]
fn accesskit_preview_preserves_preference_roles_and_labels() {
    let fixture = r#"<document version="1"><page title="Preferences"><settings title="Display">
        <preference kind="toggle" label="Grid" bind="grid"></preference>
        <preference kind="choice" label="Theme" bind="theme" options="themeOptions"></preference>
        <preference kind="text" label="Name" bind="name"></preference>
        <preference kind="number" label="Width" bind="width"></preference>
    </settings></page></document>"#;
    let result = preview(fixture, &[TargetPlan::new("mac"), TargetPlan::new("web")]).unwrap();
    let native = match result.outcome("mac").unwrap() {
        TargetOutcome::Rendered {
            artefact: Artefact::Native(artifact),
            ..
        } => artifact,
        other => unreachable!("unexpected result: {other:?}"),
    };
    let web = match result.outcome("web").unwrap() {
        TargetOutcome::Rendered {
            artefact: Artefact::Web(artifact),
            ..
        } => artifact,
        other => unreachable!("unexpected result: {other:?}"),
    };
    assert!(id_render::tooling::compare_web_native_roles(web, native).is_empty());

    let update = initial_tree(native);
    let controls = update
        .nodes
        .iter()
        .filter_map(|(_, node)| match node.role() {
            Role::CheckBox | Role::ComboBox | Role::TextInput | Role::SpinButton => {
                Some((node.role(), node.label()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        controls,
        [
            (Role::CheckBox, Some("Grid")),
            (Role::ComboBox, Some("Theme")),
            (Role::TextInput, Some("Name")),
            (Role::SpinButton, Some("Width")),
        ]
    );
}

#[test]
fn accesskit_preview_preserves_authored_heading_hierarchy() {
    let fixture = r#"<document version="1"><page title="Outline">
        <heading level="1">Title</heading>
        <heading level="3">Detail</heading>
        <heading level="6">Deep detail</heading>
        <form action="save"><button action="save">Save</button></form>
    </page></document>"#;
    let result = preview(fixture, &[TargetPlan::new("mac")]).unwrap();
    let artifact = match result.outcome("mac").unwrap() {
        TargetOutcome::Rendered {
            artefact: Artefact::Native(artifact),
            ..
        } => artifact,
        other => unreachable!("unexpected result: {other:?}"),
    };
    let update = initial_tree(artifact);
    let headings = update
        .nodes
        .iter()
        .filter_map(|(_, node)| {
            (node.role() == Role::Heading).then(|| (node.label(), node.level()))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        headings,
        [
            (Some("Title"), Some(1)),
            (Some("Detail"), Some(3)),
            (Some("Deep detail"), Some(6)),
        ]
    );
    assert!(
        update
            .nodes
            .iter()
            .all(|(_, node)| node.role() == Role::Heading || node.level().is_none())
    );
}

#[test]
fn accesskit_preview_preserves_semantic_status_metadata() {
    let fixture = r#"<document version="1"><page title="Transfer">
        <status-bar title="Upload status">Waiting for connection</status-bar>
    </page></document>"#;
    for target in ["mac", "windows", "gnome"] {
        let result = preview(fixture, &[TargetPlan::new(target)]).unwrap();
        let artifact = match result.outcome(target).unwrap() {
            TargetOutcome::Rendered {
                artefact: Artefact::Native(artifact),
                ..
            } => artifact,
            other => unreachable!("unexpected result: {other:?}"),
        };
        let update = initial_tree(artifact);
        let statuses = update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == Role::Status)
            .map(|(_, node)| (node.label(), node.live(), node.is_live_atomic()))
            .collect::<Vec<_>>();
        assert_eq!(
            statuses,
            [(Some("Upload status"), Some(Live::Polite), true)],
            "{target}"
        );
        assert_eq!(update.focus, NodeId(0), "{target}");
    }
}
