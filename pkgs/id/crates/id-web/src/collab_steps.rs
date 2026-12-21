//! Server-side contract for collaborative-editing steps (#1618 slice 1).
//!
//! The collab server is the authority for a document's step history:
//! every client replays that history from version 0 on join, and
//! `ProseMirror`'s `receiveTransaction` cannot skip a step in the middle
//! of it. A step the server stores but no client can apply therefore
//! poisons the document for every current and future client.
//!
//! This module is the first, fail-closed line of defence. Before a batch
//! is stored, each step must:
//!
//! - be a JSON object with a `stepType` the editor knows (`replace`,
//!   `replaceAround`, `addMark`, `removeMark`, `addNodeMark`,
//!   `removeNodeMark`, `attr`, `docAttr`);
//! - carry the position fields that step type needs, as non-negative
//!   integers, in the order the step type requires;
//! - name only node and mark types that exist in the schema of the
//!   document's content mode (the rich schema, or the raw code-block
//!   schema), with well-formed slice content;
//! - stay inside the document as it stands at that point in the batch.
//!   The server tracks the document's content size from the base
//!   document and every accepted step, so an out-of-range position is
//!   refused even when the step is otherwise well formed.
//!
//! Slice nodes are also checked against the content expressions of
//! `editor.ts`: each container node may hold only the child types its
//! expression admits (a `paragraph` holds inline nodes, a `table` holds
//! rows, a row holds cells, a cell holds paragraphs, and so on). Only
//! child types are checked, never minimum counts or ordering, so the
//! open, partial nodes a slice legitimately carries stay valid.
//!
//! A slice's open depths are checked against the slice itself: an
//! `openStart`/`openEnd` claims that many nodes are cut through on
//! that side, so the fragment must have that many openable (non-leaf)
//! nodes down its first/last-child chain — the bound `ProseMirror`'s
//! own `Slice.maxOpen` computes, and the condition its `Slice`
//! constructor documents. A depth past that bound (a lone text node
//! claiming `openStart: 1`, an empty paragraph claiming 2) is a slice
//! no cut can produce; `replace` throws for it on every client.
//!
//! Marks are also checked where they appear, not only that they
//! exist: `editor.ts` declares `code_block` with `marks: ""` in both
//! schemas, so no mark may ride on the text inside a code block. The
//! editor can never produce marked code text, and a stored step
//! carrying it fails content checking when clients apply it.
//!
//! A mark's own required attrs are checked too: the `link` mark of
//! `prosemirror-schema-basic` declares `attrs: {href: {}, title:
//! {default: null}}` — `href` has no default, so `prosemirror-model`
//! refuses a link mark without a string `href` when a client parses
//! the step (`Mark.fromJSON`). A stored href-less link mark therefore
//! throws on every receiving client, in a step's `mark` field and in
//! a slice node's `marks` alike.
//!
//! The same mark's optional `title` attr is type-checked the same
//! way: `prosemirror-schema-basic` declares it `validate:
//! "string|null"` (and `editor.ts` never updates the link mark, so
//! the validation is live in the editor schema), so
//! `prosemirror-model` refuses a link mark whose `title` is present
//! but neither a string nor null when a client parses the step. An
//! absent `title` falls back to the declared default and stays
//! valid — only a present, wrongly-typed one poisons the step.
//!
//! A node's own required attrs are checked the same way: the
//! `image` node of `editor.ts` declares `attrs: {src: {}, alt:
//! {default: null}, …}` — `src` is the only node attr in either
//! editor schema with no default, so `prosemirror-model` refuses an
//! image without a string `src` when a client parses the step
//! (`Node.fromJSON`). A stored src-less image therefore throws on
//! every receiving client.
//!
//! Node attrs with a declared type are checked the same way:
//! `prosemirror-schema-basic` gives `heading` a `level` attr with
//! `validate: "number"` and `prosemirror-schema-list` gives
//! `ordered_list` an `order` attr the same way (`editor.ts` keeps
//! both validations), so `prosemirror-model` refuses a heading or
//! ordered list whose `level`/`order` is present but not a number
//! when a client parses the step (`Node.fromJSON`). Both attrs
//! declare defaults, so an absent attr is fine — only a present,
//! wrongly-typed one poisons the step.
//!
//! The final stage is application against the evolving document
//! itself ([`check_steps_in_doc`]): the server keeps a token model of
//! the document — the base document plus every accepted step — and
//! replays each step against it the way `ProseMirror`'s
//! `Step.apply` would, refusing whatever a client would refuse: a
//! slice whose open depths do not line up with the depths of the
//! positions it joins, nodes that cannot be joined onto each other,
//! content a rebuilt node may not hold (including marks on children
//! of a node whose mark set is empty, like the document node itself),
//! a `structure` replace over content, a `replaceAround` whose gap
//! is not flat or whose content does not fit the gap, and `attr` /
//! node-mark steps that name no node, a text node, or an attr value
//! the node's type cannot hold. A refused step leaves the model —
//! and so the stored history — untouched, so the document a step is
//! checked against is always the document every client would have.

use serde_json::{Map, Value};

use super::content_mode::ContentMode;

/// The deepest node nesting accepted inside a step's slice. Real
/// documents nest a few levels; this bounds recursion on hostile input.
const MAX_NODE_DEPTH: usize = 128;

/// Node types of the rich editor schema (`richSchema` in
/// `web/src/editor.ts`: prosemirror-schema-basic, prosemirror-schema-list
/// and the GFM extensions).
const RICH_NODES: &[&str] = &[
    "doc",
    "paragraph",
    "blockquote",
    "horizontal_rule",
    "heading",
    "code_block",
    "text",
    "image",
    "hard_break",
    "ordered_list",
    "bullet_list",
    "list_item",
    "task_list",
    "task_list_item",
    "table",
    "table_row",
    "table_cell",
    "table_header",
    "html_inline",
    "front_matter",
    "footnote_reference",
    "footnote_definition",
];

/// Rich-schema node types with no content (`ProseMirror` leaf nodes,
/// size 1). `text` is sized by its text instead.
const RICH_LEAVES: &[&str] = &[
    "horizontal_rule",
    "image",
    "hard_break",
    "html_inline",
    "front_matter",
    "footnote_reference",
];

/// Mark types of the rich editor schema.
const RICH_MARKS: &[&str] = &["link", "em", "strong", "code", "strikethrough"];

/// Node types of the raw (code-block only) editor schema.
const RAW_NODES: &[&str] = &["doc", "text", "code_block"];

/// The node and mark types a document's editor schema allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepSchema {
    nodes: &'static [&'static str],
    leaves: &'static [&'static str],
    marks: &'static [&'static str],
}

impl StepSchema {
    /// The schema the editor uses for `mode`, or `None` for a mode the
    /// editor never edits (media and binary files).
    #[must_use]
    pub const fn for_mode(mode: ContentMode) -> Option<Self> {
        match mode {
            ContentMode::Rich | ContentMode::Markdown | ContentMode::Plain => Some(Self {
                nodes: RICH_NODES,
                leaves: RICH_LEAVES,
                marks: RICH_MARKS,
            }),
            ContentMode::Raw => Some(Self {
                nodes: RAW_NODES,
                leaves: &[],
                marks: &[],
            }),
            ContentMode::Media(_) | ContentMode::Binary => None,
        }
    }

    fn has_node(&self, name: &str) -> bool {
        self.nodes.contains(&name)
    }

    fn is_leaf(&self, name: &str) -> bool {
        self.leaves.contains(&name)
    }

    fn has_mark(&self, name: &str) -> bool {
        self.marks.contains(&name)
    }
}

/// Why a batch of steps was refused: the index of the first bad step in
/// the batch and what is wrong with it. Nothing in a refused batch is
/// stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRefusal {
    /// Index of the refused step within its batch.
    pub index: usize,
    /// What is wrong with the step.
    pub reason: String,
}

impl std::fmt::Display for StepRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invalid step {}: {}", self.index, self.reason)
    }
}

/// The content size of a `ProseMirror` document, as `doc.content.size`.
///
/// This sizes the server's base document, which the server produced
/// itself (or read from a stored `ProseMirror` file), so it is
/// permissive: unknown node types count as empty non-leaf nodes and
/// nesting beyond the depth bound counts as nothing.
#[must_use]
pub fn document_content_size(doc: &Value, mode: ContentMode) -> u64 {
    let leaves: &[&str] = match StepSchema::for_mode(mode) {
        Some(schema) => schema.leaves,
        None => &[],
    };
    doc.get("content")
        .and_then(Value::as_array)
        .map_or(0, |content| {
            content
                .iter()
                .map(|node| permissive_node_size(node, leaves, 0))
                .fold(0, u64::saturating_add)
        })
}

fn permissive_node_size(node: &Value, leaves: &[&str], depth: usize) -> u64 {
    if depth > MAX_NODE_DEPTH {
        return 0;
    }
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "text" {
        return node
            .get("text")
            .and_then(Value::as_str)
            .map_or(0, utf16_len);
    }
    if let Some(content) = node.get("content").and_then(Value::as_array) {
        return content
            .iter()
            .map(|child| permissive_node_size(child, leaves, depth + 1))
            .fold(2, u64::saturating_add);
    }
    if leaves.contains(&kind) { 1 } else { 2 }
}

/// Check a batch of steps against the document as it stands, with
/// content size `size`, under `schema`.
///
/// Each step is checked against the size left by the steps before it,
/// so a batch is accepted or refused as a whole. Returns the document's
/// content size after the whole batch.
///
/// # Errors
///
/// Returns the first refused step's index and reason.
pub fn check_steps(schema: StepSchema, size: u64, steps: &[Value]) -> Result<u64, StepRefusal> {
    steps
        .iter()
        .enumerate()
        .try_fold(size, |size, (index, step)| {
            check_step(schema, size, step).map_err(|reason| StepRefusal { index, reason })
        })
}

/// Check one step against a document of content size `size`; returns
/// the content size after it.
fn check_step(schema: StepSchema, size: u64, step: &Value) -> Result<u64, String> {
    let Some(step) = step.as_object() else {
        return Err("step is not a JSON object".to_owned());
    };
    let Some(step_type) = step.get("stepType").and_then(Value::as_str) else {
        return Err("step has no string `stepType`".to_owned());
    };
    match step_type {
        "replace" => {
            let from = position(step, "from")?;
            let to = position(step, "to")?;
            ordered(&[("from", from), ("to", to)], size)?;
            let slice = slice_size(schema, step.get("slice"))?;
            Ok(size - (to - from) + slice)
        }
        "replaceAround" => {
            let from = position(step, "from")?;
            let gap_from = position(step, "gapFrom")?;
            let gap_to = position(step, "gapTo")?;
            let to = position(step, "to")?;
            let insert = position(step, "insert")?;
            ordered(
                &[
                    ("from", from),
                    ("gapFrom", gap_from),
                    ("gapTo", gap_to),
                    ("to", to),
                ],
                size,
            )?;
            let slice = slice_size(schema, step.get("slice"))?;
            if insert > slice {
                return Err(format!(
                    "`insert` {insert} is past the end of the slice (size {slice})"
                ));
            }
            Ok(size - (to - from) + slice + (gap_to - gap_from))
        }
        "addMark" | "removeMark" => {
            let from = position(step, "from")?;
            let to = position(step, "to")?;
            ordered(&[("from", from), ("to", to)], size)?;
            check_mark(schema, step.get("mark"))?;
            Ok(size)
        }
        "addNodeMark" | "removeNodeMark" => {
            node_position(step, size)?;
            check_mark(schema, step.get("mark"))?;
            Ok(size)
        }
        "attr" => {
            node_position(step, size)?;
            attr_name(step)?;
            Ok(size)
        }
        "docAttr" => {
            attr_name(step)?;
            Ok(size)
        }
        other => Err(format!("unknown step type `{other}`")),
    }
}

fn position(step: &Map<String, Value>, field: &str) -> Result<u64, String> {
    step.get(field)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("`{field}` must be a non-negative integer"))
}

/// Positions that must not decrease, all inside a document of content
/// size `size`.
fn ordered(fields: &[(&str, u64)], size: u64) -> Result<(), String> {
    let mut previous: Option<(&str, u64)> = None;
    for &(name, value) in fields {
        if let Some((before, before_value)) = previous
            && value < before_value
        {
            return Err(format!(
                "`{name}` {value} is before `{before}` {before_value}"
            ));
        }
        previous = Some((name, value));
    }
    if let Some(&(name, value)) = fields.last()
        && value > size
    {
        return Err(format!(
            "`{name}` {value} is past the end of the document (size {size})"
        ));
    }
    Ok(())
}

/// The `pos` of a step that targets the node starting there.
fn node_position(step: &Map<String, Value>, size: u64) -> Result<u64, String> {
    let pos = position(step, "pos")?;
    if pos >= size {
        return Err(format!(
            "`pos` {pos} does not point at a node in the document (size {size})"
        ));
    }
    Ok(pos)
}

fn attr_name(step: &Map<String, Value>) -> Result<(), String> {
    match step.get("attr").and_then(Value::as_str) {
        Some(name) if !name.is_empty() => Ok(()),
        _ => Err("`attr` must be a non-empty string".to_owned()),
    }
}

fn check_mark(schema: StepSchema, mark: Option<&Value>) -> Result<(), String> {
    let Some(mark) = mark.and_then(Value::as_object) else {
        return Err("`mark` must be a JSON object".to_owned());
    };
    let Some(kind) = mark.get("type").and_then(Value::as_str) else {
        return Err("mark has no string `type`".to_owned());
    };
    if !schema.has_mark(kind) {
        return Err(format!("unknown mark type `{kind}`"));
    }
    match mark.get("attrs") {
        None | Some(Value::Object(_) | Value::Null) => {}
        Some(_) => return Err(format!("mark `{kind}` has non-object `attrs`")),
    }
    // `prosemirror-schema-basic` gives the link mark's `href` attr no
    // default, so a link mark without a string `href` cannot be
    // parsed by any client (`Mark.fromJSON` throws). Other marks
    // declare no required attrs.
    if kind == "link" {
        let has_string_href = mark
            .get("attrs")
            .and_then(Value::as_object)
            .and_then(|attrs| attrs.get("href"))
            .is_some_and(Value::is_string);
        if !has_string_href {
            return Err("mark `link` needs a string `href` attr".to_owned());
        }
        // The link mark's `title` attr declares `validate:
        // "string|null"` in `prosemirror-schema-basic` (kept by
        // `editor.ts`, which never updates the link mark), so a
        // present title of any other type cannot be parsed by any
        // client (`Mark.fromJSON` throws). An absent title takes
        // the declared default (`null`) and stays valid.
        if let Some(title) = mark
            .get("attrs")
            .and_then(Value::as_object)
            .and_then(|attrs| attrs.get("title"))
            && !(title.is_string() || title.is_null())
        {
            return Err("mark `link` needs a string or null `title` attr".to_owned());
        }
    }
    Ok(())
}

/// The size of a step's slice (`Slice.size`): its content's size less
/// its open depths. A missing or null slice is the empty slice.
fn slice_size(schema: StepSchema, slice: Option<&Value>) -> Result<u64, String> {
    let slice = match slice {
        None | Some(Value::Null) => return Ok(0),
        Some(Value::Object(slice)) => slice,
        Some(_) => return Err("`slice` must be a JSON object".to_owned()),
    };
    let nodes: &[Value] = match slice.get("content") {
        None | Some(Value::Null) => &[],
        Some(Value::Array(nodes)) => nodes,
        Some(_) => return Err("slice `content` must be an array".to_owned()),
    };
    let content = fragment_size(schema, nodes, 0)?;
    let open_start = optional_depth(slice, "openStart")?;
    let open_end = optional_depth(slice, "openEnd")?;
    check_open_depth("openStart", open_start, openable_depth(schema, nodes, true))?;
    check_open_depth("openEnd", open_end, openable_depth(schema, nodes, false))?;
    content
        .checked_sub(open_start)
        .and_then(|rest| rest.checked_sub(open_end))
        .ok_or_else(|| {
            format!(
                "slice open depths ({open_start} + {open_end}) exceed its content size {content}"
            )
        })
}

fn optional_depth(slice: &Map<String, Value>, field: &str) -> Result<u64, String> {
    match slice.get(field) {
        None | Some(Value::Null) => Ok(0),
        Some(value) => value
            .as_u64()
            .ok_or_else(|| format!("slice `{field}` must be a non-negative integer")),
    }
}

/// The depth to which a fragment can be open on one side: the number
/// of non-leaf nodes down its first-child (start) or last-child (end)
/// chain. This is `ProseMirror`'s `Slice.maxOpen` bound — text and
/// leaf nodes cannot be cut through, and an empty container is open
/// exactly one level. The fragment has already been validated by
/// [`fragment_size`], so malformed nodes simply end the chain.
fn openable_depth(schema: StepSchema, nodes: &[Value], start: bool) -> u64 {
    let mut depth = 0;
    let mut current = if start { nodes.first() } else { nodes.last() };
    while let Some(node) = current {
        let Some(kind) = node.get("type").and_then(Value::as_str) else {
            break;
        };
        if kind == "text" || schema.is_leaf(kind) {
            break;
        }
        depth += 1;
        let children = node.get("content").and_then(Value::as_array);
        current = match children {
            Some(children) if start => children.first(),
            Some(children) => children.last(),
            None => None,
        };
    }
    depth
}

fn check_open_depth(field: &str, open: u64, openable: u64) -> Result<(), String> {
    if open > openable {
        return Err(format!(
            "slice `{field}` {open} exceeds the nodes openable on that side of its content ({openable})"
        ));
    }
    Ok(())
}

fn fragment_size(schema: StepSchema, nodes: &[Value], depth: usize) -> Result<u64, String> {
    nodes.iter().try_fold(0u64, |total, node| {
        node_size(schema, node, depth).map(|size| total.saturating_add(size))
    })
}

/// Node types in the rich schema's `block` group (`editor.ts`:
/// `prosemirror-schema-basic`, the list/task/table extensions and the
/// GFM blocks).
const BLOCK_NODES: &[&str] = &[
    "paragraph",
    "blockquote",
    "horizontal_rule",
    "heading",
    "code_block",
    "ordered_list",
    "bullet_list",
    "task_list",
    "table",
    "front_matter",
    "footnote_definition",
];

/// Node types in the rich schema's `inline` group.
const INLINE_NODES: &[&str] = &[
    "text",
    "image",
    "hard_break",
    "html_inline",
    "footnote_reference",
];

/// Check a slice node's children against its content expression in
/// `editor.ts`: `paragraph`/`heading` are `inline*`, `code_block` is
/// `text*`, `blockquote`/`footnote_definition` are `block+`,
/// `ordered_list`/`bullet_list` are `list_item+`, `task_list` is
/// `task_list_item+`, `list_item`/`task_list_item` are
/// `paragraph block*`, `table` is `table_row+`, `table_row` is
/// `(table_cell | table_header)+` and `table_cell`/`table_header` are
/// `paragraph+`.
///
/// Only child types are checked — never minimum counts (`+` vs `*`) or
/// ordering — because a slice legitimately carries open, partial nodes
/// (an empty `blockquote` wrapper, a split `paragraph`). A child of the
/// wrong type, by contrast, can never be produced by the editor's
/// schema and makes `Node.fromJSON` throw on every receiving client.
/// Children that are not objects or carry no string `type` are left to
/// the recursion in [`node_size`], which refuses them.
fn check_content_expression(kind: &str, children: &[Value]) -> Result<(), String> {
    let allowed: &[&str] = match kind {
        "paragraph" | "heading" => INLINE_NODES,
        "code_block" => &["text"],
        "blockquote" | "footnote_definition" | "list_item" | "task_list_item" => BLOCK_NODES,
        "ordered_list" | "bullet_list" => &["list_item"],
        "task_list" => &["task_list_item"],
        "table" => &["table_row"],
        "table_row" => &["table_cell", "table_header"],
        "table_cell" | "table_header" => &["paragraph"],
        _ => return Ok(()),
    };
    for child in children {
        let Some(child_kind) = child.get("type").and_then(Value::as_str) else {
            continue;
        };
        if !allowed.contains(&child_kind) {
            return Err(format!(
                "`{kind}` content cannot contain a direct `{child_kind}` child"
            ));
        }
    }
    Ok(())
}

/// Check the marks on a slice node's children against the mark set
/// its parent admits in `editor.ts`. Only `code_block` restricts
/// marks at all: it declares `marks: ""` in both the rich and the raw
/// schema, so its `text*` content carries no marks. Every other
/// container admits the schema's full mark set on its inline content,
/// which [`check_mark`] has already validated type by type.
///
/// Marks that are not an array, and children that are not objects,
/// are left to the recursion in [`node_size`], which refuses them.
fn check_content_marks(kind: &str, children: &[Value]) -> Result<(), String> {
    if kind != "code_block" {
        return Ok(());
    }
    for child in children {
        let marked = child
            .get("marks")
            .and_then(Value::as_array)
            .is_some_and(|marks| !marks.is_empty());
        if marked {
            return Err("`code_block` content cannot carry marks".to_owned());
        }
    }
    Ok(())
}

/// Check a slice node's own attrs against the types its schema
/// declares. `image` is the required case: `editor.ts` declares its
/// `src` attr with no default (`src: {}`, where every other node
/// attr in either schema declares one), so `prosemirror-model`
/// refuses an image whose `src` is missing or not a string when a
/// client parses the step (`Node.fromJSON` throws, as slice 7
/// established for the `link` mark's `href`). `heading` (`level`)
/// and `ordered_list` (`order`) are the typed case: both declare
/// `validate: "number"` (`prosemirror-schema-basic` /
/// `prosemirror-schema-list`; `editor.ts` keeps the validation), so
/// a present-but-non-number value throws the same way, while an
/// absent attr falls back to the declared default and stays valid.
fn check_node_attrs(kind: &str, node: &Map<String, Value>) -> Result<(), String> {
    let attrs = node.get("attrs").and_then(Value::as_object);
    match kind {
        "image" => {
            let has_string_src = attrs
                .and_then(|attrs| attrs.get("src"))
                .is_some_and(Value::is_string);
            if !has_string_src {
                return Err("node `image` needs a string `src` attr".to_owned());
            }
        }
        "heading" | "ordered_list" => {
            let field = if kind == "heading" { "level" } else { "order" };
            if let Some(value) = attrs.and_then(|attrs| attrs.get(field))
                && !value.is_number()
            {
                return Err(format!("node `{kind}` needs a numeric `{field}` attr"));
            }
        }
        _ => {}
    }
    Ok(())
}

/// The size of one node inside a slice, checked against the schema.
fn node_size(schema: StepSchema, node: &Value, depth: usize) -> Result<u64, String> {
    if depth >= MAX_NODE_DEPTH {
        return Err(format!("slice nests deeper than {MAX_NODE_DEPTH} nodes"));
    }
    let Some(node) = node.as_object() else {
        return Err("slice node is not a JSON object".to_owned());
    };
    let Some(kind) = node.get("type").and_then(Value::as_str) else {
        return Err("slice node has no string `type`".to_owned());
    };
    if kind == "doc" || !schema.has_node(kind) {
        return Err(format!("unknown node type `{kind}`"));
    }
    match node.get("marks") {
        None | Some(Value::Null) => {}
        Some(Value::Array(marks)) => {
            for mark in marks {
                check_mark(schema, Some(mark))?;
            }
        }
        Some(_) => return Err(format!("node `{kind}` has non-array `marks`")),
    }
    match node.get("attrs") {
        None | Some(Value::Object(_) | Value::Null) => {}
        Some(_) => return Err(format!("node `{kind}` has non-object `attrs`")),
    }
    check_node_attrs(kind, node)?;
    let content = match node.get("content") {
        None | Some(Value::Null) => None,
        Some(Value::Array(children)) => Some(children.as_slice()),
        Some(_) => return Err(format!("node `{kind}` has non-array `content`")),
    };
    if let Some(children) = content {
        check_content_expression(kind, children)?;
        check_content_marks(kind, children)?;
    }
    if kind == "text" {
        if content.is_some_and(|children| !children.is_empty()) {
            return Err("text node has content".to_owned());
        }
        return match node.get("text").and_then(Value::as_str) {
            Some(text) if !text.is_empty() => Ok(utf16_len(text)),
            _ => Err("text node needs a non-empty string `text`".to_owned()),
        };
    }
    if schema.is_leaf(kind) {
        if content.is_some_and(|children| !children.is_empty()) {
            return Err(format!("leaf node `{kind}` has content"));
        }
        return Ok(1);
    }
    let inner = match content {
        Some(children) => fragment_size(schema, children, depth + 1)?,
        None => 0,
    };
    Ok(inner.saturating_add(2))
}

/// `ProseMirror` measures text in UTF-16 code units (JavaScript string
/// length).
fn utf16_len(text: &str) -> u64 {
    text.encode_utf16().count() as u64
}

// ---------------------------------------------------------------------
// Application against the evolving document.
//
// The checks above validate a step in isolation. The checks below
// replay it against the server's model of the document, mirroring
// `prosemirror-transform`'s `Step.apply` (verified against 1.10.4)
// and `prosemirror-model`'s replace machinery (1.25.13): the same
// refusals, in the same places, that every receiving client would
// produce in `receiveTransaction`. The model is a token stream —
// the classic open/close/text/leaf tokenization of the document
// tree — which carries exactly what application needs: positions,
// depths, ancestor chains, node boundaries, and the marks on every
// node. It is built permissively from the base document (like
// [`document_content_size`]) and then evolved only by accepted
// steps, so it always describes the document clients replay.
// ---------------------------------------------------------------------

/// One token of the document model. `Open`/`Close` are the two
/// boundary tokens of a container node (size 1 each), `Leaf` is a
/// whole leaf node (size 1) and `Text` is a run of text (size = its
/// UTF-16 length). Marks are carried as sorted mark type names:
/// application only ever asks which mark types a node carries and
/// whether its parent admits them, and a mark's attrs were already
/// validated when the mark entered the document.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Open { kind: String, marks: Vec<String> },
    Close,
    Text { len: u64, marks: Vec<String> },
    Leaf { kind: String, marks: Vec<String> },
}

impl Token {
    fn size(&self) -> u64 {
        match self {
            Token::Open { .. } | Token::Close | Token::Leaf { .. } => 1,
            Token::Text { len, .. } => *len,
        }
    }

    fn marks_mut(&mut self) -> Option<&mut Vec<String>> {
        match self {
            Token::Open { marks, .. } | Token::Text { marks, .. } | Token::Leaf { marks, .. } => {
                Some(marks)
            }
            Token::Close => None,
        }
    }
}

/// The sorted mark type names on a JSON node.
fn mark_types(node: &Map<String, Value>) -> Vec<String> {
    let mut marks: Vec<String> = node
        .get("marks")
        .and_then(Value::as_array)
        .map(|marks| {
            marks
                .iter()
                .filter_map(|mark| mark.get("type").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    marks.sort();
    marks.dedup();
    marks
}

/// Append a JSON node's tokens to `tokens`, permissively: an
/// unknown node type counts as an empty non-leaf node and nesting
/// beyond the depth bound counts as nothing, exactly as
/// [`permissive_node_size`] sizes it. Used for the base document
/// (which the server produced itself) and for slice fragments
/// (which [`node_size`] has already validated strictly).
fn push_tokens(tokens: &mut Vec<Token>, node: &Value, schema: StepSchema, depth: usize) {
    if depth > MAX_NODE_DEPTH {
        return;
    }
    let Some(node) = node.as_object() else {
        return;
    };
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "text" {
        let len = node
            .get("text")
            .and_then(Value::as_str)
            .map_or(0, utf16_len);
        if len > 0 {
            tokens.push(Token::Text {
                len,
                marks: mark_types(node),
            });
        }
        return;
    }
    if schema.is_leaf(kind) {
        tokens.push(Token::Leaf {
            kind: kind.to_owned(),
            marks: mark_types(node),
        });
        return;
    }
    tokens.push(Token::Open {
        kind: kind.to_owned(),
        marks: mark_types(node),
    });
    if let Some(content) = node.get("content").and_then(Value::as_array) {
        for child in content {
            push_tokens(tokens, child, schema, depth + 1);
        }
    }
    tokens.push(Token::Close);
}

/// The server's model of a document's current state: the base
/// document with every accepted step applied to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocModel {
    tokens: Vec<Token>,
}

impl DocModel {
    /// Build the model of a base document, permissively (see
    /// [`push_tokens`]).
    #[must_use]
    pub fn from_doc(doc: &Value, mode: ContentMode) -> Self {
        let schema = StepSchema::for_mode(mode);
        let leaves: &[&str] = match schema {
            Some(schema) => schema.leaves,
            None => &[],
        };
        let schema = StepSchema {
            nodes: &[],
            leaves,
            marks: &[],
        };
        let mut tokens = Vec::new();
        if let Some(content) = doc.get("content").and_then(Value::as_array) {
            for node in content {
                push_tokens(&mut tokens, node, schema, 0);
            }
        }
        Self { tokens }
    }

    /// The model's content size (`doc.content.size`).
    #[must_use]
    pub fn content_size(&self) -> u64 {
        self.tokens
            .iter()
            .map(Token::size)
            .fold(0, u64::saturating_add)
    }
}

/// A node of the tree a token stream parses into, with the size
/// `ProseMirror` assigns it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SNode {
    kind: String,
    marks: Vec<String>,
    size: u64,
    children: Vec<SNode>,
}

/// Parse a token stream into its forest of nodes. Streams the
/// server builds are balanced; an unbalanced token in a
/// hand-built stream is ignored rather than panicking on.
fn parse_forest(tokens: &[Token]) -> Vec<SNode> {
    fn finish(
        stack: &mut Vec<(String, Vec<String>, Vec<SNode>)>,
        roots: &mut Vec<SNode>,
        kind: String,
        marks: Vec<String>,
        children: Vec<SNode>,
    ) {
        let size = children
            .iter()
            .map(|child| child.size)
            .fold(2, u64::saturating_add);
        let node = SNode {
            kind,
            marks,
            size,
            children,
        };
        match stack.last_mut() {
            Some((_, _, siblings)) => siblings.push(node),
            None => roots.push(node),
        }
    }
    let mut roots: Vec<SNode> = Vec::new();
    let mut stack: Vec<(String, Vec<String>, Vec<SNode>)> = Vec::new();
    for token in tokens {
        match token {
            Token::Open { kind, marks } => {
                stack.push((kind.clone(), marks.clone(), Vec::new()));
            }
            Token::Close => {
                if let Some((kind, marks, children)) = stack.pop() {
                    finish(&mut stack, &mut roots, kind, marks, children);
                }
            }
            Token::Text { len, marks } => {
                let node = SNode {
                    kind: "text".to_owned(),
                    marks: marks.clone(),
                    size: *len,
                    children: Vec::new(),
                };
                match stack.last_mut() {
                    Some((_, _, siblings)) => siblings.push(node),
                    None => roots.push(node),
                }
            }
            Token::Leaf { kind, marks } => {
                let node = SNode {
                    kind: kind.clone(),
                    marks: marks.clone(),
                    size: 1,
                    children: Vec::new(),
                };
                match stack.last_mut() {
                    Some((_, _, siblings)) => siblings.push(node),
                    None => roots.push(node),
                }
            }
        }
    }
    while let Some((kind, marks, children)) = stack.pop() {
        finish(&mut stack, &mut roots, kind, marks, children);
    }
    roots
}

/// The chain of container nodes enclosing `pos`, outermost first:
/// `(token index, kind)` per depth level (level 1 is the first
/// entry). This is `ResolvedPos`'s ancestor chain: a position
/// inside a text run has the run's parent chain, and a position at
/// a node's boundary belongs to the node's parent, not the node.
fn open_stack(tokens: &[Token], pos: u64) -> Vec<(usize, String)> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut at = 0u64;
    for (index, token) in tokens.iter().enumerate() {
        if at >= pos {
            break;
        }
        let size = token.size();
        if pos < at + size {
            break;
        }
        match token {
            Token::Open { kind, .. } => stack.push((index, kind.clone())),
            Token::Close => {
                stack.pop();
            }
            Token::Text { .. } | Token::Leaf { .. } => {}
        }
        at += size;
    }
    stack
}

/// The kind of the ancestor at `level` (1-based) in a stack from
/// [`open_stack`]; level 0 is the document node itself.
fn stack_kind(stack: &[(usize, String)], level: usize) -> &str {
    if level == 0 {
        return "doc";
    }
    stack
        .get(level - 1)
        .map_or("doc", |(_, kind)| kind.as_str())
}

/// The deepest level at which the ancestor chains of two positions
/// are the same node (`ResolvedPos.sharedDepth`).
fn shared_depth_of(a: &[(usize, String)], b: &[(usize, String)]) -> usize {
    a.iter()
        .zip(b.iter())
        .take_while(|(x, y)| x.0 == y.0)
        .count()
}

/// The node `doc.nodeAt(pos)` returns, if any: a node starting
/// exactly at `pos`, or the text node whose run covers `pos`. A
/// position at a node's end boundary, inside an empty node, or at
/// the end of the document names no node.
struct NodeSpan {
    kind: String,
    is_text: bool,
    is_leaf: bool,
    marks: Vec<String>,
}

fn node_at(tokens: &[Token], pos: u64) -> Option<NodeSpan> {
    let mut at = 0u64;
    for token in tokens {
        let size = token.size();
        if at == pos {
            return match token {
                Token::Open { kind, marks } => Some(NodeSpan {
                    kind: kind.clone(),
                    is_text: false,
                    is_leaf: false,
                    marks: marks.clone(),
                }),
                Token::Leaf { kind, marks } => Some(NodeSpan {
                    kind: kind.clone(),
                    is_text: false,
                    is_leaf: true,
                    marks: marks.clone(),
                }),
                Token::Text { marks, .. } => Some(NodeSpan {
                    kind: "text".to_owned(),
                    is_text: true,
                    is_leaf: false,
                    marks: marks.clone(),
                }),
                Token::Close => None,
            };
        }
        if at < pos && pos < at + size {
            if let Token::Text { marks, .. } = token {
                return Some(NodeSpan {
                    kind: "text".to_owned(),
                    is_text: true,
                    is_leaf: false,
                    marks: marks.clone(),
                });
            }
            return None;
        }
        at += size;
        if at > pos {
            return None;
        }
    }
    None
}

/// Whether the range `from..to` contains any content, mirroring
/// `prosemirror-transform`'s `contentBetween`: walking the range's
/// tokens, the maximal run of close tokens at its head (closing
/// ancestors the range starts inside) is skipped, and what remains
/// counts as content if it holds anything but open tokens — a text
/// run, a leaf, or a node the range opens and closes. A range
/// spanning only the valley between two siblings (close, then
/// open) is empty.
fn content_between(tokens: &[Token], from: u64, to: u64) -> bool {
    let mut at = 0u64;
    let mut stripping = true;
    for token in tokens {
        let size = token.size();
        let start = at;
        at += size;
        let intersects = match token {
            // A text run counts only where the range covers a
            // positive length of it: an empty range contains
            // nothing, not even inside a text run.
            Token::Text { .. } => start.max(from) < at.min(to),
            Token::Open { .. } | Token::Close | Token::Leaf { .. } => start >= from && start < to,
        };
        if !intersects {
            continue;
        }
        match token {
            Token::Close if stripping => {}
            Token::Open { .. } => stripping = false,
            Token::Close | Token::Text { .. } | Token::Leaf { .. } => return true,
        }
    }
    false
}

/// Split a token stream at `pos`, cutting a text run in two when
/// `pos` falls inside it, as `ProseMirror`'s replace cuts text
/// nodes at the replacement's boundaries.
fn split_at(tokens: &[Token], pos: u64) -> (Vec<Token>, Vec<Token>) {
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut at = 0u64;
    for token in tokens {
        let size = token.size();
        if at + size <= pos {
            left.push(token.clone());
        } else if at >= pos {
            right.push(token.clone());
        } else if let Token::Text { len, marks } = token {
            let cut = pos - at;
            if cut > 0 {
                left.push(Token::Text {
                    len: cut,
                    marks: marks.clone(),
                });
            }
            if *len > cut {
                right.push(Token::Text {
                    len: *len - cut,
                    marks: marks.clone(),
                });
            }
        } else {
            // A unit token cannot straddle a position; unreachable.
            right.push(token.clone());
        }
        at += size;
    }
    (left, right)
}

/// The tokens of the range `from..to` of a token stream.
fn token_range(tokens: &[Token], from: u64, to: u64) -> Vec<Token> {
    let (_, rest) = split_at(tokens, from);
    let (range, _) = split_at(&rest, to - from);
    range
}

/// Replace the range `from..to` of a token stream with `middle`.
fn splice(tokens: &[Token], from: u64, to: u64, middle: &[Token]) -> Vec<Token> {
    let (mut out, rest) = split_at(tokens, from);
    let (_, right) = split_at(&rest, to - from);
    out.extend(middle.iter().cloned());
    out.extend(right);
    out
}

/// A term of a content expression: a set of admissible child types
/// with a minimum and an optional maximum count, as `editor.ts`
/// declares them (`block+`, `inline*`, `paragraph block*`, …).
#[derive(Debug, Clone, Copy)]
enum TermSet {
    Types(&'static [&'static str]),
    Block,
    Inline,
}

#[derive(Debug, Clone, Copy)]
struct ExprTerm {
    set: TermSet,
    min: u32,
    max: Option<u32>,
}

impl TermSet {
    fn contains(&self, kind: &str) -> bool {
        match self {
            TermSet::Types(types) => types.contains(&kind),
            TermSet::Block => BLOCK_NODES.contains(&kind),
            TermSet::Inline => INLINE_NODES.contains(&kind),
        }
    }

    fn expand(&self, out: &mut Vec<String>) {
        match self {
            TermSet::Types(types) => out.extend(types.iter().map(|kind| (*kind).to_owned())),
            TermSet::Block => out.extend(BLOCK_NODES.iter().map(|kind| (*kind).to_owned())),
            TermSet::Inline => out.extend(INLINE_NODES.iter().map(|kind| (*kind).to_owned())),
        }
    }
}

/// The full content expression of a node type in the editor
/// schemas — with the minimum counts and ordering that
/// [`check_content_expression`] deliberately does not enforce on
/// slice-internal nodes, because here the expression is matched
/// against the complete child sequence of a node a replace rebuilt
/// in the document, where `prosemirror-model`'s `validContent`
/// requires a full match. `None` for a node type outside the
/// schemas (only reachable through a permissive base document):
/// its content is not second-guessed.
fn content_expr(schema: StepSchema, kind: &str) -> Option<Vec<ExprTerm>> {
    fn term(set: TermSet, min: u32, max: Option<u32>) -> ExprTerm {
        ExprTerm { set, min, max }
    }
    let plus = |set: TermSet| vec![term(set, 1, None)];
    let star = |set: TermSet| vec![term(set, 0, None)];
    Some(match kind {
        "doc" => {
            if schema.has_node("paragraph") {
                plus(TermSet::Block)
            } else {
                plus(TermSet::Types(&["code_block"]))
            }
        }
        "paragraph" | "heading" => star(TermSet::Inline),
        "code_block" => star(TermSet::Types(&["text"])),
        "blockquote" | "footnote_definition" => plus(TermSet::Block),
        "ordered_list" | "bullet_list" => plus(TermSet::Types(&["list_item"])),
        "task_list" => plus(TermSet::Types(&["task_list_item"])),
        "list_item" | "task_list_item" => vec![
            term(TermSet::Types(&["paragraph"]), 1, Some(1)),
            term(TermSet::Block, 0, None),
        ],
        "table" => plus(TermSet::Types(&["table_row"])),
        "table_row" => plus(TermSet::Types(&["table_cell", "table_header"])),
        "table_cell" | "table_header" => plus(TermSet::Types(&["paragraph"])),
        "text" => Vec::new(),
        _ if schema.is_leaf(kind) => Vec::new(),
        _ => return None,
    })
}

/// Whether a node's children may carry marks at all.
/// `prosemirror-model` computes a node type's mark set from its
/// spec: a declared `marks: ""` admits none, and a type whose
/// content is not inline admits none either (its children are
/// blocks, and marks live on inline nodes); the remaining types —
/// here `paragraph` and `heading`, whose content is `inline*` —
/// admit the schema's full mark set. The document node admits no
/// marks on its children, which is why a mark step naming a
/// top-level block fails on every client.
fn parent_allows_marks(kind: &str) -> bool {
    matches!(kind, "paragraph" | "heading")
}

/// An NFA state for content-expression matching: the current term
/// and how many children it has consumed, with unbounded counts
/// capped at the term's minimum (past the minimum, an unbounded
/// term's future behaviour no longer depends on the exact count).
type NfaState = (usize, u32);

fn nfa_closure(terms: &[ExprTerm], states: &mut std::collections::BTreeSet<NfaState>) {
    loop {
        let mut added = false;
        let snapshot: Vec<NfaState> = states.iter().copied().collect();
        for (index, count) in snapshot {
            if index < terms.len() && count >= terms[index].min && states.insert((index + 1, 0)) {
                added = true;
            }
        }
        if !added {
            break;
        }
    }
}

fn nfa_start(terms: &[ExprTerm]) -> std::collections::BTreeSet<NfaState> {
    let mut states = std::collections::BTreeSet::new();
    states.insert((0, 0));
    nfa_closure(terms, &mut states);
    states
}

fn nfa_feed(
    terms: &[ExprTerm],
    states: &std::collections::BTreeSet<NfaState>,
    kind: &str,
) -> std::collections::BTreeSet<NfaState> {
    let mut next = std::collections::BTreeSet::new();
    for &(index, count) in states {
        let Some(term) = terms.get(index) else {
            continue;
        };
        if !term.set.contains(kind) {
            continue;
        }
        let bounded_out = term.max.is_some_and(|max| count >= max);
        if bounded_out {
            continue;
        }
        let next_count = if term.max.is_none() && count >= term.min {
            count
        } else {
            count + 1
        };
        next.insert((index, next_count));
    }
    nfa_closure(terms, &mut next);
    next
}

fn nfa_accepts(terms: &[ExprTerm], states: &std::collections::BTreeSet<NfaState>) -> bool {
    states.contains(&(terms.len(), 0))
}

/// Full content-expression match over a child type sequence
/// (`ContentMatch` matching a whole fragment, minimum counts and
/// ordering included).
fn expr_matches(terms: &[ExprTerm], kinds: &[&str]) -> bool {
    let states = kinds.iter().fold(nfa_start(terms), |states, kind| {
        nfa_feed(terms, &states, kind)
    });
    nfa_accepts(terms, &states)
}

/// The node types a content expression can start with: the types
/// of every term reachable before the first term with a non-zero
/// minimum. This is the set `ContentMatch.compatible` intersects.
fn expr_initial(schema: StepSchema, kind: &str) -> Vec<String> {
    let Some(terms) = content_expr(schema, kind) else {
        return vec![kind.to_owned()];
    };
    let mut initial = Vec::new();
    for term in &terms {
        term.set.expand(&mut initial);
        if term.min > 0 {
            break;
        }
    }
    initial
}

/// Whether two node types can be joined by a replace: the same
/// type, or content expressions whose initial type sets intersect
/// (`NodeType.compatibleContent`, via `ContentMatch.compatible`).
fn compatible(schema: StepSchema, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let initial_a = expr_initial(schema, a);
    expr_initial(schema, b)
        .iter()
        .any(|kind| initial_a.contains(kind))
}

/// Check a rebuilt node's complete child sequence, as
/// `prosemirror-model`'s `validContent` does when `Node.replace`
/// closes a node a step touched: the children must match the
/// node's content expression in full, and no child may carry a
/// mark the node's mark set does not admit.
fn check_valid_content(schema: StepSchema, kind: &str, children: &[SNode]) -> Result<(), String> {
    // A child outside the schema can only have come from the base
    // document, which the server produced itself and this module
    // has always treated permissively (see `document_content_size`):
    // a step's own nodes are refused by `check_step` long before
    // they can reach a rebuilt node. Such a child exempts its
    // parent from the expression match — the sequence is no longer
    // one the schema describes — but never a schema-known sibling
    // from the marks check.
    let known = |child: &SNode| schema.has_node(child.kind.as_str());
    if children.iter().all(|child| known(child))
        && let Some(terms) = content_expr(schema, kind)
    {
        let kinds: Vec<&str> = children.iter().map(|child| child.kind.as_str()).collect();
        if !expr_matches(&terms, &kinds) {
            return Err(format!("Invalid content for node {kind}"));
        }
    }
    if !parent_allows_marks(kind) {
        for child in children {
            if known(child) && !child.marks.is_empty() {
                return Err(format!("Invalid content for node {kind}"));
            }
        }
    }
    Ok(())
}

/// The ancestor paths of `pos` in a parsed forest, outermost
/// first; the empty path is the document node itself. A node is an
/// ancestor of `pos` when `pos` lies strictly inside it, which is
/// where `ResolvedPos` puts a position at a node's content
/// boundary: inside the node, never inside its boundary tokens.
fn ancestor_paths(forest: &[SNode], pos: u64) -> Vec<Vec<usize>> {
    fn walk(
        nodes: &[SNode],
        pos: u64,
        base: u64,
        path: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        let mut at = base;
        for (index, node) in nodes.iter().enumerate() {
            let end = at + node.size;
            if at < pos && pos < end && node.size > 1 {
                path.push(index);
                out.push(path.clone());
                if !node.children.is_empty() {
                    walk(&node.children, pos, at + 1, path, out);
                }
                path.pop();
                return;
            }
            at = end;
        }
    }
    let mut paths = vec![Vec::new()];
    let mut path = Vec::new();
    walk(forest, pos, 0, &mut path, &mut paths);
    paths
}

/// The node at `path` in a parsed forest (`None` path elements
/// are the document node, whose children are the forest).
fn path_node<'a>(forest: &'a [SNode], path: &[usize]) -> (&'a str, &'a [SNode]) {
    let mut kind = "doc";
    let mut children = forest;
    for &index in path {
        let Some(node) = children.get(index) else {
            return (kind, &[]);
        };
        kind = node.kind.as_str();
        children = &node.children;
    }
    (kind, children)
}

/// `Fragment.findIndex`: the child index a fragment position falls
/// in and that child's start offset. A position at a child's end
/// boundary indexes the *next* child; a position inside a child
/// indexes the child itself.
fn find_index(children: &[SNode], pos: u64) -> (usize, u64) {
    if pos == 0 {
        return (0, 0);
    }
    let total = children
        .iter()
        .map(|child| child.size)
        .fold(0, u64::saturating_add);
    if pos == total {
        return (children.len(), total);
    }
    let mut at = 0u64;
    for (index, child) in children.iter().enumerate() {
        let end = at + child.size;
        if end >= pos {
            if end == pos {
                return (index + 1, end);
            }
            return (index, at);
        }
        at = end;
    }
    (children.len(), total)
}

/// `Node.canReplace`: whether `parent`'s content, with the `gap`
/// nodes spliced in at child `index`, still matches its content
/// expression in full, and whether every gap node's marks are
/// admitted by the parent's mark set.
fn can_replace(
    schema: StepSchema,
    parent_kind: &str,
    children: &[SNode],
    index: usize,
    gap: &[SNode],
) -> bool {
    if let Some(terms) = content_expr(schema, parent_kind) {
        let mut states = nfa_start(&terms);
        for child in children.iter().take(index) {
            states = nfa_feed(&terms, &states, &child.kind);
        }
        for node in gap {
            states = nfa_feed(&terms, &states, &node.kind);
        }
        for child in children.iter().skip(index) {
            states = nfa_feed(&terms, &states, &child.kind);
        }
        if !nfa_accepts(&terms, &states) {
            return false;
        }
    }
    gap.iter()
        .all(|node| node.marks.is_empty() || parent_allows_marks(parent_kind))
}

/// Whether a `replaceAround` step's gap content fits into its
/// slice at the insertion point: `Slice.insertAt`, which descends
/// the slice the way `prosemirror-model`'s `insertInto` does and,
/// at the flat landing point (with both open depths exhausted),
/// asks the landing node's `canReplace`. Open depths are threaded
/// exactly as the client threads them: one is spent per level
/// descended along the fragment's first/last-child edge.
fn insert_into(
    schema: StepSchema,
    children: &[SNode],
    dist: u64,
    gap: &[SNode],
    open_start: i64,
    open_end: i64,
    parent: Option<&str>,
) -> bool {
    let (index, offset) = find_index(children, dist);
    let child = children.get(index);
    let flat = offset == dist || child.is_some_and(|child| child.kind == "text");
    if flat {
        if let Some(parent_kind) = parent
            && open_start <= 0
            && open_end <= 0
            && !can_replace(schema, parent_kind, children, index, gap)
        {
            return false;
        }
        return true;
    }
    let Some(child) = child else {
        return false;
    };
    let inner_start = if index == 0 { open_start - 1 } else { 0 };
    let inner_end = if index + 1 == children.len() {
        open_end - 1
    } else {
        0
    };
    insert_into(
        schema,
        &child.children,
        dist - offset - 1,
        gap,
        inner_start,
        inner_end,
        Some(child.kind.as_str()),
    )
}

/// The node kinds down a fragment's first-child (`start`) or
/// last-child chain, at most `count` of them.
fn chain_kinds(forest: &[SNode], count: usize, start: bool) -> Vec<String> {
    let mut kinds = Vec::new();
    let mut current = if start { forest.first() } else { forest.last() };
    while kinds.len() < count {
        let Some(node) = current else {
            break;
        };
        kinds.push(node.kind.clone());
        current = if start {
            node.children.first()
        } else {
            node.children.last()
        };
    }
    kinds
}

/// Apply a replace of `from..to` by a slice (its fragment forest
/// and tokens, with the given open depths) to a token model,
/// mirroring `Node.replace` via `StepResult.fromReplace`:
/// the open-depth equation, the join-compatibility checks where
/// the slice's open chains meet the document's nodes, and the
/// `validContent` checks on every node the replace rebuilds.
/// Returns the new token stream, or the refusal a client would
/// produce. `prosemirror-model` performs these checks in its
/// recursive replace (`replaceThreeWay`/`replaceTwoWay`): nodes
/// are rebuilt — and so checked — from the deeper of the join
/// depth and the two positions' shared depth down, on both sides.
fn apply_replace(
    schema: StepSchema,
    tokens: &[Token],
    from: u64,
    to: u64,
    forest: &[SNode],
    frag_tokens: &[Token],
    open_start: u64,
    open_end: u64,
) -> Result<Vec<Token>, String> {
    let from_stack = open_stack(tokens, from);
    let to_stack = open_stack(tokens, to);
    let depth_from = from_stack.len() as u64;
    let depth_to = to_stack.len() as u64;
    if open_start > depth_from {
        return Err("inserted content is deeper than the insertion position".to_owned());
    }
    let join_depth = depth_from - open_start;
    if open_end > depth_to || depth_to - open_end != join_depth {
        return Err("the slice's open depths are inconsistent with the replaced range".to_owned());
    }
    let shared = shared_depth_of(&from_stack, &to_stack) as u64;

    // The slice's open chains must be joinable onto the document
    // nodes they merge with: at each joined level, the chain node's
    // type must be content-compatible with the document node's.
    let start_chain = chain_kinds(forest, open_start as usize, true);
    let end_chain = chain_kinds(forest, open_end as usize, false);
    if start_chain.len() < open_start as usize || end_chain.len() < open_end as usize {
        return Err("the slice's open depths are inconsistent with the replaced range".to_owned());
    }
    for (offset, chain_kind) in start_chain.iter().enumerate() {
        let doc_kind = stack_kind(&from_stack, join_depth as usize + 1 + offset);
        if !compatible(schema, doc_kind, chain_kind) {
            return Err(format!("cannot join {chain_kind} onto {doc_kind}"));
        }
    }
    // Where the two positions have already diverged above the join
    // depth, the prepared slice joins the `to` side through copies
    // of the `from` side's ancestors, so those ancestors must be
    // joinable onto the `to` side's own ancestors directly.
    if shared < join_depth {
        for level in (shared as usize + 1)..=(join_depth as usize) {
            let from_kind = stack_kind(&from_stack, level);
            let to_kind = stack_kind(&to_stack, level);
            if !compatible(schema, from_kind, to_kind) {
                return Err(format!("cannot join {to_kind} onto {from_kind}"));
            }
        }
    }
    for (offset, chain_kind) in end_chain.iter().enumerate() {
        let doc_kind = stack_kind(&to_stack, join_depth as usize + 1 + offset);
        if !compatible(schema, doc_kind, chain_kind) {
            return Err(format!("cannot join {chain_kind} onto {doc_kind}"));
        }
    }

    // The replacement itself: the slice's fragment minus the
    // boundary tokens its open depths cut through, spliced in.
    let Some(middle) =
        frag_tokens.get(open_start as usize..frag_tokens.len().saturating_sub(open_end as usize))
    else {
        return Err("the slice's open depths are inconsistent with the replaced range".to_owned());
    };
    let opens_ok = frag_tokens
        .iter()
        .take(open_start as usize)
        .all(|token| matches!(token, Token::Open { .. }))
        && frag_tokens
            .iter()
            .skip(frag_tokens.len().saturating_sub(open_end as usize))
            .all(|token| matches!(token, Token::Close));
    if !opens_ok {
        return Err("the slice's open depths are inconsistent with the replaced range".to_owned());
    }
    let result = splice(tokens, from, to, middle);

    // Every node the replace rebuilds must hold its new content:
    // the ancestors of the replaced range's two ends in the result,
    // from the shallower of the join depth and the shared depth
    // down. (Shallower ancestors keep the child they had, whose own
    // check below covers the change.)
    let inserted = middle.iter().map(Token::size).fold(0, u64::saturating_add);
    let forest = parse_forest(&result);
    let shallowest = shared.min(join_depth) as usize;
    let mut paths = ancestor_paths(&forest, from);
    paths.extend(ancestor_paths(&forest, from + inserted));
    paths.sort();
    paths.dedup();
    for path in paths {
        if path.len() < shallowest {
            continue;
        }
        let (kind, children) = path_node(&forest, &path);
        check_valid_content(schema, kind, children)?;
    }
    Ok(result)
}

/// A step's slice, parsed once for application: its fragment as a
/// node forest and as tokens, with its open depths. The slice was
/// already validated by [`slice_size`]; malformed shapes are
/// refused again here rather than trusted.
struct SliceParts {
    forest: Vec<SNode>,
    tokens: Vec<Token>,
    open_start: u64,
    open_end: u64,
}

fn slice_parts(schema: StepSchema, step: &Map<String, Value>) -> Result<SliceParts, String> {
    let empty = SliceParts {
        forest: Vec::new(),
        tokens: Vec::new(),
        open_start: 0,
        open_end: 0,
    };
    let slice = match step.get("slice") {
        None | Some(Value::Null) => return Ok(empty),
        Some(Value::Object(slice)) => slice,
        Some(_) => return Err("`slice` must be a JSON object".to_owned()),
    };
    let nodes: &[Value] = match slice.get("content") {
        None | Some(Value::Null) => &[],
        Some(Value::Array(nodes)) => nodes,
        Some(_) => return Err("slice `content` must be an array".to_owned()),
    };
    let mut tokens = Vec::new();
    for node in nodes {
        push_tokens(&mut tokens, node, schema, 0);
    }
    let forest = parse_forest(&tokens);
    Ok(SliceParts {
        forest,
        tokens,
        open_start: optional_depth(slice, "openStart")?,
        open_end: optional_depth(slice, "openEnd")?,
    })
}

/// Whether a step field is present and truthy, as
/// `Step.fromJSON`'s `!!json.structure` reads it.
fn truthy(step: &Map<String, Value>, field: &str) -> bool {
    !matches!(
        step.get(field),
        None | Some(Value::Null) | Some(Value::Bool(false))
    )
}

fn strip_mark(token: &mut Token, mark: &str) {
    if let Some(marks) = token.marks_mut() {
        marks.retain(|existing| existing != mark);
    }
}

/// Apply an `addMark` step to the model: `AddMarkStep.apply` maps
/// the marked range's slice, adding the mark to every atom (text
/// run or leaf) whose parent admits the mark type, and the result
/// replaces the range. Only the atoms' marks change.
fn apply_add_mark(model: &DocModel, from: u64, to: u64, mark: &str) -> DocModel {
    let (mut out, rest) = split_at(&model.tokens, from);
    let (middle, tail) = split_at(&rest, to - from);
    let mut stack: Vec<String> = open_stack(&model.tokens, from)
        .into_iter()
        .map(|(_, kind)| kind)
        .collect();
    let mut middle: Vec<Token> = middle
        .into_iter()
        .map(|mut token| {
            match &mut token {
                Token::Open { kind, .. } => stack.push(kind.clone()),
                Token::Close => {
                    stack.pop();
                }
                Token::Text { marks, .. } | Token::Leaf { marks, .. } => {
                    let parent = stack.last().map_or("doc", String::as_str);
                    if parent_allows_marks(parent) && !marks.iter().any(|m| m == mark) {
                        marks.push(mark.to_owned());
                        marks.sort();
                    }
                }
            }
            token
        })
        .collect();
    out.append(&mut middle);
    out.extend(tail);
    DocModel { tokens: out }
}

/// Apply a `removeMark` step to the model: `RemoveMarkStep.apply`
/// strips the mark from every node in the marked range's slice —
/// every node the range covers, plus the copies of the `from`
/// side's ancestors below the two positions' shared depth, which
/// the slice carries as its open chain.
fn apply_remove_mark(model: &DocModel, from: u64, to: u64, mark: &str) -> DocModel {
    let from_stack = open_stack(&model.tokens, from);
    let shared = shared_depth_of(&from_stack, &open_stack(&model.tokens, to));
    let mut tokens = model.tokens.clone();
    for (index, _) in from_stack.iter().skip(shared) {
        if let Some(token) = tokens.get_mut(*index) {
            strip_mark(token, mark);
        }
    }
    let (mut out, rest) = split_at(&tokens, from);
    let (middle, tail) = split_at(&rest, to - from);
    let mut middle: Vec<Token> = middle
        .into_iter()
        .map(|mut token| {
            strip_mark(&mut token, mark);
            token
        })
        .collect();
    out.append(&mut middle);
    out.extend(tail);
    DocModel { tokens: out }
}

/// Merge adjacent text runs that carry equal marks into one run.
/// A `ProseMirror` fragment never holds two such runs side by side
/// (`Fragment.fromArray` joins them, and step application produces
/// real documents), so a model produced by applying a step is
/// normalized the same way: mark steps cut runs at the range
/// boundaries and strip or add marks, and a replace can splice a
/// run against a like-marked neighbour.
fn coalesce_text_runs(tokens: Vec<Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    for token in tokens {
        if let Token::Text { len, marks } = token {
            match out.last_mut() {
                Some(Token::Text {
                    len: prev_len,
                    marks: prev_marks,
                }) if *prev_marks == marks => {
                    *prev_len += len;
                }
                _ => out.push(Token::Text { len, marks }),
            }
        } else {
            out.push(token);
        }
    }
    out
}

/// Apply one step to the model, after [`check_step`] has validated
/// its fields and slice in isolation. Returns the model after the
/// step, or the refusal `ProseMirror`'s application produces.
fn apply_step_in_doc(
    schema: StepSchema,
    model: &DocModel,
    step: &Value,
) -> Result<DocModel, String> {
    let model = apply_step_in_doc_inner(schema, model, step)?;
    Ok(DocModel {
        tokens: coalesce_text_runs(model.tokens),
    })
}

fn apply_step_in_doc_inner(
    schema: StepSchema,
    model: &DocModel,
    step: &Value,
) -> Result<DocModel, String> {
    let Some(step) = step.as_object() else {
        return Err("step is not a JSON object".to_owned());
    };
    let Some(step_type) = step.get("stepType").and_then(Value::as_str) else {
        return Err("step has no string `stepType`".to_owned());
    };
    match step_type {
        "replace" => {
            let from = position(step, "from")?;
            let to = position(step, "to")?;
            let slice = slice_parts(schema, step)?;
            if truthy(step, "structure") && content_between(&model.tokens, from, to) {
                return Err("structure replace would overwrite content".to_owned());
            }
            let tokens = apply_replace(
                schema,
                &model.tokens,
                from,
                to,
                &slice.forest,
                &slice.tokens,
                slice.open_start,
                slice.open_end,
            )?;
            Ok(DocModel { tokens })
        }
        "replaceAround" => {
            let from = position(step, "from")?;
            let gap_from = position(step, "gapFrom")?;
            let gap_to = position(step, "gapTo")?;
            let to = position(step, "to")?;
            let insert = position(step, "insert")?;
            let slice = slice_parts(schema, step)?;
            if truthy(step, "structure")
                && (content_between(&model.tokens, from, gap_from)
                    || content_between(&model.tokens, gap_from, gap_to)
                    || content_between(&model.tokens, gap_to, to))
            {
                return Err("structure gap-replace would overwrite content".to_owned());
            }
            // The gap must be a flat range: both ends at the same
            // depth, their shared depth, so the gap's slice has no
            // open ends (`ReplaceAroundStep.apply`).
            let gap_from_stack = open_stack(&model.tokens, gap_from);
            let gap_to_stack = open_stack(&model.tokens, gap_to);
            let gap_shared = shared_depth_of(&gap_from_stack, &gap_to_stack);
            if gap_from_stack.len() != gap_shared || gap_to_stack.len() != gap_shared {
                return Err("gap is not a flat range".to_owned());
            }
            let gap_tokens = token_range(&model.tokens, gap_from, gap_to);
            let gap_forest = parse_forest(&gap_tokens);
            let dist = insert.saturating_add(slice.open_start);
            if !insert_into(
                schema,
                &slice.forest,
                dist,
                &gap_forest,
                slice.open_start as i64 + 1,
                slice.open_end as i64 + 1,
                None,
            ) {
                return Err("content does not fit in gap".to_owned());
            }
            let composite = splice(&slice.tokens, dist, dist, &gap_tokens);
            let composite_forest = parse_forest(&composite);
            let tokens = apply_replace(
                schema,
                &model.tokens,
                from,
                to,
                &composite_forest,
                &composite,
                slice.open_start,
                slice.open_end,
            )?;
            Ok(DocModel { tokens })
        }
        "addMark" | "removeMark" => {
            let from = position(step, "from")?;
            let to = position(step, "to")?;
            let Some(mark) = step
                .get("mark")
                .and_then(Value::as_object)
                .and_then(|mark| mark.get("type"))
                .and_then(Value::as_str)
            else {
                return Err("`mark` must be a JSON object".to_owned());
            };
            Ok(if step_type == "addMark" {
                apply_add_mark(model, from, to, mark)
            } else {
                apply_remove_mark(model, from, to, mark)
            })
        }
        "addNodeMark" | "removeNodeMark" => {
            let pos = position(step, "pos")?;
            let Some(mark) = step
                .get("mark")
                .and_then(Value::as_object)
                .and_then(|mark| mark.get("type"))
                .and_then(Value::as_str)
            else {
                return Err("`mark` must be a JSON object".to_owned());
            };
            // `AddNodeMarkStep.apply` / `RemoveNodeMarkStep.apply`:
            // the step names the node at `pos`, rebuilds it with
            // the mark added or removed, and replaces just its open
            // token with the rebuilt node's — which is a replace
            // with the node as an open-ended slice, so the join and
            // content checks above decide it.
            let Some(span) = node_at(&model.tokens, pos) else {
                return Err("no node at the mark step's position".to_owned());
            };
            if span.is_text {
                return Err("a node-mark step cannot target a text node".to_owned());
            }
            let mut marks = span.marks.clone();
            if step_type == "addNodeMark" {
                if !marks.iter().any(|existing| existing == mark) {
                    marks.push(mark.to_owned());
                    marks.sort();
                }
            } else {
                marks.retain(|existing| existing != mark);
            }
            // The rebuilt node is created with no content
            // (`type.create(attrs, null, marks)`), so the slice is
            // just its two boundary tokens — or the leaf itself.
            let frag_tokens = if span.is_leaf {
                vec![Token::Leaf {
                    kind: span.kind.clone(),
                    marks,
                }]
            } else {
                vec![
                    Token::Open {
                        kind: span.kind.clone(),
                        marks,
                    },
                    Token::Close,
                ]
            };
            let frag_forest = parse_forest(&frag_tokens);
            let open_end = if span.is_leaf { 0 } else { 1 };
            let tokens = apply_replace(
                schema,
                &model.tokens,
                pos,
                pos + 1,
                &frag_forest,
                &frag_tokens,
                0,
                open_end,
            )?;
            Ok(DocModel { tokens })
        }
        "attr" => {
            let pos = position(step, "pos")?;
            // `AttrStep.apply`: the step names the node at `pos`
            // and rebuilds it with one attr set, which type-checks
            // the value the way `Node.fromJSON` does. An attr the
            // node's type does not declare is dropped by the
            // rebuild, so only declared, typed attrs can refuse.
            let Some(span) = node_at(&model.tokens, pos) else {
                return Err("no node at the attribute step's position".to_owned());
            };
            if span.is_text {
                return Err("an attribute step cannot target a text node".to_owned());
            }
            let attr = step.get("attr").and_then(Value::as_str).unwrap_or("");
            let value = step.get("value");
            match (span.kind.as_str(), attr) {
                ("heading", "level") | ("ordered_list", "order") => {
                    if let Some(value) = value
                        && !value.is_number()
                    {
                        return Err(format!(
                            "attribute step sets a non-numeric `{attr}` on a `{}` node",
                            span.kind
                        ));
                    }
                }
                ("image", "src") => {
                    if !value.is_some_and(Value::is_string) {
                        return Err(
                            "attribute step sets a non-string `src` on an `image` node".to_owned()
                        );
                    }
                }
                _ => {}
            }
            Ok(model.clone())
        }
        "docAttr" => Ok(model.clone()),
        other => Err(format!("unknown step type `{other}`")),
    }
}

/// Check a batch of steps against the document model, applying
/// each step to the model before checking the next, so a batch is
/// accepted or refused as a whole — the semantics
/// [`check_steps`] documents, with application now part of the
/// check. Returns the model after the whole batch.
///
/// # Errors
///
/// Returns the first refused step's index and reason.
pub fn check_steps_in_doc(
    schema: StepSchema,
    model: &DocModel,
    steps: &[Value],
) -> Result<DocModel, StepRefusal> {
    let mut model = model.clone();
    for (index, step) in steps.iter().enumerate() {
        check_step(schema, model.content_size(), step)
            .map_err(|reason| StepRefusal { index, reason })?;
        model = apply_step_in_doc(schema, &model, step)
            .map_err(|reason| StepRefusal { index, reason })?;
    }
    Ok(model)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rich() -> StepSchema {
        StepSchema::for_mode(ContentMode::Markdown).unwrap()
    }

    fn raw() -> StepSchema {
        StepSchema::for_mode(ContentMode::Raw).unwrap()
    }

    /// `<p>hello world</p>`: content size 13.
    fn hello_doc() -> Value {
        json!({
            "type": "doc",
            "content": [{"type": "paragraph", "content": [{"type": "text", "text": "hello world"}]}]
        })
    }

    #[test]
    fn document_size_matches_prosemirror_sizes() {
        assert_eq!(
            document_content_size(&hello_doc(), ContentMode::Markdown),
            13
        );
        // An empty paragraph is 2; a leaf is 1; text counts UTF-16 units.
        let doc = json!({"type": "doc", "content": [
            {"type": "paragraph"},
            {"type": "horizontal_rule"},
            {"type": "paragraph", "content": [
                {"type": "text", "text": "é😀"},
                {"type": "hard_break"},
                {"type": "image", "attrs": {"src": "x"}}
            ]}
        ]});
        assert_eq!(
            document_content_size(&doc, ContentMode::Rich),
            2 + 1 + (2 + 3 + 1 + 1)
        );
        assert_eq!(
            document_content_size(&json!({"type": "doc"}), ContentMode::Raw),
            0
        );
    }

    #[test]
    fn valid_steps_pass_and_track_size() {
        let size = document_content_size(&hello_doc(), ContentMode::Markdown);
        let steps = vec![
            // Type "!" at the end of the text.
            json!({"stepType": "replace", "from": 12, "to": 12,
                   "slice": {"content": [{"type": "text", "text": "!"}]}}),
            // Bold "hello".
            json!({"stepType": "addMark", "from": 1, "to": 6, "mark": {"type": "strong"}}),
            // Split the paragraph after "hello": a slice of two open
            // paragraphs, size 2.
            json!({"stepType": "replace", "from": 6, "to": 6,
                   "slice": {"content": [{"type": "paragraph"}, {"type": "paragraph"}],
                             "openStart": 1, "openEnd": 1}}),
            // Delete " world!", now in the second paragraph at 8..15.
            json!({"stepType": "replace", "from": 8, "to": 15}),
            // Wrap the first paragraph in a blockquote.
            json!({"stepType": "replaceAround", "from": 0, "to": 7, "gapFrom": 0,
                   "gapTo": 7, "insert": 1, "structure": true,
                   "slice": {"content": [{"type": "blockquote"}]}}),
            json!({"stepType": "attr", "pos": 0, "attr": "x", "value": 1}),
            json!({"stepType": "docAttr", "attr": "x", "value": 1}),
        ];
        // 13 +1 (!) +2 (split) -7 (delete) +2 (blockquote).
        assert_eq!(check_steps(rich(), size, &steps), Ok(11));
    }

    #[test]
    fn issue_1618_probe_steps_are_refused() {
        let size = document_content_size(&hello_doc(), ContentMode::Markdown);
        let refused = |step: Value| check_steps(rich(), size, &[step]).unwrap_err().reason;
        assert!(
            refused(json!({"stepType": "bogusType", "from": 1, "to": 2})).contains("bogusType")
        );
        assert!(
            refused(json!({"stepType": "replace", "from": 1, "to": 999_999}))
                .contains("past the end")
        );
        assert!(
            refused(json!({"stepType": "replace", "from": 1, "to": 1,
                           "slice": {"content": [{"type": "no_such_node"}]}}))
            .contains("no_such_node")
        );
        for non_object in [json!(42), json!(null), json!("hi")] {
            assert!(refused(non_object).contains("not a JSON object"));
        }
    }

    #[test]
    fn malformed_fields_are_refused() {
        let size = 13;
        let cases = [
            json!({"from": 1, "to": 2}),
            json!({"stepType": "replace", "from": -1, "to": 2}),
            json!({"stepType": "replace", "from": 1.5, "to": 2}),
            json!({"stepType": "replace", "from": 3, "to": 2}),
            json!({"stepType": "replace", "from": 1}),
            json!({"stepType": "replace", "from": 1, "to": 1, "slice": []}),
            json!({"stepType": "replace", "from": 1, "to": 1, "slice": {"content": {}}}),
            json!({"stepType": "replace", "from": 1, "to": 1,
                   "slice": {"content": [{"type": "paragraph"}], "openStart": 2, "openEnd": 1}}),
            json!({"stepType": "replace", "from": 1, "to": 1,
                   "slice": {"content": [{"type": "text", "text": ""}]}}),
            json!({"stepType": "replace", "from": 1, "to": 1,
                   "slice": {"content": [{"type": "hard_break", "content": [{"type": "text", "text": "x"}]}]}}),
            json!({"stepType": "replace", "from": 1, "to": 1,
                   "slice": {"content": [{"type": "doc"}]}}),
            json!({"stepType": "replace", "from": 1, "to": 1,
                   "slice": {"content": [{"type": "text", "text": "x", "marks": [{"type": "blink"}]}]}}),
            json!({"stepType": "replaceAround", "from": 0, "to": 13, "gapFrom": 5,
                   "gapTo": 4, "insert": 0}),
            json!({"stepType": "replaceAround", "from": 0, "to": 13, "gapFrom": 0,
                   "gapTo": 13, "insert": 3, "slice": {"content": [{"type": "blockquote"}]}}),
            json!({"stepType": "addMark", "from": 1, "to": 6, "mark": {"type": "blink"}}),
            json!({"stepType": "addMark", "from": 1, "to": 6}),
            json!({"stepType": "addMark", "from": 1, "to": 14, "mark": {"type": "em"}}),
            json!({"stepType": "addNodeMark", "pos": 13, "mark": {"type": "em"}}),
            json!({"stepType": "attr", "pos": 0, "value": 1}),
            json!({"stepType": "docAttr", "attr": "", "value": 1}),
        ];
        for step in cases {
            assert!(
                check_steps(rich(), size, std::slice::from_ref(&step)).is_err(),
                "accepted {step}"
            );
        }
    }

    #[test]
    fn a_batch_is_checked_against_the_size_its_own_steps_leave() {
        // Deleting the whole text makes a later step at the old end out
        // of range, and the refusal names that later step.
        let steps = vec![
            json!({"stepType": "replace", "from": 1, "to": 12}),
            json!({"stepType": "replace", "from": 12, "to": 12,
                   "slice": {"content": [{"type": "text", "text": "!"}]}}),
        ];
        let refusal = check_steps(rich(), 13, &steps).unwrap_err();
        assert_eq!(refusal.index, 1);
        assert!(refusal.to_string().starts_with("Invalid step 1:"));
    }

    #[test]
    fn raw_mode_refuses_rich_content_and_marks() {
        let doc = json!({"type": "doc", "content": [{"type": "code_block", "content": [{"type": "text", "text": "x = 1"}]}]});
        let size = document_content_size(&doc, ContentMode::Raw);
        assert_eq!(size, 7);
        let typed = json!({"stepType": "replace", "from": 6, "to": 6,
                           "slice": {"content": [{"type": "text", "text": ";"}]}});
        assert_eq!(check_steps(raw(), size, &[typed]), Ok(8));
        let heading = json!({"stepType": "replace", "from": 7, "to": 7,
                             "slice": {"content": [{"type": "heading"}]}});
        assert!(check_steps(raw(), size, &[heading]).is_err());
        let bold = json!({"stepType": "addMark", "from": 1, "to": 2, "mark": {"type": "strong"}});
        assert!(check_steps(raw(), size, &[bold]).is_err());
        assert!(StepSchema::for_mode(ContentMode::Binary).is_none());
    }

    #[test]
    fn slice_content_expressions_are_enforced() {
        // Oracle: the content expressions declared in `web/src/editor.ts`.
        // Each step wraps one violating node in a replace slice.
        let refused = |node: Value| {
            let step = json!({"stepType": "replace", "from": 0, "to": 0,
                              "slice": {"content": [node]}});
            check_steps(rich(), 2, &[step]).unwrap_err().reason
        };
        let cases: Vec<(Value, &str)> = vec![
            // paragraph / heading are `inline*`: no block children.
            (
                json!({"type": "paragraph", "content": [{"type": "paragraph"}]}),
                "paragraph",
            ),
            (
                json!({"type": "heading", "content": [{"type": "code_block"}]}),
                "heading",
            ),
            // code_block is `text*`.
            (
                json!({"type": "code_block", "content": [{"type": "paragraph"}]}),
                "code_block",
            ),
            // blockquote is `block+`: no direct inline children.
            (
                json!({"type": "blockquote", "content": [{"type": "text", "text": "x"}]}),
                "blockquote",
            ),
            (
                json!({"type": "footnote_definition", "content": [{"type": "text", "text": "x"}]}),
                "footnote_definition",
            ),
            // Lists hold only their item type.
            (
                json!({"type": "bullet_list", "content": [{"type": "paragraph"}]}),
                "bullet_list",
            ),
            (
                json!({"type": "ordered_list", "content": [{"type": "task_list_item"}]}),
                "ordered_list",
            ),
            (
                json!({"type": "task_list", "content": [{"type": "list_item"}]}),
                "task_list",
            ),
            // Items are `paragraph block*`: no direct inline children
            // (the slice-3 `list_item` case, now via the general rule).
            (
                json!({"type": "list_item", "content": [{"type": "text", "text": "x"}]}),
                "list_item",
            ),
            (
                json!({"type": "task_list_item", "content": [{"type": "image"}]}),
                "task_list_item",
            ),
            // Table structure: table > row > cell/header > paragraph.
            (
                json!({"type": "table", "content": [{"type": "table_cell"}]}),
                "table",
            ),
            (
                json!({"type": "table_row", "content": [{"type": "paragraph"}]}),
                "table_row",
            ),
            (
                json!({"type": "table_cell", "content": [{"type": "text", "text": "x"}]}),
                "table_cell",
            ),
            (
                json!({"type": "table_header", "content": [{"type": "blockquote"}]}),
                "table_header",
            ),
        ];
        for (node, parent) in cases {
            let reason = refused(node);
            assert!(reason.contains(parent), "{reason}");
            assert!(reason.contains("cannot contain"), "{reason}");
        }
        // Valid controls: every expression above satisfied, including a
        // full table nest and a list item mixing paragraph + block.
        let valid = |node: Value| {
            let step = json!({"stepType": "replace", "from": 0, "to": 0,
                              "slice": {"content": [node]}});
            check_steps(rich(), 2, &[step]).is_ok()
        };
        for node in [
            json!({"type": "paragraph", "content": [
                {"type": "text", "text": "x"}, {"type": "hard_break"},
                {"type": "image", "attrs": {"src": "y"}}]}),
            json!({"type": "code_block", "content": [{"type": "text", "text": "x = 1"}]}),
            json!({"type": "blockquote", "content": [{"type": "paragraph"}]}),
            json!({"type": "list_item", "content": [
                {"type": "paragraph"}, {"type": "blockquote"}]}),
            json!({"type": "task_list", "content": [
                {"type": "task_list_item", "content": [{"type": "paragraph"}]}]}),
            json!({"type": "table", "content": [{"type": "table_row", "content": [
                {"type": "table_header", "content": [
                    {"type": "paragraph", "content": [{"type": "text", "text": "h"}]}]},
                {"type": "table_cell", "content": [{"type": "paragraph"}]}]}]}),
            // Empty containers stay valid: counts are not checked, so
            // open/partial slice nodes are unaffected.
            json!({"type": "table_cell"}),
            json!({"type": "bullet_list"}),
        ] {
            assert!(valid(node.clone()), "refused valid {node}");
        }
    }

    #[test]
    fn slice_open_depths_cannot_exceed_its_openable_edges() {
        // Oracle: prosemirror-model's `Slice` contract — a non-zero
        // open depth requires nodes of at least that depth on that
        // side of the fragment (`Slice.maxOpen` walks the non-leaf
        // first/last-child chain; an empty paragraph opens exactly
        // one level). Each step below fits the old size check: its
        // open depths sum to no more than its content size.
        let refused = |slice: Value| {
            let step = json!({"stepType": "replace", "from": 1, "to": 1, "slice": slice});
            check_steps(rich(), 13, &[step]).unwrap_err().reason
        };
        let cases: Vec<(Value, &str)> = vec![
            // A text node cannot be cut through.
            (
                json!({"content": [{"type": "text", "text": "x"}], "openStart": 1}),
                "openStart",
            ),
            (
                json!({"content": [{"type": "text", "text": "x"}], "openEnd": 1}),
                "openEnd",
            ),
            // A leaf node cannot be cut through either.
            (
                json!({"content": [{"type": "image", "attrs": {"src": "y"}}], "openStart": 1}),
                "openStart",
            ),
            // An empty paragraph opens exactly one level, not two.
            (
                json!({"content": [{"type": "paragraph"}], "openStart": 2}),
                "openStart",
            ),
            // paragraph > text opens one level (the text stops the chain).
            (
                json!({"content": [{"type": "paragraph", "content": [
                    {"type": "text", "text": "x"}]}], "openStart": 2}),
                "openStart",
            ),
            // blockquote > paragraph > text opens two levels, not three.
            (
                json!({"content": [{"type": "blockquote", "content": [
                    {"type": "paragraph", "content": [
                        {"type": "text", "text": "x"}]}]}], "openEnd": 3}),
                "openEnd",
            ),
            // The end chain follows last children: blockquote >
            // paragraph > hard_break (leaf) still opens only two.
            (
                json!({"content": [{"type": "blockquote", "content": [
                    {"type": "paragraph", "content": [
                        {"type": "hard_break"}]}]}], "openEnd": 3}),
                "openEnd",
            ),
        ];
        for (slice, field) in cases {
            let reason = refused(slice);
            assert!(reason.contains(field), "{reason}");
            assert!(reason.contains("openable"), "{reason}");
        }
        // Valid controls at exactly the openable bound, including the
        // split-paragraph shape slice 1 already accepted.
        let valid = |slice: Value| {
            let step = json!({"stepType": "replace", "from": 1, "to": 1, "slice": slice});
            check_steps(rich(), 13, &[step]).is_ok()
        };
        for slice in [
            json!({"content": [{"type": "text", "text": "x"}]}),
            json!({"content": [{"type": "paragraph"}], "openStart": 1, "openEnd": 1}),
            json!({"content": [{"type": "paragraph"}, {"type": "paragraph"}],
                   "openStart": 1, "openEnd": 1}),
            json!({"content": [{"type": "blockquote", "content": [
                {"type": "paragraph", "content": [
                    {"type": "text", "text": "x"}]}]}], "openStart": 2, "openEnd": 2}),
            json!({"content": [{"type": "paragraph", "content": [
                {"type": "hard_break"}]}], "openStart": 1, "openEnd": 1}),
        ] {
            assert!(valid(slice.clone()), "refused valid {slice}");
        }
    }

    #[test]
    fn deep_slices_are_refused_not_recursed() {
        let mut node = json!({"type": "text", "text": "x"});
        for _ in 0..=MAX_NODE_DEPTH {
            node = json!({"type": "blockquote", "content": [node]});
        }
        let step = json!({"stepType": "replace", "from": 0, "to": 0, "slice": {"content": [node]}});
        let refusal = check_steps(rich(), 2, &[step]).unwrap_err();
        assert!(refusal.reason.contains("deeper"));
    }

    #[test]
    fn slice_marks_are_checked_against_their_parent() {
        // Oracle: `web/src/editor.ts` declares `code_block` with
        // `marks: ""` in both schemas — no marks inside a code block.
        // Each step wraps one node in a replace slice.
        let refused = |node: Value| {
            let step = json!({"stepType": "replace", "from": 0, "to": 0,
                              "slice": {"content": [node]}});
            check_steps(rich(), 2, &[step]).unwrap_err().reason
        };
        for mark in ["strong", "em", "code", "link", "strikethrough"] {
            let reason = refused(json!({"type": "code_block", "content": [
                {"type": "text", "text": "x = 1", "marks": [{"type": mark}]}]}));
            assert!(reason.contains("code_block"), "{reason}");
            assert!(reason.contains("marks"), "{reason}");
        }
        // Valid controls: unmarked code text, an empty marks array,
        // and the same marks on text where the schema admits them.
        let valid = |node: Value| {
            let step = json!({"stepType": "replace", "from": 0, "to": 0,
                              "slice": {"content": [node]}});
            check_steps(rich(), 2, &[step]).is_ok()
        };
        for node in [
            json!({"type": "code_block", "content": [{"type": "text", "text": "x = 1"}]}),
            json!({"type": "code_block", "content": [
                {"type": "text", "text": "x = 1", "marks": []}]}),
            json!({"type": "code_block"}),
            json!({"type": "paragraph", "content": [
                {"type": "text", "text": "x", "marks": [{"type": "strong"}]}]}),
            json!({"type": "heading", "content": [
                {"type": "text", "text": "x", "marks": [{"type": "link", "attrs": {"href": "y"}}]}]}),
            json!({"type": "table_cell", "content": [
                {"type": "paragraph", "content": [
                    {"type": "text", "text": "x", "marks": [{"type": "em"}]}]}]}),
        ] {
            assert!(valid(node.clone()), "refused valid {node}");
        }
    }

    #[test]
    fn link_marks_need_a_string_href() {
        // Oracle: prosemirror-schema-basic declares the link mark
        // `attrs: {href: {}, title: {default: null}}`; with no default
        // for `href`, prosemirror-model (verified against 1.25.12,
        // the version in web/package.json) throws in `Mark.fromJSON`
        // for a link mark whose `href` is missing or not a string —
        // "No value supplied for attribute href" / "Expected value of
        // type string for attribute href". Every step shape that
        // carries a mark is refused the same way.
        let size = document_content_size(&hello_doc(), ContentMode::Markdown);
        let refused = |step: Value| check_steps(rich(), size, &[step]).unwrap_err().reason;
        for step in [
            // Step-level marks: no attrs at all, empty attrs, a null
            // href and a numeric href all fail the client's parse.
            json!({"stepType": "addMark", "from": 1, "to": 6, "mark": {"type": "link"}}),
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": null}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": 42}}}),
            json!({"stepType": "removeMark", "from": 1, "to": 6, "mark": {"type": "link"}}),
            json!({"stepType": "addNodeMark", "pos": 0, "mark": {"type": "link"}}),
            // A slice node's marks go through the same check.
            json!({"stepType": "replace", "from": 12, "to": 12,
                   "slice": {"content": [{"type": "text", "text": "!",
                       "marks": [{"type": "link"}]}]}}),
        ] {
            let reason = refused(step.clone());
            assert!(reason.contains("link"), "{reason}");
            assert!(reason.contains("href"), "{reason}");
        }
        // Valid controls: a link mark with a string href (with and
        // without the optional title), and marks with no required
        // attrs carrying none.
        for step in [
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com"}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com", "title": "x"}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6, "mark": {"type": "strong"}}),
            json!({"stepType": "replace", "from": 12, "to": 12,
                   "slice": {"content": [{"type": "text", "text": "!",
                       "marks": [{"type": "link", "attrs": {"href": "https://example.com"}}]}]}}),
        ] {
            assert!(
                check_steps(rich(), size, &[step.clone()]).is_ok(),
                "refused valid {step}"
            );
        }
    }

    #[test]
    fn link_mark_titles_must_be_strings_or_null() {
        // Oracle: `prosemirror-schema-basic` declares the link mark
        // `attrs: {href: {validate: "string"}, title: {default: null,
        // validate: "string|null"}}`, and `editor.ts` never updates
        // the link mark (its marks are the basic marks plus
        // `strikethrough`), so the validation is live in the editor
        // schema. prosemirror-model (verified against 1.25.12, the
        // version in web/package.json) throws in `Mark.fromJSON` for
        // a present title of the wrong type — "Expected value of
        // type string,null for attribute title on type link, got
        // number" — while an absent title takes the default. Every
        // step shape that carries a mark is refused the same way.
        let size = document_content_size(&hello_doc(), ContentMode::Markdown);
        let refused = |step: Value| check_steps(rich(), size, &[step]).unwrap_err().reason;
        for step in [
            // A numeric, boolean, object and array title all fail
            // the client's parse, in step marks and slice marks.
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com", "title": 42}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com", "title": true}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com", "title": {}}}}),
            json!({"stepType": "removeMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com", "title": []}}}),
            json!({"stepType": "addNodeMark", "pos": 0,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com", "title": 42}}}),
            json!({"stepType": "replace", "from": 12, "to": 12,
                   "slice": {"content": [{"type": "text", "text": "!",
                       "marks": [{"type": "link", "attrs": {"href": "https://example.com", "title": 42}}]}]}}),
        ] {
            let reason = refused(step.clone());
            assert!(reason.contains("link"), "{reason}");
            assert!(reason.contains("title"), "{reason}");
        }
        // Valid controls: a string title, an explicit null title and
        // no title at all (the declared default applies), plus a
        // mark with no typed attrs carrying a title-shaped field
        // nowhere.
        for step in [
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com", "title": "x"}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com", "title": null}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6,
                   "mark": {"type": "link", "attrs": {"href": "https://example.com"}}}),
            json!({"stepType": "addMark", "from": 1, "to": 6, "mark": {"type": "strong"}}),
            json!({"stepType": "replace", "from": 12, "to": 12,
                   "slice": {"content": [{"type": "text", "text": "!",
                       "marks": [{"type": "link", "attrs": {"href": "https://example.com", "title": "x"}}]}]}}),
        ] {
            assert!(
                check_steps(rich(), size, &[step.clone()]).is_ok(),
                "refused valid {step}"
            );
        }
    }

    #[test]
    fn image_nodes_need_a_string_src() {
        // Oracle: `web/src/editor.ts` declares the image node
        // `attrs: {src: {}, alt: {default: null}, title: {default:
        // null}, …}`; with no default for `src`, prosemirror-model
        // (the attr computation slice 7 verified against 1.25.12 for
        // the link mark's `href`) throws in `Node.fromJSON` for an
        // image whose `src` is missing or not a string — "No value
        // supplied for attribute src". Every slice position that
        // carries a node is refused the same way.
        let refused = |node: Value| {
            let step = json!({"stepType": "replace", "from": 0, "to": 0,
                              "slice": {"content": [node]}});
            check_steps(rich(), 2, &[step]).unwrap_err().reason
        };
        for node in [
            // No attrs at all, empty attrs, a null src and a numeric
            // src all fail the client's parse.
            json!({"type": "image"}),
            json!({"type": "image", "attrs": {}}),
            json!({"type": "image", "attrs": {"src": null}}),
            json!({"type": "image", "attrs": {"src": 42}}),
            // Nested inside a paragraph, the natural inline parent.
            json!({"type": "paragraph", "content": [{"type": "image"}]}),
        ] {
            let reason = refused(node.clone());
            assert!(reason.contains("image"), "{reason}");
            assert!(reason.contains("src"), "{reason}");
        }
        // Valid controls: an image with a string src (bare, and with
        // the optional defaulted attrs), and leaf nodes with no
        // required attrs carrying none.
        let valid = |node: Value| {
            let step = json!({"stepType": "replace", "from": 0, "to": 0,
                              "slice": {"content": [node]}});
            check_steps(rich(), 2, &[step]).is_ok()
        };
        for node in [
            json!({"type": "image", "attrs": {"src": "x.png"}}),
            json!({"type": "image", "attrs": {"src": "x.png", "alt": "x", "title": null}}),
            json!({"type": "paragraph", "content": [
                {"type": "image", "attrs": {"src": "x.png"}}]}),
            json!({"type": "hard_break"}),
            json!({"type": "horizontal_rule"}),
        ] {
            assert!(valid(node.clone()), "refused valid {node}");
        }
    }

    #[test]
    fn numeric_node_attrs_must_be_numbers() {
        // Oracle: `prosemirror-schema-basic` declares the heading
        // node `attrs: {level: {default: 1, validate: "number"}}`
        // and `prosemirror-schema-list` declares `ordered_list`
        // `attrs: {order: {default: 1, validate: "number"}}`;
        // `editor.ts` keeps both validations. prosemirror-model
        // (verified against 1.25.12, the version in web/package.json)
        // throws in `Node.fromJSON` for a present attr of the wrong
        // type — "Expected value of type number for attribute level
        // on type heading, got string" — while an absent attr takes
        // the default and any JSON number parses.
        let refused = |node: Value| {
            let step = json!({"stepType": "replace", "from": 0, "to": 0,
                              "slice": {"content": [node]}});
            check_steps(rich(), 2, &[step]).unwrap_err().reason
        };
        for (node, field) in [
            // A string, null and boolean level/order all fail the
            // client's parse.
            (json!({"type": "heading", "attrs": {"level": "2"}}), "level"),
            (
                json!({"type": "heading", "attrs": {"level": null}}),
                "level",
            ),
            (
                json!({"type": "heading", "attrs": {"level": true}}),
                "level",
            ),
            (
                json!({"type": "ordered_list", "attrs": {"order": "3"}}),
                "order",
            ),
            (
                json!({"type": "ordered_list", "attrs": {"order": null}}),
                "order",
            ),
            // Nested inside a blockquote, the natural block parent.
            (
                json!({"type": "blockquote", "content": [
                    {"type": "heading", "attrs": {"level": "2"}}]}),
                "level",
            ),
        ] {
            let reason = refused(node.clone());
            assert!(reason.contains(field), "{reason}");
            assert!(reason.contains("numeric"), "{reason}");
        }
        // Valid controls: no attrs (the declared defaults apply), an
        // empty attrs object, and JSON numbers — including a
        // fractional one, since `validate: "number"` checks the type
        // only, never the range or integrality.
        let valid = |node: Value| {
            let step = json!({"stepType": "replace", "from": 0, "to": 0,
                              "slice": {"content": [node]}});
            check_steps(rich(), 2, &[step]).is_ok()
        };
        for node in [
            json!({"type": "heading"}),
            json!({"type": "heading", "attrs": {}}),
            json!({"type": "heading", "attrs": {"level": 2},
                    "content": [{"type": "text", "text": "x"}]}),
            json!({"type": "heading", "attrs": {"level": 2.5}}),
            json!({"type": "ordered_list"}),
            json!({"type": "ordered_list", "attrs": {"order": 3}, "content": [
                {"type": "list_item", "content": [{"type": "paragraph"}]}]}),
        ] {
            assert!(valid(node.clone()), "refused valid {node}");
        }
    }

    /// The model of a base document under the rich schema.
    fn model(doc: &Value) -> DocModel {
        DocModel::from_doc(doc, ContentMode::Markdown)
    }

    /// `<p>a</p><p>b</p>`: content size 6; the paragraphs span
    /// 0..3 and 3..6, their text runs 1..2 and 4..5.
    fn two_para_doc() -> Value {
        json!({"type": "doc", "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "a"}]},
            {"type": "paragraph", "content": [{"type": "text", "text": "b"}]},
        ]})
    }

    /// `<blockquote><p>x</p></blockquote>`: content size 5; the
    /// paragraph spans 1..4, its text run 2..3.
    fn bq_doc() -> Value {
        json!({"type": "doc", "content": [
            {"type": "blockquote", "content": [
                {"type": "paragraph", "content": [{"type": "text", "text": "x"}]}]},
        ]})
    }

    fn refused_in_doc(doc: &Value, step: Value) -> String {
        check_steps_in_doc(rich(), &model(doc), &[step])
            .unwrap_err()
            .reason
    }

    fn accepted_in_doc(doc: &Value, step: Value) -> DocModel {
        check_steps_in_doc(rich(), &model(doc), &[step]).unwrap()
    }

    #[test]
    fn applied_replace_respects_the_positions_depths() {
        // Oracle: `StepResult.fromReplace` refuses a slice whose
        // openStart exceeds the depth of the position it is
        // inserted at ("Inserted content deeper than insertion
        // position", prosemirror-model 1.25.13, verified against
        // the live libraries) and one whose open depths do not
        // agree on a join depth ("Inconsistent open depths").
        let doc = two_para_doc();
        // At the document level (depth 0) nothing can join.
        let step = json!({"stepType": "replace", "from": 0, "to": 0,
                          "slice": {"content": [{"type": "paragraph"}],
                                    "openStart": 1, "openEnd": 1}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("deeper"), "{reason}");
        // Inside a paragraph (depth 1) an openStart of 1 joins at
        // the document level, but an openEnd of 0 joins at depth 1:
        // the two sides disagree.
        let step = json!({"stepType": "replace", "from": 1, "to": 4,
                          "slice": {"content": [{"type": "paragraph"}],
                                    "openStart": 1, "openEnd": 0}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("inconsistent"), "{reason}");
        // Controls: the same slice with agreeing depths applies,
        // both as a pure insertion and replacing a text run.
        let step = json!({"stepType": "replace", "from": 1, "to": 1,
                          "slice": {"content": [{"type": "paragraph"}],
                                    "openStart": 1, "openEnd": 1}});
        accepted_in_doc(&doc, step);
        let step = json!({"stepType": "replace", "from": 1, "to": 2,
                          "slice": {"content": [{"type": "paragraph"}],
                                    "openStart": 1, "openEnd": 1}});
        accepted_in_doc(&doc, step);
    }

    #[test]
    fn applied_replace_checks_join_compatibility() {
        // Oracle: where a slice's open chain joins a document node,
        // `replaceThreeWay` calls `checkJoin`, which refuses when
        // the two node types' content expressions cannot start with
        // a common node type ("Cannot join blockquote onto
        // paragraph"). Types sharing an initial type — a heading
        // onto a paragraph, both `inline*` — join fine.
        let doc = hello_doc();
        let step = json!({"stepType": "replace", "from": 1, "to": 12,
                          "slice": {"content": [{"type": "blockquote", "content": [
                              {"type": "paragraph"}]}],
                                    "openStart": 1, "openEnd": 1}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("join"), "{reason}");
        assert!(reason.contains("blockquote"), "{reason}");
        // Controls: a paragraph joins onto a paragraph, and a
        // heading joins onto a paragraph.
        for kind in ["paragraph", "heading"] {
            let step = json!({"stepType": "replace", "from": 1, "to": 12,
                              "slice": {"content": [{"type": kind}],
                                        "openStart": 1, "openEnd": 1}});
            accepted_in_doc(&doc, step);
        }
        // The cross-depth case: joining out of a blockquote into a
        // top-level paragraph at paragraph depth makes the prepared
        // slice join the `to` side through the `from` side's
        // blockquote, which cannot join onto the paragraph.
        let doc = json!({"type": "doc", "content": [
            {"type": "blockquote", "content": [
                {"type": "paragraph", "content": [{"type": "text", "text": "ab"}]}]},
            {"type": "paragraph", "content": [{"type": "text", "text": "cd"}]},
        ]});
        let step = json!({"stepType": "replace", "from": 3, "to": 8,
                          "slice": {"content": [
                              {"type": "paragraph", "content": [
                                  {"type": "text", "text": "z"}]}],
                                    "openStart": 1, "openEnd": 0}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("join"), "{reason}");
        assert!(reason.contains("blockquote"), "{reason}");
    }

    #[test]
    fn applied_replace_checks_rebuilt_nodes_content() {
        // Oracle: `Node.replace` closes every rebuilt node with
        // `validContent`: the node's full child sequence must match
        // its content expression, and no child may carry a mark the
        // node's mark set does not admit ("Invalid content for
        // node X"). The document node's mark set is empty, and so
        // is `code_block`'s (`marks: ""`).
        let doc = two_para_doc();
        // A mark step in disguise: replacing a paragraph's open
        // token with a marked paragraph's.
        let step = json!({"stepType": "replace", "from": 0, "to": 1,
                          "slice": {"content": [
                              {"type": "paragraph", "marks": [{"type": "strong"}]}],
                                    "openStart": 0, "openEnd": 1}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("Invalid content for node doc"), "{reason}");
        // Control: the same replacement unmarked.
        let step = json!({"stepType": "replace", "from": 0, "to": 1,
                          "slice": {"content": [{"type": "paragraph"}],
                                    "openStart": 0, "openEnd": 1}});
        accepted_in_doc(&doc, step);
        // Marked text inserted into a code block.
        let doc = json!({"type": "doc", "content": [
            {"type": "code_block", "content": [{"type": "text", "text": "ab"}]}]});
        let step = json!({"stepType": "replace", "from": 1, "to": 1,
                          "slice": {"content": [
                              {"type": "text", "text": "x",
                               "marks": [{"type": "strong"}]}]}});
        let reason = refused_in_doc(&doc, step);
        assert!(
            reason.contains("Invalid content for node code_block"),
            "{reason}"
        );
        // A list item rebuilt without its leading paragraph:
        // `paragraph block*` is a full match, counts included.
        let doc = json!({"type": "doc", "content": [
            {"type": "ordered_list", "content": [
                {"type": "list_item", "content": [{"type": "paragraph"}]}]}]});
        let step = json!({"stepType": "replace", "from": 2, "to": 4,
                          "slice": {"content": [{"type": "blockquote"}]}});
        let reason = refused_in_doc(&doc, step);
        assert!(
            reason.contains("Invalid content for node list_item"),
            "{reason}"
        );
        // Emptying a table cell: `paragraph+` admits no empty cell.
        let doc = json!({"type": "doc", "content": [
            {"type": "table", "content": [
                {"type": "table_row", "content": [
                    {"type": "table_cell", "content": [
                        {"type": "paragraph", "content": [
                            {"type": "text", "text": "x"}]}]}]}]}]});
        let step = json!({"stepType": "replace", "from": 3, "to": 6, "slice": {}});
        let reason = refused_in_doc(&doc, step);
        assert!(
            reason.contains("Invalid content for node table_cell"),
            "{reason}"
        );
    }

    #[test]
    fn structure_replace_refuses_to_overwrite_content() {
        // Oracle: `ReplaceStep.apply` with `structure: true`
        // refuses when the replaced range contains content
        // (`contentBetween`), where a range spanning only the
        // valley between two siblings — a close token, then an
        // open token — contains none.
        let doc = hello_doc();
        let step = json!({"stepType": "replace", "from": 1, "to": 12,
                          "structure": true, "slice": {}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("overwrite"), "{reason}");
        // Controls: an empty range, and the valley between the two
        // paragraphs of `two_para_doc` — the close token spans
        // 2..3 and the open token 3..4, so the valley range is
        // 2..4: its ends resolve inside the two paragraphs (depth
        // 1 on both sides), and splicing out the two tokens merges
        // the paragraphs.
        let step = json!({"stepType": "replace", "from": 6, "to": 6,
                          "structure": true, "slice": {}});
        accepted_in_doc(&doc, step);
        let step = json!({"stepType": "replace", "from": 2, "to": 4,
                          "structure": true, "slice": {}});
        accepted_in_doc(&two_para_doc(), step);
        // The half-valley 2..3 spans only the close token: its
        // `from` resolves inside the first paragraph (depth 1)
        // while its `to` resolves at the document level (depth
        // 0), so `StepResult.fromReplace` refuses it as
        // inconsistent open depths — not as an overwrite, since
        // the range still contains no content.
        let step = json!({"stepType": "replace", "from": 2, "to": 3,
                          "structure": true, "slice": {}});
        let reason = refused_in_doc(&two_para_doc(), step);
        assert!(reason.contains("inconsistent"), "{reason}");
        let step = json!({"stepType": "replace", "from": 0, "to": 3,
                          "structure": true, "slice": {}});
        let reason = refused_in_doc(&two_para_doc(), step);
        assert!(reason.contains("overwrite"), "{reason}");
    }

    #[test]
    fn replace_around_checks_its_gap() {
        // Oracle: `ReplaceAroundStep.apply` refuses a gap that is
        // not a flat range (its ends at different depths, or
        // diverging below their shared depth) and a gap whose
        // content does not fit where `insert` lands it in the
        // slice (`Slice.insertAt` returning null).
        let doc = bq_doc();
        // From inside the blockquote's text (depth 2) to the end
        // of the document (depth 0): not flat.
        let step = json!({"stepType": "replaceAround", "from": 0,
                          "gapFrom": 2, "gapTo": 5, "to": 5, "insert": 0,
                          "slice": {"content": [{"type": "paragraph"}]}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("flat"), "{reason}");
        // A paragraph does not fit inside a paragraph's text:
        // the gap (a whole paragraph) lands in an `inline*` parent.
        let doc = json!({"type": "doc", "content": [
            {"type": "blockquote", "content": [
                {"type": "paragraph", "content": [{"type": "text", "text": "x"}]}]},
            {"type": "paragraph", "content": [{"type": "text", "text": "y"}]},
        ]});
        let step = json!({"stepType": "replaceAround", "from": 0,
                          "gapFrom": 1, "gapTo": 4, "to": 8, "insert": 2,
                          "slice": {"content": [
                              {"type": "paragraph", "content": [
                                  {"type": "text", "text": "q"}]}]}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("fit"), "{reason}");
        // Controls: the same gap into a blockquote fits, and
        // wrapping a paragraph's own text in a fresh paragraph is
        // the identity on the model.
        let step = json!({"stepType": "replaceAround", "from": 0,
                          "gapFrom": 1, "gapTo": 4, "to": 8, "insert": 1,
                          "slice": {"content": [{"type": "blockquote"}]}});
        accepted_in_doc(&doc, step);
        let doc = hello_doc();
        let step = json!({"stepType": "replaceAround", "from": 0,
                          "gapFrom": 1, "gapTo": 12, "to": 13, "insert": 1,
                          "slice": {"content": [{"type": "paragraph"}]}});
        let after = accepted_in_doc(&doc, step);
        assert_eq!(after, model(&doc));
    }

    #[test]
    fn node_steps_need_a_node_they_can_rebuild() {
        // Oracle: `AttrStep.apply` and the node-mark steps fail
        // when `doc.nodeAt(pos)` finds no node ("No node at …
        // step's position") and throw when it finds a text node
        // (`NodeType.create` cannot construct text nodes); an
        // attr value is then type-checked against the node's
        // declared attrs, as in `Node.fromJSON`.
        let doc = hello_doc();
        // Position 12 is the paragraph's end boundary: no node.
        let step = json!({"stepType": "attr", "pos": 12, "attr": "level", "value": 2});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("no node"), "{reason}");
        // Position 1 is inside the text run: the text node itself.
        let step = json!({"stepType": "attr", "pos": 1, "attr": "level", "value": 2});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("text node"), "{reason}");
        let step = json!({"stepType": "addNodeMark", "pos": 12, "mark": {"type": "strong"}});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("no node"), "{reason}");
        // An attr the paragraph does not declare is dropped by the
        // rebuild: the step applies.
        let step = json!({"stepType": "attr", "pos": 0, "attr": "level", "value": 2});
        accepted_in_doc(&doc, step);
        // Heading `level` is `validate: "number"`: a string and a
        // null refuse, a number — and an absent value, which takes
        // the default — apply.
        let doc = json!({"type": "doc", "content": [
            {"type": "heading", "content": [{"type": "text", "text": "hi"}]}]});
        for value in [json!("2"), json!(null)] {
            let step = json!({"stepType": "attr", "pos": 0, "attr": "level", "value": value});
            let reason = refused_in_doc(&doc, step);
            assert!(reason.contains("level"), "{reason}");
        }
        let step = json!({"stepType": "attr", "pos": 0, "attr": "level", "value": 3});
        accepted_in_doc(&doc, step);
        let step = json!({"stepType": "attr", "pos": 0, "attr": "level"});
        accepted_in_doc(&doc, step);
        // Image `src` has no default: a missing or non-string
        // value refuses.
        let doc = json!({"type": "doc", "content": [
            {"type": "paragraph", "content": [
                {"type": "image", "attrs": {"src": "x.png"}}]}]});
        let step = json!({"stepType": "attr", "pos": 1, "attr": "src"});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("src"), "{reason}");
        let step = json!({"stepType": "attr", "pos": 1, "attr": "src", "value": 42});
        let reason = refused_in_doc(&doc, step);
        assert!(reason.contains("src"), "{reason}");
        let step = json!({"stepType": "attr", "pos": 1, "attr": "src", "value": "y.png"});
        accepted_in_doc(&doc, step);
        // Node marks go through the same rebuild as a replace: a
        // mark on the top-level paragraph is refused by the
        // document node's empty mark set, a mark on the image
        // (whose parent is a paragraph) applies, and removing a
        // mark the paragraph does not have applies too.
        let step = json!({"stepType": "addNodeMark", "pos": 0, "mark": {"type": "strong"}});
        let reason = refused_in_doc(&hello_doc(), step);
        assert!(reason.contains("Invalid content for node doc"), "{reason}");
        let step = json!({"stepType": "addNodeMark", "pos": 1, "mark": {"type": "strong"}});
        accepted_in_doc(&doc, step);
        let step = json!({"stepType": "removeNodeMark", "pos": 0, "mark": {"type": "strong"}});
        accepted_in_doc(&hello_doc(), step);
    }

    #[test]
    fn mark_steps_update_the_model() {
        // Oracle: `AddMarkStep.apply` adds the mark to the atoms
        // of the range whose parent admits the mark type — so a
        // code block's text stays unmarked — and
        // `RemoveMarkStep.apply` strips it from every node in the
        // range. The model afterwards equals the model of the
        // correspondingly edited document.
        let doc = hello_doc();
        let step = json!({"stepType": "addMark", "from": 1, "to": 6,
                          "mark": {"type": "strong"}});
        let after = accepted_in_doc(&doc, step);
        let marked = json!({"type": "doc", "content": [
            {"type": "paragraph", "content": [
                {"type": "text", "text": "hello", "marks": [{"type": "strong"}]},
                {"type": "text", "text": " world"}]}]});
        assert_eq!(after, model(&marked));
        // Into a code block the step applies but marks nothing.
        let doc = json!({"type": "doc", "content": [
            {"type": "code_block", "content": [{"type": "text", "text": "ab"}]}]});
        let step = json!({"stepType": "addMark", "from": 1, "to": 3,
                          "mark": {"type": "strong"}});
        let after = accepted_in_doc(&doc, step);
        assert_eq!(after, model(&doc));
        // Removing the mark restores the unmarked model.
        let step = json!({"stepType": "removeMark", "from": 1, "to": 6,
                          "mark": {"type": "strong"}});
        let after = check_steps_in_doc(rich(), &model(&marked), &[step]).unwrap();
        assert_eq!(after, model(&hello_doc()));
    }

    #[test]
    fn base_document_content_outside_the_schema_stays_permissive() {
        // `Document::new` builds a raw-mode document holding a
        // paragraph — content the raw schema does not describe,
        // which the server produced itself. Steps against such a
        // base stay as permissive as `document_content_size` has
        // always been; only what a step itself introduces is held
        // to the schema (and `check_step` refuses out-of-schema
        // slice nodes before application ever sees them).
        let doc = json!({"type": "doc", "content": [{"type": "paragraph"}]});
        let raw_model = DocModel::from_doc(&doc, ContentMode::Raw);
        let step = json!({"stepType": "replace", "from": 0, "to": 0});
        check_steps_in_doc(raw(), &raw_model, &[step]).unwrap();
        // A raw document the schema does describe is still fully
        // checked: marked text cannot enter its code block.
        let doc = json!({"type": "doc", "content": [
            {"type": "code_block", "content": [{"type": "text", "text": "ab"}]}]});
        let raw_model = DocModel::from_doc(&doc, ContentMode::Raw);
        let step = json!({"stepType": "replace", "from": 1, "to": 1,
                          "slice": {"content": [
                              {"type": "text", "text": "x",
                               "marks": [{"type": "strong"}]}]}});
        // (The raw schema has no marks at all, so this is refused
        // by the slice checks already; what matters is that the
        // plain control below applies.)
        assert!(check_steps_in_doc(raw(), &raw_model, &[step]).is_err());
        let step = json!({"stepType": "replace", "from": 1, "to": 1,
                          "slice": {"content": [{"type": "text", "text": "x"}]}});
        check_steps_in_doc(raw(), &raw_model, &[step]).unwrap();
    }

    #[test]
    fn batches_apply_step_by_step() {
        // A batch is checked against the document each step leaves
        // behind: a step may edit what an earlier step created, and
        // a step past the end of what remains is refused at its
        // own index.
        let doc = two_para_doc();
        let steps = vec![
            json!({"stepType": "replace", "from": 6, "to": 6,
                   "slice": {"content": [{"type": "paragraph"}]}}),
            json!({"stepType": "replace", "from": 7, "to": 7,
                   "slice": {"content": [{"type": "text", "text": "z"}]}}),
        ];
        let after = check_steps_in_doc(rich(), &model(&doc), &steps).unwrap();
        assert_eq!(after.content_size(), 9);
        assert_eq!(
            check_steps(rich(), 6, &steps).unwrap(),
            after.content_size(),
            "the size bookkeeping and the model agree"
        );
        let steps = vec![
            json!({"stepType": "replace", "from": 0, "to": 3, "slice": {}}),
            json!({"stepType": "replace", "from": 5, "to": 5,
                   "slice": {"content": [{"type": "text", "text": "z"}]}}),
        ];
        let refusal = check_steps_in_doc(rich(), &model(&doc), &steps).unwrap_err();
        assert_eq!(refusal.index, 1, "{refusal}");
    }
}
