//! D5 link display: the graph view model and its interaction contract.
//!
//! A Rust port of the D5 slice 1 reference (`view_reference.py` in
//! `doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures/`),
//! with the floor's label sanitising from slice 4. Design record:
//! `note.md` in the same directory (#13888); consumed by the core graph
//! app (#14037).
//!
//! A [`Frame`] answers one focus query for one viewer: which nodes and
//! edges it holds, where each node sits in the shared polar layout (ring
//! = hop, angle in 1/65536 of a turn), and what each intent answers. It
//! draws nothing: pixels, cells and escape sequences belong to renderers.
//! [`floor_lines`] is the list/tree floor every renderer must be able to
//! produce, and slice 4's conformance checklist pins its bytes.
//!
//! The rules carried from the record:
//!
//! - A viewer sees an object only when they can read its area; a link is
//!   seen only when the link and both endpoints are readable. An
//!   unreadable focus and a missing one are refused alike.
//! - Supersede is history, never an edge: a supersede by the same author
//!   folds the old and new objects into one node that shows its chain
//!   head, badged `edited` (and `fork` when there are two heads). A
//!   supersede by another author is ignored and reported.
//! - Unknown verbs are kept and skipped, and counted.
//! - A link that is itself linked to becomes a link node joined to its two
//!   endpoints by structural `endpoint` edges.
//! - Expansion is breadth-first in a fixed order (replies first, incoming
//!   before outgoing, then by claimed time), bounded by radius and budget;
//!   cuts are reported, and every node says how many neighbours it left
//!   out (`+N more`).
//! - Claimed times are claims: a time-filtered frame says so.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

/// The verbs a frame can draw, in expansion order (D3 v1 plus D2's embed).
pub const DRAWN_VERBS: [&str; 6] = ["reply", "quote", "embed", "mention", "attach", "nest"];
/// Structural edge joining a link node to one of its endpoints.
pub const ENDPOINT: &str = "endpoint";
/// One full turn in angle units.
pub const TURN: u32 = 65_536;
/// Hops shown when a query names no radius.
pub const DEFAULT_RADIUS: u32 = 2;
/// Largest radius a query may ask for.
pub const MAX_RADIUS: u32 = 4;
/// Nodes shown when a query names no budget.
pub const DEFAULT_BUDGET: usize = 200;
/// Largest budget a query may ask for.
pub const MAX_BUDGET: usize = 2000;
/// Hops 0 and 1 are bright; deeper nodes are dimmed context.
pub const BRIGHT_HOPS: u32 = 1;
/// Longest label, in characters, before it is cut with an ellipsis.
pub const LABEL_CHARS: usize = 60;

const SUPERSEDE: &str = "supersede";

fn verb_rank(verb: &str) -> usize {
    DRAWN_VERBS
        .iter()
        .position(|drawn| *drawn == verb)
        .unwrap_or(DRAWN_VERBS.len())
}

fn is_known_verb(verb: &str) -> bool {
    verb == SUPERSEDE || DRAWN_VERBS.contains(&verb)
}

/// The semantic style of an edge, from D3's per-verb rendering hints.
pub fn edge_style(verb: &str) -> &'static str {
    match verb {
        "reply" => "conversation",
        "quote" => "pinned-reference",
        "embed" => "transclusion",
        "mention" => "reference",
        "attach" => "carry",
        "nest" => "containment",
        _ => "link-endpoint",
    }
}

/// Why a query or an intent was refused, with the record's stable code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameError {
    /// The radius is not in `0..=4`.
    RadiusOutOfRange,
    /// The budget is not in `1..=2000`.
    BudgetOutOfRange,
    /// A verb filter names a verb that is never drawn (such as supersede).
    VerbNotDrawable,
    /// The focus is unreadable or missing; the two answer alike.
    FocusUnavailable,
    /// The `within` container is unreadable or missing.
    WithinUnavailable,
    /// The focus is not nested under the `within` container.
    FocusOutsideWithin,
    /// An intent names a node or edge that is not in the frame.
    TargetNotInFrame,
}

impl FrameError {
    /// The stable code the record and the references use.
    pub const fn code(self) -> &'static str {
        match self {
            Self::RadiusOutOfRange => "radius_out_of_range",
            Self::BudgetOutOfRange => "budget_out_of_range",
            Self::VerbNotDrawable => "verb_not_drawable",
            Self::FocusUnavailable => "focus_unavailable",
            Self::WithinUnavailable => "within_unavailable",
            Self::FocusOutsideWithin => "focus_outside_within",
            Self::TargetNotInFrame => "target_not_in_frame",
        }
    }
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.code())
    }
}

impl std::error::Error for FrameError {}

/// Who may read an area: everyone (`"public"`) or the named viewers.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(untagged)]
pub enum Readers {
    /// The literal `"public"`; any other string grants no one.
    Everyone(String),
    /// Only these viewers.
    Only(Vec<String>),
}

impl Readers {
    fn admits(&self, viewer: &str) -> bool {
        match self {
            Self::Everyone(word) => word == "public",
            Self::Only(viewers) => viewers.iter().any(|named| named == viewer),
        }
    }
}

/// An object as the fixtures and a graph source describe it.
#[derive(Clone, Debug, Deserialize)]
pub struct ObjectData {
    /// Stable object id.
    pub object_id: String,
    /// Object kind, such as `note`.
    pub kind: String,
    /// Author id.
    pub author: String,
    /// Area that decides who may read it.
    pub area: String,
    /// Claimed creation time (RFC 3339, compared as text).
    pub created_claim: String,
    /// Title, if any.
    #[serde(default)]
    pub title: Option<String>,
    /// Body text, if any.
    #[serde(default)]
    pub body: Option<String>,
}

/// A typed link between two objects. A link is itself an object.
#[derive(Clone, Debug, Deserialize)]
pub struct LinkData {
    /// Stable link object id.
    pub object_id: String,
    /// D3 verb.
    pub verb: String,
    /// Source object id.
    pub source: String,
    /// Target object id.
    pub target: String,
    /// Author id.
    pub author: String,
    /// Area that decides who may read the link.
    pub area: String,
    /// Claimed creation time.
    pub created_claim: String,
}

/// The input graph: areas, objects and links.
#[derive(Clone, Debug, Deserialize)]
pub struct GraphData {
    /// Readers per area.
    pub areas: BTreeMap<String, Readers>,
    /// Plain objects.
    pub objects: Vec<ObjectData>,
    /// Links, which are objects too.
    pub links: Vec<LinkData>,
}

#[derive(Clone, Debug)]
struct Object {
    id: String,
    is_link: bool,
    kind: String,
    verb: String,
    source: String,
    target: String,
    author: String,
    area: String,
    created_claim: String,
    title: Option<String>,
    body: Option<String>,
}

/// A graph indexed for frame building.
#[derive(Clone, Debug)]
pub struct Graph {
    areas: BTreeMap<String, Readers>,
    objects: BTreeMap<String, Object>,
    links: Vec<String>,
}

impl Graph {
    /// Index graph data. Later entries with the same id replace earlier ones.
    pub fn new(data: GraphData) -> Self {
        let mut objects = BTreeMap::new();
        for object in data.objects {
            objects.insert(
                object.object_id.clone(),
                Object {
                    id: object.object_id,
                    is_link: false,
                    kind: object.kind,
                    verb: String::new(),
                    source: String::new(),
                    target: String::new(),
                    author: object.author,
                    area: object.area,
                    created_claim: object.created_claim,
                    title: object.title,
                    body: object.body,
                },
            );
        }
        let mut links = Vec::new();
        for link in data.links {
            links.push(link.object_id.clone());
            objects.insert(
                link.object_id.clone(),
                Object {
                    id: link.object_id,
                    is_link: true,
                    kind: "link".to_owned(),
                    verb: link.verb,
                    source: link.source,
                    target: link.target,
                    author: link.author,
                    area: link.area,
                    created_claim: link.created_claim,
                    title: None,
                    body: None,
                },
            );
        }
        Self {
            areas: data.areas,
            objects,
            links,
        }
    }

    /// Parse graph JSON in the fixtures' shape.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        Ok(Self::new(serde_json::from_str(text)?))
    }

    /// Whether `viewer` may read `object_id`. A missing object is unreadable.
    pub fn readable(&self, viewer: &str, object_id: &str) -> bool {
        self.objects.get(object_id).is_some_and(|object| {
            self.areas
                .get(&object.area)
                .is_some_and(|readers| readers.admits(viewer))
        })
    }

    fn object(&self, object_id: &str) -> Option<&Object> {
        self.objects.get(object_id)
    }

    fn claim_of(&self, object_id: &str) -> &str {
        self.object(object_id)
            .map_or("", |object| object.created_claim.as_str())
    }
}

#[derive(Clone, Debug)]
struct ViewEdge {
    id: String,
    verb: String,
    of_verb: Option<String>,
    author: String,
    source_node: String,
    target_node: String,
}

impl ViewEdge {
    fn filter_verb(&self) -> &str {
        self.of_verb.as_deref().unwrap_or(&self.verb)
    }
}

/// Everything one viewer can see: readable objects, chains and edges.
struct View {
    invalid_supersedes: Vec<String>,
    unknown_verbs: usize,
    node_of: BTreeMap<String, String>,
    chains: BTreeMap<String, Vec<String>>,
    heads: BTreeMap<String, Vec<String>>,
    edges: Vec<ViewEdge>,
}

impl View {
    fn new(graph: &Graph, viewer: &str) -> Self {
        let readable_links: Vec<&Object> = graph
            .links
            .iter()
            .filter_map(|id| graph.object(id))
            .filter(|link| {
                graph.readable(viewer, &link.id)
                    && graph.readable(viewer, &link.source)
                    && graph.readable(viewer, &link.target)
            })
            .collect();

        let mut invalid_supersedes = Vec::new();
        let mut successors: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut predecessor: HashMap<&str, &str> = HashMap::new();
        for link in &readable_links {
            if link.verb != SUPERSEDE {
                continue;
            }
            let (old, new) = (link.target.as_str(), link.source.as_str());
            let same_author = graph
                .object(old)
                .zip(graph.object(new))
                .is_some_and(|(old, new)| old.author == new.author);
            if !same_author {
                invalid_supersedes.push(link.id.clone());
                continue;
            }
            successors.entry(old).or_default().push(new);
            predecessor.insert(new, old);
        }

        let mut node_of = BTreeMap::new();
        let mut chains: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for object_id in graph.objects.keys() {
            if !graph.readable(viewer, object_id) {
                continue;
            }
            let mut root = object_id.as_str();
            let mut seen = BTreeSet::new();
            while let Some(previous) = predecessor.get(root) {
                // A supersede cycle has no root; stop where it closes.
                if !seen.insert(root) {
                    break;
                }
                root = previous;
            }
            node_of.insert(object_id.clone(), root.to_owned());
            chains
                .entry(root.to_owned())
                .or_default()
                .push(object_id.clone());
        }
        let heads = chains
            .iter()
            .map(|(root, members)| {
                let mut heads: Vec<String> = members
                    .iter()
                    .filter(|member| successors.get(member.as_str()).is_none_or(Vec::is_empty))
                    .cloned()
                    .collect();
                heads.sort();
                if heads.is_empty() {
                    heads.push(root.clone());
                }
                (root.clone(), heads)
            })
            .collect();

        let mut unknown_verbs = 0;
        let mut edges = Vec::new();
        for link in &readable_links {
            if link.verb == SUPERSEDE {
                continue;
            }
            if !is_known_verb(&link.verb) {
                unknown_verbs += 1;
                continue;
            }
            let (Some(source), Some(target)) =
                (node_of.get(&link.source), node_of.get(&link.target))
            else {
                continue;
            };
            if source == target {
                continue;
            }
            edges.push(ViewEdge {
                id: link.id.clone(),
                verb: link.verb.clone(),
                of_verb: None,
                author: link.author.clone(),
                source_node: source.clone(),
                target_node: target.clone(),
            });
        }
        let linked_links: BTreeSet<String> = edges
            .iter()
            .flat_map(|edge| [&edge.source_node, &edge.target_node])
            .filter(|end| graph.object(end).is_some_and(|object| object.is_link))
            .cloned()
            .collect();
        for link_id in linked_links {
            let Some(link) = graph.object(&link_id) else {
                continue;
            };
            if !is_known_verb(&link.verb) || link.verb == SUPERSEDE {
                continue;
            }
            for (end, end_id) in [("source", &link.source), ("target", &link.target)] {
                let Some(target_node) = node_of.get(end_id) else {
                    continue;
                };
                edges.push(ViewEdge {
                    id: format!("{link_id}/{end}"),
                    verb: ENDPOINT.to_owned(),
                    of_verb: Some(link.verb.clone()),
                    author: link.author.clone(),
                    source_node: link_id.clone(),
                    target_node: target_node.clone(),
                });
            }
        }
        edges.sort_by(|a, b| a.id.cmp(&b.id));

        Self {
            invalid_supersedes,
            unknown_verbs,
            node_of,
            chains,
            heads,
            edges,
        }
    }

    /// The object a node displays: its first chain head.
    fn shown<'a>(&'a self, node: &'a str) -> &'a str {
        self.heads
            .get(node)
            .and_then(|heads| heads.first())
            .map_or(node, String::as_str)
    }

    fn badges(&self, node: &str) -> Vec<String> {
        let mut badges = Vec::new();
        if self.chains.get(node).is_some_and(|chain| chain.len() > 1) {
            badges.push("edited".to_owned());
        }
        if self.heads.get(node).is_some_and(|heads| heads.len() > 1) {
            badges.push("fork".to_owned());
        }
        badges
    }
}

/// A focus query as a caller writes it; `None` takes the default.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
pub struct QueryIn {
    /// The object to centre on.
    pub focus: String,
    /// Hops to expand (default 2, at most 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<i64>,
    /// Most nodes to show (default 200, at most 2000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<i64>,
    /// Verbs to draw (default all drawable verbs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verbs: Option<Vec<String>>,
    /// Only show nodes whose shown object has one of these authors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authors: Option<Vec<String>>,
    /// Only show nodes claimed at or after this time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// Only show nodes claimed before this time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// Only show nodes nested (transitively) under this container.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
}

/// A query after defaults and validation.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct Query {
    /// The object the query centred on.
    pub focus: String,
    /// Hops expanded.
    pub radius: u32,
    /// Node budget.
    pub budget: usize,
    /// Drawn verbs, in expansion order.
    pub verbs: Vec<String>,
    /// Author filter, sorted.
    pub authors: Option<Vec<String>>,
    /// Lower time bound (claimed).
    pub since: Option<String>,
    /// Upper time bound (claimed, exclusive).
    pub until: Option<String>,
    /// Container the frame stays inside.
    pub within: Option<String>,
}

impl Query {
    fn normalise(query: &QueryIn) -> Result<Self, FrameError> {
        let radius = query.radius.unwrap_or(i64::from(DEFAULT_RADIUS));
        let radius = u32::try_from(radius)
            .ok()
            .filter(|radius| *radius <= MAX_RADIUS)
            .ok_or(FrameError::RadiusOutOfRange)?;
        let budget = query
            .budget
            .map_or(Ok(DEFAULT_BUDGET), usize::try_from)
            .ok()
            .filter(|budget| (1..=MAX_BUDGET).contains(budget))
            .ok_or(FrameError::BudgetOutOfRange)?;
        let mut verbs: Vec<String> = query
            .verbs
            .clone()
            .unwrap_or_else(|| DRAWN_VERBS.iter().map(|verb| (*verb).to_owned()).collect());
        if verbs
            .iter()
            .any(|verb| !DRAWN_VERBS.contains(&verb.as_str()))
        {
            return Err(FrameError::VerbNotDrawable);
        }
        verbs.sort_by_key(|verb| verb_rank(verb));
        verbs.dedup();
        let authors = query.authors.as_ref().map(|authors| {
            let set: BTreeSet<String> = authors.iter().cloned().collect();
            set.into_iter().collect()
        });
        Ok(Self {
            focus: query.focus.clone(),
            radius,
            budget,
            verbs,
            authors,
            since: query.since.clone(),
            until: query.until.clone(),
            within: query.within.clone(),
        })
    }

    /// The same query with a new focus, in input form.
    pub fn refocused(&self, focus: &str) -> QueryIn {
        QueryIn {
            focus: focus.to_owned(),
            radius: Some(i64::from(self.radius)),
            budget: i64::try_from(self.budget).ok(),
            verbs: Some(self.verbs.clone()),
            authors: self.authors.clone(),
            since: self.since.clone(),
            until: self.until.clone(),
            within: self.within.clone(),
        }
    }
}

/// How a node was reached from its parent in the spanning tree.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct Via {
    /// The edge id.
    pub link: String,
    /// The edge verb (`endpoint` for a link node's structural edge).
    pub verb: String,
    /// `in` when the edge points at the parent, `out` when it leaves it.
    pub direction: Direction,
}

/// Edge direction relative to the node being expanded.
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// The edge points at the expanded node.
    In,
    /// The edge leaves the expanded node.
    Out,
}

/// A node's role in the frame.
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Hop 0.
    Focus,
    /// Bright hops after the focus.
    Neighbour,
    /// Dimmed context past the bright hops.
    Context,
}

impl Role {
    /// The record's name for the role.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::Neighbour => "neighbour",
            Self::Context => "context",
        }
    }
}

/// One node of a frame. A node is a supersede chain; `shows` is its head.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct FrameNode {
    /// Node id: the chain's root object.
    pub id: String,
    /// The object displayed: the chain's first head.
    pub shows: String,
    /// Object kind, or `link` for a link node.
    pub kind: String,
    /// Display label (title, body or id, cut to 60 characters).
    pub label: String,
    /// Author of the shown object.
    pub author: String,
    /// Claimed creation time of the shown object.
    pub created_claim: String,
    /// Hops from the focus.
    pub hop: u32,
    /// Focus, neighbour or context.
    pub role: Role,
    /// Drawn fainter than bright nodes.
    pub dim: bool,
    /// Layout ring (equal to the hop).
    pub ring: u32,
    /// Layout angle in 1/65536 of a turn; the focus is 0.
    pub angle: u32,
    /// Parent in the spanning tree.
    pub parent: Option<String>,
    /// The edge that reached this node.
    pub via: Option<Via>,
    /// `edited` and `fork` badges.
    pub badges: Vec<String>,
    /// Neighbours left out of the frame (`+N more`).
    pub more: usize,
}

/// One edge of a frame.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct FrameEdge {
    /// Link id, or `link/source` and `link/target` for structural edges.
    pub id: String,
    /// Verb.
    pub verb: String,
    /// Semantic style.
    pub style: String,
    /// Source node.
    pub source: String,
    /// Target node.
    pub target: String,
    /// Author.
    pub author: String,
    /// Dimmed when either end is context.
    pub dim: bool,
}

/// Which bounds stopped expansion.
#[derive(Clone, Copy, Debug, Default, Serialize, Eq, PartialEq)]
pub struct Cuts {
    /// A node was left out because the budget was reached.
    pub budget: bool,
    /// A node was left out because it lay past the radius.
    pub radius: bool,
}

/// One frame of the view model: the answer to a focus query.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct Frame {
    /// The viewer the frame was built for.
    pub viewer: String,
    /// The normalised query.
    pub query: Query,
    /// The focus node id.
    pub focus: String,
    /// Nodes, by ring, then angle, then id.
    pub nodes: Vec<FrameNode>,
    /// Edges between frame nodes, by id.
    pub edges: Vec<FrameEdge>,
    /// Which bounds cut the expansion.
    pub cuts: Cuts,
    /// The frame was filtered by claimed time, which is a claim.
    pub claims_untrusted: bool,
    /// Readable links with verbs this view model does not know.
    pub skipped_unknown_verbs: usize,
    /// Supersede links ignored because the authors differ.
    pub ignored_supersedes: Vec<String>,
}

impl Frame {
    /// The node with this id.
    pub fn node(&self, id: &str) -> Option<&FrameNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// The edge with this id.
    pub fn edge(&self, id: &str) -> Option<&FrameEdge> {
        self.edges.iter().find(|edge| edge.id == id)
    }
}

/// An exact fraction of a turn, for the sector layout.
#[derive(Clone, Copy, Debug)]
struct Ratio {
    num: u128,
    den: u128,
}

const fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    a
}

impl Ratio {
    const ZERO: Self = Self { num: 0, den: 1 };
    const ONE: Self = Self { num: 1, den: 1 };

    const fn new(num: u128, den: u128) -> Self {
        let divisor = gcd(num, den);
        if divisor == 0 {
            return Self::ZERO;
        }
        Self {
            num: num / divisor,
            den: den / divisor,
        }
    }

    const fn add(self, other: Self) -> Self {
        Self::new(
            self.num * other.den + other.num * self.den,
            self.den * other.den,
        )
    }

    const fn mul(self, other: Self) -> Self {
        Self::new(self.num * other.num, self.den * other.den)
    }

    const fn half(self) -> Self {
        Self::new(self.num, self.den * 2)
    }

    /// `floor(self * TURN) % TURN`.
    fn turn_angle(self) -> u32 {
        let turn = u128::from(TURN);
        u32::try_from((self.num * turn / self.den) % turn).unwrap_or(0)
    }
}

/// The node and its subtree, transitively nested under `container`.
fn nest_descendants(view: &View, container: &str) -> BTreeSet<String> {
    let mut inside = BTreeSet::from([container.to_owned()]);
    let mut frontier = vec![container.to_owned()];
    while let Some(parent) = frontier.pop() {
        for edge in &view.edges {
            if edge.verb == "nest"
                && edge.target_node == parent
                && inside.insert(edge.source_node.clone())
            {
                frontier.push(edge.source_node.clone());
            }
        }
    }
    inside
}

fn label_of(object: &Object) -> String {
    if object.is_link {
        return format!("{} link", object.verb);
    }
    let text = [object.title.as_deref(), object.body.as_deref()]
        .into_iter()
        .flatten()
        .find(|text| !text.is_empty())
        .unwrap_or(&object.id);
    if text.chars().count() <= LABEL_CHARS {
        text.to_owned()
    } else {
        let mut cut: String = text.chars().take(LABEL_CHARS - 1).collect();
        cut.push('…');
        cut
    }
}

/// Build one frame (record §3): the answer to `query` for `viewer`.
pub fn build_frame(graph: &Graph, viewer: &str, query: &QueryIn) -> Result<Frame, FrameError> {
    let query = Query::normalise(query)?;
    let view = View::new(graph, viewer);
    let focus = view
        .node_of
        .get(&query.focus)
        .cloned()
        .ok_or(FrameError::FocusUnavailable)?;

    let allowed = match &query.within {
        None => None,
        Some(within) => {
            let container = view
                .node_of
                .get(within)
                .ok_or(FrameError::WithinUnavailable)?;
            let allowed = nest_descendants(&view, container);
            if !allowed.contains(&focus) {
                return Err(FrameError::FocusOutsideWithin);
            }
            Some(allowed)
        }
    };

    let passes = |node: &str| -> bool {
        if node == focus {
            return true;
        }
        if allowed
            .as_ref()
            .is_some_and(|allowed| !allowed.contains(node))
        {
            return false;
        }
        let Some(shown) = graph.object(view.shown(node)) else {
            return false;
        };
        if query
            .authors
            .as_ref()
            .is_some_and(|authors| !authors.contains(&shown.author))
        {
            return false;
        }
        let claim = shown.created_claim.as_str();
        if query.since.as_deref().is_some_and(|since| claim < since) {
            return false;
        }
        query.until.as_deref().is_none_or(|until| claim < until)
    };
    let drawn = |edge: &ViewEdge| query.verbs.iter().any(|verb| verb == edge.filter_verb());

    let mut incident: HashMap<&str, Vec<(&ViewEdge, &str, Direction)>> = HashMap::new();
    for edge in &view.edges {
        if !drawn(edge) || !(passes(&edge.source_node) && passes(&edge.target_node)) {
            continue;
        }
        incident
            .entry(edge.source_node.as_str())
            .or_default()
            .push((edge, edge.target_node.as_str(), Direction::Out));
        incident
            .entry(edge.target_node.as_str())
            .or_default()
            .push((edge, edge.source_node.as_str(), Direction::In));
    }
    for items in incident.values_mut() {
        items.sort_by(|a, b| {
            let key = |(edge, other, direction): &(&ViewEdge, &str, Direction)| {
                (
                    verb_rank(&edge.verb),
                    *direction,
                    graph.claim_of(view.shown(other)).to_owned(),
                    (*other).to_owned(),
                    edge.id.clone(),
                )
            };
            key(a).cmp(&key(b))
        });
    }

    // Breadth-first expansion in the fixed order, bounded by radius and budget.
    let mut hop: HashMap<String, u32> = HashMap::from([(focus.clone(), 0)]);
    let mut parent: HashMap<String, Option<String>> = HashMap::from([(focus.clone(), None)]);
    let mut via: HashMap<String, Option<Via>> = HashMap::from([(focus.clone(), None)]);
    let mut children: HashMap<String, Vec<String>> = HashMap::from([(focus.clone(), Vec::new())]);
    let mut queue = vec![focus.clone()];
    let mut cuts = Cuts::default();
    let mut head = 0;
    while head < queue.len() {
        let node = queue[head].clone();
        head += 1;
        let node_hop = hop.get(&node).copied().unwrap_or(0);
        for (edge, other, direction) in incident.get(node.as_str()).into_iter().flatten() {
            if hop.contains_key(*other) {
                continue;
            }
            if node_hop == query.radius {
                cuts.radius = true;
                continue;
            }
            if queue.len() == query.budget {
                cuts.budget = true;
                continue;
            }
            let other = (*other).to_owned();
            hop.insert(other.clone(), node_hop + 1);
            parent.insert(other.clone(), Some(node.clone()));
            via.insert(
                other.clone(),
                Some(Via {
                    link: edge.id.clone(),
                    verb: edge.verb.clone(),
                    direction: *direction,
                }),
            );
            children.insert(other.clone(), Vec::new());
            children
                .entry(node.clone())
                .or_default()
                .push(other.clone());
            queue.push(other);
        }
    }

    let in_frame: BTreeSet<&str> = queue.iter().map(String::as_str).collect();
    let more: HashMap<&str, usize> = queue
        .iter()
        .map(|node| {
            let left_out: BTreeSet<&str> = incident
                .get(node.as_str())
                .into_iter()
                .flatten()
                .map(|(_, other, _)| *other)
                .filter(|other| !in_frame.contains(other))
                .collect();
            (node.as_str(), left_out.len())
        })
        .collect();

    // Shared polar layout (record §4): ring = hop; each subtree's sector is
    // proportional to its leaf count. Children are pushed in visit order,
    // so a post-order over the queue reversed sees children first.
    let mut leaves: HashMap<&str, u128> = HashMap::new();
    for node in queue.iter().rev() {
        let total: u128 = children
            .get(node)
            .into_iter()
            .flatten()
            .map(|child| leaves.get(child.as_str()).copied().unwrap_or(1))
            .sum();
        leaves.insert(node.as_str(), total.max(1));
    }
    let mut angle: HashMap<&str, u32> = HashMap::new();
    let mut sectors: Vec<(&str, Ratio, Ratio)> = vec![(focus.as_str(), Ratio::ZERO, Ratio::ONE)];
    while let Some((node, start, width)) = sectors.pop() {
        let node_angle = if node == focus {
            0
        } else {
            start.add(width.half()).turn_angle()
        };
        angle.insert(node, node_angle);
        let total = leaves.get(node).copied().unwrap_or(1);
        let mut cursor = start;
        for child in children.get(node).into_iter().flatten() {
            let share = width.mul(Ratio::new(
                leaves.get(child.as_str()).copied().unwrap_or(1),
                total,
            ));
            sectors.push((child.as_str(), cursor, share));
            cursor = cursor.add(share);
        }
    }

    let mut nodes = Vec::with_capacity(queue.len());
    for node in &queue {
        let Some(shown) = graph.object(view.shown(node)) else {
            continue;
        };
        let node_hop = hop.get(node).copied().unwrap_or(0);
        nodes.push(FrameNode {
            id: node.clone(),
            shows: shown.id.clone(),
            kind: shown.kind.clone(),
            label: label_of(shown),
            author: shown.author.clone(),
            created_claim: shown.created_claim.clone(),
            hop: node_hop,
            role: if node_hop == 0 {
                Role::Focus
            } else if node_hop <= BRIGHT_HOPS {
                Role::Neighbour
            } else {
                Role::Context
            },
            dim: node_hop > BRIGHT_HOPS,
            ring: node_hop,
            angle: angle.get(node.as_str()).copied().unwrap_or(0),
            parent: parent.get(node).cloned().flatten(),
            via: via.get(node).cloned().flatten(),
            badges: view.badges(node),
            more: more.get(node.as_str()).copied().unwrap_or(0),
        });
    }
    nodes.sort_by(|a, b| (a.ring, a.angle, &a.id).cmp(&(b.ring, b.angle, &b.id)));

    let edges = view
        .edges
        .iter()
        .filter(|edge| {
            drawn(edge)
                && in_frame.contains(edge.source_node.as_str())
                && in_frame.contains(edge.target_node.as_str())
        })
        .map(|edge| FrameEdge {
            id: edge.id.clone(),
            verb: edge.verb.clone(),
            style: edge_style(&edge.verb).to_owned(),
            source: edge.source_node.clone(),
            target: edge.target_node.clone(),
            author: edge.author.clone(),
            dim: hop
                .get(&edge.source_node)
                .copied()
                .unwrap_or(0)
                .max(hop.get(&edge.target_node).copied().unwrap_or(0))
                > BRIGHT_HOPS,
        })
        .collect();

    let mut ignored_supersedes = view.invalid_supersedes.clone();
    ignored_supersedes.sort();
    Ok(Frame {
        viewer: viewer.to_owned(),
        claims_untrusted: query.since.is_some() || query.until.is_some(),
        query,
        focus,
        nodes,
        edges,
        cuts,
        skipped_unknown_verbs: view.unknown_verbs,
        ignored_supersedes,
    })
}

/// Whether a label character must be replaced before printing: C0 and C1
/// controls, the line and paragraph separators, and bidi embedding,
/// override and isolate controls.
pub const fn is_unsafe_label_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{0}'..='\u{1F}'
            | '\u{7F}'..='\u{9F}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
    )
}

/// Make a label safe to print: unsafe characters become U+FFFD.
pub fn sanitise(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if is_unsafe_label_char(ch) {
                '\u{FFFD}'
            } else {
                ch
            }
        })
        .collect()
}

/// The list/tree lines of slice 1 over labels as they are.
pub fn tree_lines(frame: &Frame) -> Vec<String> {
    tree_lines_with(frame, |label| label.to_owned())
}

/// The floor (slice 1 §6 with slice 4's sanitising): what every renderer
/// must be able to produce, and what a caller with no terminal prints.
pub fn floor_lines(frame: &Frame) -> Vec<String> {
    tree_lines_with(frame, sanitise)
}

/// The floor as no-TTY output: each line and a newline, no escape bytes.
pub fn no_tty_output(frame: &Frame) -> String {
    let mut out = String::new();
    for line in floor_lines(frame) {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn tree_lines_with(frame: &Frame, clean: impl Fn(&str) -> String) -> Vec<String> {
    let by_id: HashMap<&str, &FrameNode> = frame
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let mut kids: HashMap<&str, Vec<&FrameNode>> = HashMap::new();
    for node in &frame.nodes {
        if let Some(parent) = &node.parent {
            kids.entry(parent.as_str()).or_default().push(node);
        }
    }
    for list in kids.values_mut() {
        list.sort_by(|a, b| (a.angle, &a.id).cmp(&(b.angle, &b.id)));
    }
    let describe = |node: &FrameNode| {
        let mut text = format!("{} [{}]", clean(&node.label), node.kind);
        for badge in &node.badges {
            text.push_str(" (");
            text.push_str(badge);
            text.push(')');
        }
        if node.more > 0 {
            text.push_str(" (+");
            text.push_str(&node.more.to_string());
            text.push_str(" more)");
        }
        text
    };

    let mut lines = Vec::new();
    let mut stack: Vec<(&FrameNode, usize)> = by_id
        .get(frame.focus.as_str())
        .map(|focus| vec![(*focus, 0)])
        .unwrap_or_default();
    while let Some((node, depth)) = stack.pop() {
        match &node.via {
            None => lines.push(describe(node)),
            Some(via) => {
                let arrow = match via.direction {
                    Direction::In => "<-",
                    Direction::Out => "->",
                };
                lines.push(format!(
                    "{}{arrow} {}: {}",
                    "  ".repeat(depth),
                    via.verb,
                    describe(node)
                ));
            }
        }
        for child in kids.get(node.id.as_str()).into_iter().flatten().rev() {
            stack.push((child, depth + 1));
        }
    }

    let tree_links: BTreeSet<&str> = frame
        .nodes
        .iter()
        .filter_map(|node| node.via.as_ref().map(|via| via.link.as_str()))
        .collect();
    let extra: Vec<&FrameEdge> = frame
        .edges
        .iter()
        .filter(|edge| !tree_links.contains(edge.id.as_str()))
        .collect();
    if !extra.is_empty() {
        lines.push("also linked:".to_owned());
        for edge in extra {
            let label = |id: &str| {
                by_id
                    .get(id)
                    .map_or_else(String::new, |node| clean(&node.label))
            };
            lines.push(format!(
                "  {} -{}-> {}",
                label(&edge.source),
                edge.verb,
                label(&edge.target)
            ));
        }
    }
    if frame.cuts.budget {
        lines.push("(node budget reached)".to_owned());
    }
    lines
}

/// The five intents of the interaction contract (record §5).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Intent {
    /// Show a node's card and highlight its edges.
    Identify,
    /// Show a link's card and highlight its endpoints.
    IdentifyLink,
    /// Navigate to the object a node shows.
    Open,
    /// Navigate to a link object.
    InspectLink,
    /// Rebuild the frame around a node.
    Focus,
}

impl Intent {
    /// Parse the record's intent name.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "identify" => Some(Self::Identify),
            "identify-link" => Some(Self::IdentifyLink),
            "open" => Some(Self::Open),
            "inspect-link" => Some(Self::InspectLink),
            "focus" => Some(Self::Focus),
            _ => None,
        }
    }
}

/// What a node card shows.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct NodeCard {
    /// Label.
    pub label: String,
    /// Kind.
    pub kind: String,
    /// Author.
    pub author: String,
    /// Claimed time.
    pub created_claim: String,
    /// Always true: a claimed time is a claim.
    pub claim_untrusted: bool,
    /// Badges.
    pub badges: Vec<String>,
    /// Body, or title, or nothing.
    pub preview: String,
}

/// What a link card shows.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct LinkCard {
    /// Verb.
    pub verb: String,
    /// Author.
    pub author: String,
    /// Source node.
    pub source: String,
    /// Target node.
    pub target: String,
}

/// Edges and nodes a renderer highlights.
#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct Highlight {
    /// Edge ids, sorted.
    pub edges: Vec<String>,
    /// Node ids, sorted.
    pub nodes: Vec<String>,
}

/// Which URI form an open navigates to.
#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum UriShape {
    /// The chain head form, so the page follows later edits.
    Head,
    /// The exact object.
    Obj,
}

/// The answer to an intent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Answer {
    /// A node card.
    Identify {
        /// The card.
        show: NodeCard,
        /// What to highlight.
        highlight: Highlight,
    },
    /// A link card.
    IdentifyLink {
        /// The card.
        show: LinkCard,
        /// What to highlight.
        highlight: Highlight,
    },
    /// Navigate away; the frame stays.
    Navigate {
        /// The object (or chain root, for the head form).
        object: String,
        /// The URI form.
        uri_shape: UriShape,
    },
    /// A new frame around the target.
    Refocus(Box<Frame>),
}

impl Answer {
    /// Only a focus changes the frame.
    pub const fn frame_changes(&self) -> bool {
        matches!(self, Self::Refocus(_))
    }
}

/// Answer an intent on a frame (record §5).
pub fn respond(
    graph: &Graph,
    frame: &Frame,
    intent: Intent,
    target: &str,
) -> Result<Answer, FrameError> {
    match intent {
        Intent::Identify => {
            let node = frame.node(target).ok_or(FrameError::TargetNotInFrame)?;
            let preview = graph
                .object(&node.shows)
                .and_then(|shown| shown.body.clone().or_else(|| shown.title.clone()))
                .unwrap_or_default();
            let mut edges: Vec<String> = frame
                .edges
                .iter()
                .filter(|edge| edge.source == target || edge.target == target)
                .map(|edge| edge.id.clone())
                .collect();
            edges.sort();
            let nodes: BTreeSet<String> = frame
                .edges
                .iter()
                .filter_map(|edge| {
                    if edge.target == target {
                        Some(edge.source.clone())
                    } else if edge.source == target {
                        Some(edge.target.clone())
                    } else {
                        None
                    }
                })
                .collect();
            Ok(Answer::Identify {
                show: NodeCard {
                    label: node.label.clone(),
                    kind: node.kind.clone(),
                    author: node.author.clone(),
                    created_claim: node.created_claim.clone(),
                    claim_untrusted: true,
                    badges: node.badges.clone(),
                    preview,
                },
                highlight: Highlight {
                    edges,
                    nodes: nodes.into_iter().collect(),
                },
            })
        }
        Intent::IdentifyLink => {
            let edge = frame.edge(target).ok_or(FrameError::TargetNotInFrame)?;
            let nodes: BTreeSet<String> = [edge.source.clone(), edge.target.clone()].into();
            Ok(Answer::IdentifyLink {
                show: LinkCard {
                    verb: edge.verb.clone(),
                    author: edge.author.clone(),
                    source: edge.source.clone(),
                    target: edge.target.clone(),
                },
                highlight: Highlight {
                    edges: vec![edge.id.clone()],
                    nodes: nodes.into_iter().collect(),
                },
            })
        }
        Intent::Open => {
            let node = frame.node(target).ok_or(FrameError::TargetNotInFrame)?;
            let edited = node.badges.iter().any(|badge| badge == "edited");
            Ok(Answer::Navigate {
                object: if edited {
                    node.id.clone()
                } else {
                    node.shows.clone()
                },
                uri_shape: if edited {
                    UriShape::Head
                } else {
                    UriShape::Obj
                },
            })
        }
        Intent::InspectLink => {
            frame.edge(target).ok_or(FrameError::TargetNotInFrame)?;
            Ok(Answer::Navigate {
                object: target.to_owned(),
                uri_shape: UriShape::Obj,
            })
        }
        Intent::Focus => {
            frame.node(target).ok_or(FrameError::TargetNotInFrame)?;
            let refocused = build_frame(graph, &frame.viewer, &frame.query.refocused(target))?;
            Ok(Answer::Refocus(Box::new(refocused)))
        }
    }
}

/// Checks every frame must pass, whatever the query (record §3 to §6).
pub fn invariants(graph: &Graph, frame: &Frame) -> Vec<String> {
    let mut problems = Vec::new();
    let ids: BTreeSet<&str> = frame.nodes.iter().map(|node| node.id.as_str()).collect();
    if ids.len() != frame.nodes.len() {
        problems.push("duplicate node".to_owned());
    }
    if frame.nodes.len() > frame.query.budget {
        problems.push("budget exceeded".to_owned());
    }
    let focus: Vec<&FrameNode> = frame
        .nodes
        .iter()
        .filter(|node| node.role == Role::Focus)
        .collect();
    if !matches!(focus.as_slice(), [only] if only.id == frame.focus && only.angle == 0) {
        problems.push("focus not unique at the centre".to_owned());
    }
    let mut angles: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for node in &frame.nodes {
        if !graph.readable(&frame.viewer, &node.shows) {
            problems.push(format!("unreadable node {}", node.id));
        }
        if node.hop > frame.query.radius {
            problems.push(format!("node past radius {}", node.id));
        }
        if !angles.entry(node.ring).or_default().insert(node.angle) {
            problems.push(format!("angle collision on ring {}", node.ring));
        }
    }
    for edge in &frame.edges {
        if !ids.contains(edge.source.as_str()) || !ids.contains(edge.target.as_str()) {
            problems.push(format!("dangling edge {}", edge.id));
        }
        let link_id = edge.id.split('/').next().unwrap_or(&edge.id);
        let verb = graph.object(link_id).map_or("", |link| link.verb.as_str());
        if !frame.query.verbs.iter().any(|drawn| drawn == verb) {
            problems.push(format!("filtered verb drawn {}", edge.id));
        }
        if !graph.readable(&frame.viewer, link_id) {
            problems.push(format!("unreadable edge {}", edge.id));
        }
    }
    problems
}
