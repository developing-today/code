//! Board view forest projection core (slice 1, #13096; design
//! `doc/2026-11-24T06-00-00Z_design_id13096_board_view_builder.md`
//! §5 slice 1).
//!
//! Pure projection over append-list reads: given a board object, its
//! `topics` append-list and each topic's `comments` append-list are
//! accepted entries only. Pending submissions are structurally absent:
//! the read type [`AcceptedEntry`] has no pending state, so "pending
//! never appears" holds by construction, not by filtering.
//!
//! Tree shape comes from `parent_ref`, sibling order from the accept
//! sequence (#9127 server order); sequences are stable server
//! identities. Tombstone filtering is applied after forest assembly so
//! visible descendants of a hidden comment are promoted as flagged roots
//! without changing their stable sequences. Freshness tokens (slice 3)
//! are issued by [`project_board_with_tokens`]: one for the whole view
//! and one per rendered topic subtree, over the frontier the filtered
//! projection actually saw, so a folded subtree re-checks through the
//! §6.3 nothing-new path ([`check_board_token`]) instead of refetching.
//! Paging budgets / cursor continuation (slice 4) remain out of scope.

use std::collections::{HashMap, HashSet};

use ed25519_dalek::{SigningKey, VerifyingKey};

use super::social::{SocialObject, SocialObjectKind};
use super::term::ObjectRef;
use crate::canonical_cbor::CborError;
use crate::freshness::{
    FreshnessToken, FreshnessVerdict, Frontier, InputFrontier, InputId, ViewId, check_freshness,
};

/// One server-accepted append-list entry: its accept sequence plus
/// the object. There is no pending variant: a pending submission can
/// never be named here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedEntry {
    /// Accept sequence: the stable identity and sibling order key.
    pub seq: u64,
    /// The accepted object.
    pub object: SocialObject,
}

/// One rendered comment with its nested replies in append-seq order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentNode {
    /// Comments-list accept sequence (stable identity).
    pub seq: u64,
    /// The comment object.
    pub comment: SocialObject,
    /// Nested replies, append-seq order.
    pub children: Vec<Self>,
    /// True when `parent_ref` was unresolvable (absent, self, another
    /// topic, or part of a parent cycle): attached at the topic root
    /// so it is never silently dropped nor grafted wrongly (§2.4).
    pub orphaned: bool,
    /// The subtree's freshness token, present only when the subtree
    /// is folded ([`fold_comment_subtree`]): a folded node renders as
    /// its token alone, and expanding it is the §6.3 check against
    /// that token, not a refetch (design §2.2).
    pub token: Option<FreshnessToken>,
}

/// One rendered topic with its comment forest roots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicNode {
    /// Topics-list accept sequence (stable identity).
    pub seq: u64,
    /// The topic object.
    pub topic: SocialObject,
    /// Comment forest roots, append-seq order.
    pub children: Vec<CommentNode>,
    /// Freshness token for this topic's subtree (slice 3): issued
    /// over the topic's comments-list mark by
    /// [`project_board_with_tokens`]; `None` in the token-less
    /// projections of slices 1–2.
    pub token: Option<FreshnessToken>,
}

/// The projected thread view of one board (slices 1–3: topics,
/// forests, tokens; no cursor — slice 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardThreadView {
    /// The board object projected.
    pub board: ObjectRef,
    /// One node per in-page topic, topics-list seq order.
    pub topics: Vec<TopicNode>,
    /// Freshness token for the whole rendered view (slice 3): issued
    /// over the topics-list mark plus every rendered topic's
    /// comments-list mark; `None` in the token-less projections of
    /// slices 1–2.
    pub token: Option<FreshnessToken>,
}

/// Project the board thread view without applying any tombstones.
#[must_use]
pub fn project_board(
    board: &ObjectRef,
    topics: &[AcceptedEntry],
    comments_by_topic: &HashMap<ObjectRef, Vec<AcceptedEntry>>,
) -> BoardThreadView {
    project_board_with_tombstones(board, topics, comments_by_topic, &HashSet::new())
}

/// Project the board thread view while hiding tombstoned topic/comment IDs.
///
/// `topics` arrives already paged, so only in-page topics incur comment
/// reads; the caller reads each topic's comments (accepted only) and
/// hands them over by topic id. Entries of the wrong kind are skipped;
/// duplicate listings keep the first. A hidden comment's visible children
/// are promoted to the nearest visible ancestor and flagged orphaned, so
/// hiding one object does not silently hide unrelated descendants. All
/// promoted entries retain their original accept sequence.
#[must_use]
pub fn project_board_with_tombstones(
    board: &ObjectRef,
    topics: &[AcceptedEntry],
    comments_by_topic: &HashMap<ObjectRef, Vec<AcceptedEntry>>,
    tombstones: &HashSet<ObjectRef>,
) -> BoardThreadView {
    let mut topic_nodes: Vec<TopicNode> = topics
        .iter()
        .filter(|entry| {
            entry.object.kind == SocialObjectKind::Topic
                && !tombstones.contains(&entry.object.object_id)
        })
        .map(|entry| {
            let empty = Vec::new();
            let comments = comments_by_topic
                .get(&entry.object.object_id)
                .unwrap_or(&empty);
            TopicNode {
                seq: entry.seq,
                topic: entry.object.clone(),
                children: assemble_topic(&entry.object.object_id, comments, tombstones),
                token: None,
            }
        })
        .collect();
    topic_nodes.sort_by_key(|node| node.seq);
    BoardThreadView {
        board: *board,
        topics: topic_nodes,
        token: None,
    }
}

/// Assemble one topic's comment forest: index by object id, attach
/// each comment under its `parent_ref` (the topic id is a root), sort
/// siblings by accept seq. Unresolvable parents — absent, self,
/// cross-topic, or cyclic — attach at the root flagged `orphaned`.
fn assemble_topic(
    topic_id: &ObjectRef,
    entries: &[AcceptedEntry],
    tombstones: &HashSet<ObjectRef>,
) -> Vec<CommentNode> {
    let mut seq_of: HashMap<ObjectRef, u64> = HashMap::new();
    let mut obj_of: HashMap<ObjectRef, &SocialObject> = HashMap::new();
    for entry in entries {
        if entry.object.kind != SocialObjectKind::Comment
            || tombstones.contains(&entry.object.object_id)
        {
            continue;
        }
        if obj_of.contains_key(&entry.object.object_id) {
            continue;
        }
        seq_of.insert(entry.object.object_id, entry.seq);
        obj_of.insert(entry.object.object_id, &entry.object);
    }

    // Child adjacency for resolvable same-topic parents only; every
    // other shape stays a root (flagged unless it names the topic).
    let mut kids: HashMap<ObjectRef, Vec<ObjectRef>> = HashMap::new();
    let mut roots: Vec<(ObjectRef, bool)> = Vec::new();
    for (id, object) in &obj_of {
        match object.parent_ref {
            None => roots.push((*id, false)),
            Some(parent) if parent == *topic_id => roots.push((*id, false)),
            Some(parent) if parent == *id => roots.push((*id, true)),
            Some(parent) if obj_of.contains_key(&parent) => {
                kids.entry(parent).or_default().push(*id);
            }
            Some(_) => roots.push((*id, true)),
        }
    }
    for list in kids.values_mut() {
        list.sort_by_key(|id| seq_of[id]);
    }
    roots.sort_by_key(|(id, _)| seq_of[id]);

    // Iterative depth-first build with a per-path set: a re-entrant
    // child (parent cycle) is left unplaced here and surfaces below
    // as a flagged root instead of recursing forever.
    let mut placed: HashSet<ObjectRef> = HashSet::new();
    let mut forest: Vec<CommentNode> = Vec::new();
    for (root_id, orphaned) in &roots {
        if placed.contains(root_id) {
            continue;
        }
        forest.push(build_subtree(
            *root_id,
            *orphaned,
            &obj_of,
            &seq_of,
            &kids,
            &mut placed,
            &mut HashSet::new(),
        ));
    }
    // Cycle members (and any other leftovers) are never silently
    // dropped: they surface at the root, flagged. Slice 4 renders
    // true back-references; until then the flag keeps the loss
    // visible.
    let mut leftovers: Vec<ObjectRef> = obj_of
        .keys()
        .filter(|id| !placed.contains(id))
        .copied()
        .collect();
    leftovers.sort_by_key(|id| seq_of[id]);
    for id in leftovers {
        if placed.contains(&id) {
            continue;
        }
        forest.push(build_subtree(
            id,
            true,
            &obj_of,
            &seq_of,
            &kids,
            &mut placed,
            &mut HashSet::new(),
        ));
    }
    forest.sort_by_key(|node| node.seq);
    forest
}

/// Build one subtree iteratively: explicit stack, so adversarial
/// depth cannot overflow the call stack. A child already on the
/// current path closes a parent cycle and is left unplaced (the
/// caller surfaces it as a flagged root).
fn build_subtree(
    root_id: ObjectRef,
    orphaned: bool,
    obj_of: &HashMap<ObjectRef, &SocialObject>,
    seq_of: &HashMap<ObjectRef, u64>,
    kids: &HashMap<ObjectRef, Vec<ObjectRef>>,
    placed: &mut HashSet<ObjectRef>,
    path: &mut HashSet<ObjectRef>,
) -> CommentNode {
    struct Frame {
        id: ObjectRef,
        orphaned: bool,
        children: Vec<CommentNode>,
        next_kid: usize,
    }
    let mut current = Frame {
        id: root_id,
        orphaned,
        children: Vec::new(),
        next_kid: 0,
    };
    let mut ancestors: Vec<Frame> = Vec::new();
    path.insert(root_id);
    loop {
        let ordered_kids: &[ObjectRef] = kids.get(&current.id).map_or(&[], Vec::as_slice);
        if current.next_kid < ordered_kids.len() {
            let kid = ordered_kids[current.next_kid];
            current.next_kid += 1;
            if !(placed.contains(&kid) || path.contains(&kid)) {
                path.insert(kid);
                let descended = Frame {
                    id: kid,
                    orphaned: false,
                    children: Vec::new(),
                    next_kid: 0,
                };
                ancestors.push(std::mem::replace(&mut current, descended));
            }
            continue;
        }
        path.remove(&current.id);
        placed.insert(current.id);
        let node = CommentNode {
            seq: seq_of[&current.id],
            comment: obj_of[&current.id].clone(),
            children: current.children,
            orphaned: current.orphaned,
            token: None,
        };
        match ancestors.pop() {
            Some(mut parent) => {
                parent.children.push(node);
                current = parent;
            }
            None => return node,
        }
    }
}

// ---------------------------------------------------------------------
// Slice 3: subtree freshness tokens (design §2.2, §2.3 step 7, §5).
//
// A token is issued only by the server side (it holds the signing
// key); this projection stays pure — the caller supplies the lists'
// frontier marks and the key, and receives the same forest slices
// 1–2 build, now carrying tokens. Marks are the caller's statement
// of each list's current {head_seq, tombstone_revision}; the token
// covers the *filtered* projection (sequencing 3←2): tombstoned seqs
// stay inside head_seq, so a later tombstone advances the revision
// and flips a nothing-new check to delta (design §2.3 step 4).

/// One append list's frontier mark: the accepted head sequence and
/// the revision of the tombstone set filtering it (design §2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListMark {
    /// Accepted head sequence (#9127 §4).
    pub head_seq: u64,
    /// Tombstone-set revision (#9130).
    pub tombstone_revision: u64,
}

impl ListMark {
    fn frontier(self) -> InputFrontier {
        InputFrontier::list(self.head_seq, self.tombstone_revision)
    }
}

/// The frontier marks of every list a board projection reads: the
/// board's topics list plus, per rendered topic, its comments list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardListMarks {
    /// The board's topics-list mark.
    pub topics: ListMark,
    /// Comments-list marks by topic id (only rendered topics need
    /// one; a rendered topic without a mark is a caller error and
    /// fails token issuance rather than minting a partial token).
    pub comments_by_topic: HashMap<ObjectRef, ListMark>,
}

/// Why token issuance failed: a rendered topic had no comments-list
/// mark (a partial token is never minted), or the token encoding
/// failed (unreachable for constructible values).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardTokenError {
    /// A rendered topic missing from the caller's marks.
    MissingCommentsMark {
        /// The topic whose comments-list mark is missing.
        topic: ObjectRef,
    },
    /// The underlying token encoding error.
    Token(CborError),
}

impl From<CborError> for BoardTokenError {
    fn from(e: CborError) -> Self {
        Self::Token(e)
    }
}

impl std::fmt::Display for BoardTokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingCommentsMark { topic } => {
                write!(f, "board view: rendered topic {} has no comments-list mark", ref_hex(topic))
            }
            Self::Token(e) => write!(f, "board view: token issuance failed: {e}"),
        }
    }
}

impl std::error::Error for BoardTokenError {}

/// The projection name + version every board-thread view id and
/// input name is derived under; bump the version when the rendered
/// shape changes incompatibly.
const BOARD_VIEW_DEFINITION: &[u8] = b"id/board-thread/v1";

/// Lowercase hex of a ref's digest: the stable name component for
/// per-topic inputs and view definitions.
fn ref_hex(r: &ObjectRef) -> String {
    let digest = match r {
        ObjectRef::Content(id) => id.digest(),
        ObjectRef::Envelope(id) => id.content_id().digest(),
    };
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The view id of the whole board view: hash(board, projection,
/// policy revision) per record §6.1, so a policy-revision change
/// mints a new view id and old tokens fail view verification.
#[must_use]
pub fn board_view_id(board: &ObjectRef, policy_revision: u64) -> ViewId {
    let mut definition = BOARD_VIEW_DEFINITION.to_vec();
    definition.extend_from_slice(b":board:");
    definition.extend_from_slice(ref_hex(board).as_bytes());
    definition.extend_from_slice(b":policy:");
    definition.extend_from_slice(policy_revision.to_string().as_bytes());
    ViewId::of_definition(&definition)
}

/// The view id of one topic's subtree within a board view.
#[must_use]
pub fn topic_view_id(board: &ObjectRef, topic: &ObjectRef, policy_revision: u64) -> ViewId {
    let mut definition = BOARD_VIEW_DEFINITION.to_vec();
    definition.extend_from_slice(b":board:");
    definition.extend_from_slice(ref_hex(board).as_bytes());
    definition.extend_from_slice(b":topic:");
    definition.extend_from_slice(ref_hex(topic).as_bytes());
    definition.extend_from_slice(b":policy:");
    definition.extend_from_slice(policy_revision.to_string().as_bytes());
    ViewId::of_definition(&definition)
}

/// The view id of one comment subtree within a topic (folded
/// subtrees carry tokens under this id).
#[must_use]
pub fn comment_view_id(
    board: &ObjectRef,
    topic: &ObjectRef,
    comment: &ObjectRef,
    policy_revision: u64,
) -> ViewId {
    let mut definition = BOARD_VIEW_DEFINITION.to_vec();
    definition.extend_from_slice(b":board:");
    definition.extend_from_slice(ref_hex(board).as_bytes());
    definition.extend_from_slice(b":topic:");
    definition.extend_from_slice(ref_hex(topic).as_bytes());
    definition.extend_from_slice(b":comment:");
    definition.extend_from_slice(ref_hex(comment).as_bytes());
    definition.extend_from_slice(b":policy:");
    definition.extend_from_slice(policy_revision.to_string().as_bytes());
    ViewId::of_definition(&definition)
}

/// Frontier input name of the board's topics list.
const TOPICS_INPUT: &str = "topics";

/// Frontier input name of one topic's comments list.
fn comments_input(topic: &ObjectRef) -> InputId {
    InputId::new(format!("comments:{}", ref_hex(topic)))
}

/// The frontier the whole-view token speaks for: the topics mark
/// plus every rendered topic's comments mark (design §2.2).
fn view_frontier(view: &BoardThreadView, marks: &BoardListMarks) -> Result<Frontier, BoardTokenError> {
    let mut frontier = Frontier::new();
    frontier.insert(InputId::new(TOPICS_INPUT), marks.topics.frontier());
    for topic in &view.topics {
        let mark = marks
            .comments_by_topic
            .get(&topic.topic.object_id)
            .ok_or(BoardTokenError::MissingCommentsMark {
                topic: topic.topic.object_id,
            })?;
        frontier.insert(comments_input(&topic.topic.object_id), mark.frontier());
    }
    Ok(frontier)
}

/// Project the board thread view and issue its freshness tokens:
/// one for the whole view and one per rendered topic subtree, all
/// signed by `signing_key` at `issued_at` (design §2.3 step 7).
///
/// The forest is exactly [`project_board_with_tombstones`]'s; tokens
/// are attached after assembly, so they cover the filtered
/// projection. A rendered topic missing from `marks` fails the whole
/// issuance — a view is never issued with a silently partial token.
///
/// # Errors
///
/// Returns the token encoding error (unreachable for constructible
/// values, propagated never panicked), or a malformed error when a
/// rendered topic has no comments-list mark.
pub fn project_board_with_tokens(
    board: &ObjectRef,
    topics: &[AcceptedEntry],
    comments_by_topic: &HashMap<ObjectRef, Vec<AcceptedEntry>>,
    tombstones: &HashSet<ObjectRef>,
    marks: &BoardListMarks,
    policy_revision: u64,
    issued_at: u64,
    signing_key: &SigningKey,
) -> Result<BoardThreadView, BoardTokenError> {
    let mut view = project_board_with_tombstones(board, topics, comments_by_topic, tombstones);
    for topic in &mut view.topics {
        let mark = marks
            .comments_by_topic
            .get(&topic.topic.object_id)
            .ok_or(BoardTokenError::MissingCommentsMark {
                topic: topic.topic.object_id,
            })?;
        let mut frontier = Frontier::new();
        frontier.insert(comments_input(&topic.topic.object_id), mark.frontier());
        topic.token = Some(FreshnessToken::issue(
            topic_view_id(board, &topic.topic.object_id, policy_revision),
            frontier,
            issued_at,
            signing_key,
        )?);
    }
    let frontier = view_frontier(&view, marks)?;
    view.token = Some(FreshnessToken::issue(
        board_view_id(board, policy_revision),
        frontier,
        issued_at,
        signing_key,
    )?);
    Ok(view)
}

/// Fold one comment subtree: the node renders as its token alone
/// (design §2.2). The token is issued over the topic's current
/// comments-list mark — the same frontier discipline as the topic
/// token — under the comment subtree's own view id, so expanding the
/// fold later is a §6.3 check against exactly what was folded.
///
/// # Errors
///
/// As [`FreshnessToken::issue`].
pub fn fold_comment_subtree(
    node: &CommentNode,
    board: &ObjectRef,
    topic: &ObjectRef,
    mark: ListMark,
    policy_revision: u64,
    issued_at: u64,
    signing_key: &SigningKey,
) -> Result<CommentNode, BoardTokenError> {
    let mut frontier = Frontier::new();
    frontier.insert(comments_input(topic), mark.frontier());
    let token = FreshnessToken::issue(
        comment_view_id(board, topic, &node.comment.object_id, policy_revision),
        frontier,
        issued_at,
        signing_key,
    )?;
    Ok(CommentNode {
        seq: node.seq,
        comment: node.comment.clone(),
        children: Vec::new(),
        orphaned: node.orphaned,
        token: Some(token),
    })
}

/// The §6.3 freshness check for a board token (whole view, topic
/// subtree, or folded comment subtree): rebuilds the current
/// frontier from the caller's marks and runs #13094's
/// [`check_freshness`] under the token's own view id. A forged,
/// foreign, or other-view token is `NoToken`, never an error (§6.5).
#[must_use]
pub fn check_board_token(
    token: Option<&FreshnessToken>,
    view_id: &ViewId,
    server: &VerifyingKey,
    current: &Frontier,
    oldest_reachable: &Frontier,
) -> FreshnessVerdict {
    check_freshness(token, view_id, server, current, oldest_reachable)
}

/// The current frontier of a single comments list, for checking a
/// topic or folded-subtree token with [`check_board_token`].
#[must_use]
pub fn comments_frontier(topic: &ObjectRef, mark: ListMark) -> Frontier {
    let mut frontier = Frontier::new();
    frontier.insert(comments_input(topic), mark.frontier());
    frontier
}

/// The current frontier of a whole board view, for checking the
/// view token with [`check_board_token`]. Mirrors the issuance
/// frontier; a rendered topic missing from `marks` is skipped here
/// (the check then answers `Resync` on the input-set mismatch,
/// which is the honest verdict for a changed view shape).
#[must_use]
pub fn board_frontier(view_topics: &[ObjectRef], marks: &BoardListMarks) -> Frontier {
    let mut frontier = Frontier::new();
    frontier.insert(InputId::new(TOPICS_INPUT), marks.topics.frontier());
    for topic in view_topics {
        if let Some(mark) = marks.comments_by_topic.get(topic) {
            frontier.insert(comments_input(topic), mark.frontier());
        }
    }
    frontier
}
