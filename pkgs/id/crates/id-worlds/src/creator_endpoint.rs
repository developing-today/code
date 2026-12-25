//! Public-endpoint serving of the author's dashboard (#16616).
//!
//! Slice 2 of the creator tooling & insight v4 breakdown (design
//! `doc/2026-11-28T23-46-00Z_design_id6311_creator_ecosystem_v4_outline.md`,
//! section 6 item 2; parent #6311, Phase 14 plan #6312). Slice 1
//! ([`crate::creator_dashboard`], #16615) builds the author's dashboard
//! on the author's own node; this module is the serving decision the
//! public endpoint makes when it presents that same dashboard for the
//! author's hosted worlds.
//!
//! # The same view, not a second view
//!
//! The endpoint serves the slice-1 projection itself: every world row
//! in an [`EndpointView`] is the node's [`WorldDashboard`] row,
//! unchanged, and the view's totals are the sums of the rows it
//! serves. There are no endpoint-only metrics — anything shown here
//! is computable by the author's own node from the same journals,
//! records and review queue, so a peer with no hosted instance sees
//! identical numbers on its own node (design section 3, principles
//! #1240). This module is the transport-free decision layer: an HTTP
//! front end maps [`EndpointError`] to its refusal status and encodes
//! a successful [`EndpointView`] exactly as served here.
//!
//! # Who may be served
//!
//! The dashboard is the author's own insight view, so the endpoint
//! serves it only behind v1 author authentication and a role check:
//!
//! - no caller credentials at all, or credentials that are not a
//!   well-formed author key, are *unauthenticated* and refused;
//! - a caller authenticated as some other author is refused — one
//!   author's dashboard is never served to another;
//! - a caller carrying the author's key under any role other than
//!   [`EndpointRole::Author`] (a moderator session, a visitor
//!   session) is refused: the role check is on the serving session,
//!   not just the key.
//!
//! # Per-world opt-out
//!
//! The author may opt any of their worlds out of public-endpoint
//! display ([`OptOutList`], recorded on the author's node). An
//! opted-out world never appears in a served view: it is excluded
//! from the world list, the view's totals are recomputed over the
//! served worlds only, and a single-world request for it is refused
//! with the same [`EndpointError::WorldNotServed`] as a world the
//! dashboard does not hold, so the endpoint cannot be probed for
//! whether an opted-out world exists.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::creator_dashboard::{AuthorDashboard, DashboardTotals, QueueCounts, WorldDashboard};
use crate::program_bundle::parse_hex;

/// Major version of the endpoint view's JSON shape. A stored view of
/// any other version is rebuilt, never read.
pub const ENDPOINT_SCHEMA_VERSION: u32 = 1;

/// Major version of the opt-out list's JSON shape. A stored list of
/// any other version is rebuilt, never read.
pub const OPT_OUT_SCHEMA_VERSION: u32 = 1;

/// The role a serving session carries under v1 author
/// authentication. Only [`EndpointRole::Author`] may be served the
/// dashboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointRole {
    /// The author, in an author session: the dashboard's owner.
    Author,
    /// A moderator session: may work the review queue, never read
    /// the author's dashboard.
    Moderator,
    /// A visitor session in one of the author's worlds.
    Visitor,
}

/// A caller's v1 authentication, as the endpoint's front end
/// established it: the author key it authenticated (lower-case hex)
/// and the role the session carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallerAuth {
    /// The authenticated author's Ed25519 public key, lower-case hex.
    pub author: String,
    /// The role the serving session carries.
    pub role: EndpointRole,
}

/// Why the endpoint refused to serve.
#[derive(Debug, thiserror::Error)]
pub enum EndpointError {
    /// No caller credentials, or credentials that are not a
    /// well-formed author key.
    #[error("the endpoint caller is not authenticated")]
    Unauthenticated,
    /// The caller authenticated as a different author than the
    /// dashboard's.
    #[error("the endpoint caller is not the dashboard's author")]
    NotAuthor,
    /// The caller carries the author's key under a role that may
    /// not be served the dashboard.
    #[error("a {role:?} session may not be served the author's dashboard")]
    WrongRole {
        /// The role the session carries.
        role: EndpointRole,
    },
    /// The world is not served on this endpoint: the dashboard does
    /// not hold it, or the author opted it out of endpoint display.
    /// The two are deliberately indistinguishable.
    #[error("the world is not served on this endpoint")]
    WorldNotServed,
}

/// The author's per-world opt-out from public-endpoint display,
/// recorded on the author's own node. Worlds not named here are
/// served; worlds named here never appear on the endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptOutList {
    /// [`OPT_OUT_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// The author's Ed25519 public key, lower-case hex.
    pub author: String,
    /// The opted-out world ids, ordered by id.
    pub worlds: Vec<String>,
}

impl OptOutList {
    /// An opt-out list for `author` (lower-case hex public key)
    /// naming no worlds.
    ///
    /// # Errors
    ///
    /// The author key is not 32 bytes of lower-case hex.
    pub fn new(author: &str) -> Result<Self, EndpointError> {
        if parse_hex::<32>(author).is_none() {
            return Err(EndpointError::Unauthenticated);
        }
        Ok(Self {
            schema_version: OPT_OUT_SCHEMA_VERSION,
            author: author.to_owned(),
            worlds: Vec::new(),
        })
    }

    /// Opt `world_id` out of endpoint display.
    pub fn opt_out(&mut self, world_id: &str) {
        if !self.worlds.iter().any(|w| w == world_id) {
            self.worlds.push(world_id.to_owned());
            self.worlds.sort();
        }
    }

    /// Opt `world_id` back in to endpoint display.
    pub fn opt_in(&mut self, world_id: &str) {
        self.worlds.retain(|w| w != world_id);
    }

    /// Whether `world_id` is opted out of endpoint display.
    #[must_use]
    pub fn is_opted_out(&self, world_id: &str) -> bool {
        self.worlds.iter().any(|w| w == world_id)
    }

    /// The opt-out list as JSON, for the node that keeps it.
    ///
    /// # Errors
    ///
    /// The list cannot be encoded.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    /// A stored opt-out list, if it is this schema version and well
    /// formed.
    #[must_use]
    pub fn from_json(json: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let version = value.get("schema_version")?.as_u64()?;
        if version != u64::from(OPT_OUT_SCHEMA_VERSION) {
            return None;
        }
        serde_json::from_value(value).ok()
    }
}

/// The dashboard as served on the public endpoint: the node's own
/// rows for the worlds the author has not opted out, the node's
/// operator-level queue counts, and totals recomputed over the
/// served worlds. Every number here is a number the author's node
/// computed — the endpoint adds none of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndpointView {
    /// [`ENDPOINT_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// The author's Ed25519 public key, lower-case hex.
    pub author: String,
    /// When the underlying dashboard was built, Unix milliseconds.
    pub built_at_ms: u64,
    /// The served worlds, ordered by id: the node's rows, unchanged.
    pub worlds: Vec<WorldDashboard>,
    /// The operator-level queue counts, as the node computed them.
    pub queue: QueueCounts,
    /// Totals across the served worlds only.
    pub totals: DashboardTotals,
}

impl EndpointView {
    /// The endpoint view as JSON, for the front end to send.
    ///
    /// # Errors
    ///
    /// The view cannot be encoded.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    /// A stored endpoint view, if it is this schema version and well
    /// formed.
    #[must_use]
    pub fn from_json(json: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let version = value.get("schema_version")?.as_u64()?;
        if version != u64::from(ENDPOINT_SCHEMA_VERSION) {
            return None;
        }
        serde_json::from_value(value).ok()
    }

    /// The served row for `world_id`, when the world is served.
    #[must_use]
    pub fn world(&self, world_id: &str) -> Option<&WorldDashboard> {
        self.worlds.iter().find(|w| w.world_id == world_id)
    }
}

/// Check a caller against a dashboard: authenticated, the
/// dashboard's own author, and carrying the author role.
///
/// # Errors
///
/// Any [`EndpointError`] refusal: unauthenticated, another author,
/// or a non-author role.
fn authorize(
    dashboard: &AuthorDashboard,
    caller: Option<&CallerAuth>,
) -> Result<(), EndpointError> {
    let caller = caller.ok_or(EndpointError::Unauthenticated)?;
    if parse_hex::<32>(&caller.author).is_none() {
        return Err(EndpointError::Unauthenticated);
    }
    if caller.role != EndpointRole::Author {
        return Err(EndpointError::WrongRole { role: caller.role });
    }
    if caller.author != dashboard.author {
        return Err(EndpointError::NotAuthor);
    }
    Ok(())
}

/// Serve the author's dashboard on the public endpoint: the node's
/// rows for every world the author has not opted out, with totals
/// recomputed over the served worlds.
///
/// # Errors
///
/// Any [`EndpointError`] refusal from the authentication and role
/// checks. An opted-out world is never a refusal here — it simply
/// never appears.
pub fn serve(
    dashboard: &AuthorDashboard,
    caller: Option<&CallerAuth>,
    opted_out: &OptOutList,
) -> Result<EndpointView, EndpointError> {
    authorize(dashboard, caller)?;
    let worlds: Vec<WorldDashboard> = dashboard
        .worlds
        .iter()
        .filter(|w| !opted_out.is_opted_out(&w.world_id))
        .cloned()
        .collect();
    let mut totals = DashboardTotals {
        worlds: u64::try_from(worlds.len()).unwrap_or(u64::MAX),
        ..DashboardTotals::default()
    };
    for world in &worlds {
        totals.joins_issued = totals.joins_issued.saturating_add(world.joins_issued);
        totals.joins_revoked = totals.joins_revoked.saturating_add(world.joins_revoked);
        totals.program_runs = totals.program_runs.saturating_add(world.program_runs);
        totals.draft_programs = totals.draft_programs.saturating_add(world.draft_programs);
        totals.published_programs = totals
            .published_programs
            .saturating_add(world.published_programs);
    }
    Ok(EndpointView {
        schema_version: ENDPOINT_SCHEMA_VERSION,
        author: dashboard.author.clone(),
        built_at_ms: dashboard.built_at_ms,
        worlds,
        queue: dashboard.queue.clone(),
        totals,
    })
}

/// Serve one world's dashboard row on the public endpoint: the
/// node's row, unchanged.
///
/// # Errors
///
/// Any [`EndpointError`] refusal from the authentication and role
/// checks, or [`EndpointError::WorldNotServed`] when the dashboard
/// does not hold the world or the author opted it out — the two are
/// deliberately indistinguishable.
pub fn serve_world(
    dashboard: &AuthorDashboard,
    caller: Option<&CallerAuth>,
    opted_out: &OptOutList,
    world_id: &str,
) -> Result<WorldDashboard, EndpointError> {
    authorize(dashboard, caller)?;
    if opted_out.is_opted_out(world_id) {
        return Err(EndpointError::WorldNotServed);
    }
    dashboard
        .world(world_id)
        .cloned()
        .ok_or(EndpointError::WorldNotServed)
}

/// The world ids a dashboard would serve under `opted_out`, ordered
/// by id — the endpoint's listing surface, for a front end that
/// routes per world. Purely derived from the dashboard and the
/// opt-out list; names no world the node does not hold.
#[must_use]
pub fn served_world_ids(dashboard: &AuthorDashboard, opted_out: &OptOutList) -> Vec<String> {
    let served: BTreeSet<&str> = dashboard
        .worlds
        .iter()
        .map(|w| w.world_id.as_str())
        .filter(|id| !opted_out.is_opted_out(id))
        .collect();
    served.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::creator_dashboard::DashboardBuilder;
    use crate::program_bundle::{ProgramBundle, ProgramSpec, export};
    use crate::program_publish_state::{ProgramPublishFact, record_fact};
    use crate::world::MAX_JOURNAL_VERSION;
    use crate::world::Records;
    use crate::world_session::encode_hex;

    const NOW: u64 = 1_795_000_000_000;

    fn me() -> SigningKey {
        SigningKey::from_bytes(&[7_u8; 32])
    }

    fn someone_else() -> SigningKey {
        SigningKey::from_bytes(&[9_u8; 32])
    }

    fn my_key() -> String {
        encode_hex(&me().verifying_key().to_bytes())
    }

    fn other_key() -> String {
        encode_hex(&someone_else().verifying_key().to_bytes())
    }

    fn author_caller() -> CallerAuth {
        CallerAuth {
            author: my_key(),
            role: EndpointRole::Author,
        }
    }

    fn bundle(
        by: &SigningKey,
        name: &str,
        version: u64,
        payload: &[u8],
        description: Option<&str>,
        categories: &[&str],
    ) -> ProgramBundle {
        export(
            payload.to_vec(),
            ProgramSpec {
                name,
                version,
                licence: None,
                description,
                categories,
                http_fetch_sources: &[],
                level: None,
            },
            by,
        )
        .unwrap()
    }

    fn header(world_id: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({"entry": "created", "world_id": world_id, "version": MAX_JOURNAL_VERSION})
        )
    }

    fn joined(id: u64, name: &str, at: u64) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "entry": "issued",
                "participant": {"id": id, "display_name": name},
                "digest": "ab".repeat(32),
                "scopes": 1,
                "issued_at": at
            })
        )
    }

    fn revoked(id: u64, at: u64) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "entry": "revoked",
                "participant_id": id,
                "revoked_at": at
            })
        )
    }

    fn install(sequence: u64, module_hash: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "entry": "committed",
                "event": {
                    "sequence": sequence,
                    "participant_id": 0,
                    "kind": {"kind": "program_installed", "data": {"module_hash": module_hash}}
                }
            })
        )
    }

    fn chat(sequence: u64, text: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "entry": "committed",
                "event": {
                    "sequence": sequence,
                    "participant_id": 1,
                    "kind": {"kind": "chat", "data": text}
                }
            })
        )
    }

    /// The hand-computed fixture journals (the named oracle for the
    /// serving tests), the slice-1 fixture discipline:
    ///
    /// - `quiz-hall`: header, three joins, one revoke, two installs,
    ///   one chat. By hand: joins_issued 3, joins_revoked 1,
    ///   program_runs 2, entries 8; records hold one draft and one
    ///   published version of mine (another author's published
    ///   version is excluded by slice 1).
    /// - `chat-den`: header, one join, one install. By hand:
    ///   joins_issued 1, joins_revoked 0, program_runs 1, entries 3;
    ///   no records.
    ///
    /// Both worlds together, by hand: totals worlds 2,
    /// joins_issued 4, joins_revoked 1, program_runs 3,
    /// draft_programs 1, published_programs 1. With `chat-den`
    /// opted out: totals worlds 1, joins_issued 3, joins_revoked 1,
    /// program_runs 2, draft 1, published 1.
    fn fixture_dashboard() -> AuthorDashboard {
        let mut quiz = header("quiz-hall");
        quiz.push_str(&joined(1, "visitor-one", 100));
        quiz.push_str(&joined(2, "visitor-two", 200));
        quiz.push_str(&install(1, "aa".repeat(32).as_str()));
        quiz.push_str(&chat(2, "hello world"));
        quiz.push_str(&joined(3, "visitor-three", 300));
        quiz.push_str(&revoked(2, 400));
        quiz.push_str(&install(3, "bb".repeat(32).as_str()));

        let mut records = Records::new();
        let draft_bundle = bundle(&me(), "mine-draft", 1, b"draft", None, &[]);
        record_fact(
            &mut records,
            &ProgramPublishFact::draft(draft_bundle.identity()),
        )
        .unwrap();
        let live_bundle = bundle(&me(), "mine-live", 1, b"live", Some("live"), &["tools"]);
        record_fact(
            &mut records,
            &ProgramPublishFact::published(live_bundle.identity(), live_bundle.record()).unwrap(),
        )
        .unwrap();
        let their_bundle = bundle(
            &someone_else(),
            "theirs-live",
            1,
            b"theirs",
            Some("theirs"),
            &[],
        );
        record_fact(
            &mut records,
            &ProgramPublishFact::published(their_bundle.identity(), their_bundle.record()).unwrap(),
        )
        .unwrap();

        let mut den = header("chat-den");
        den.push_str(&joined(1, "den-visitor", 100));
        den.push_str(&install(1, "cc".repeat(32).as_str()));

        let mut builder = DashboardBuilder::new(&my_key(), NOW).unwrap();
        builder
            .add_world("quiz-hall", quiz.as_bytes(), &records)
            .unwrap();
        builder
            .add_world("chat-den", den.as_bytes(), &Records::new())
            .unwrap();
        builder.finish(None)
    }

    fn no_opt_outs() -> OptOutList {
        OptOutList::new(&my_key()).unwrap()
    }

    #[test]
    fn endpoint_view_matches_the_node_view_for_the_same_fixture() {
        // Acceptance: endpoint view matches node view for the same
        // journal fixture — with nothing opted out, the served rows
        // are the node's rows and the totals are the node's totals.
        let dashboard = fixture_dashboard();
        let view = serve(&dashboard, Some(&author_caller()), &no_opt_outs()).unwrap();
        assert_eq!(view.worlds, dashboard.worlds);
        assert_eq!(view.totals, dashboard.totals);
        assert_eq!(view.queue, dashboard.queue);
        assert_eq!(view.author, dashboard.author);
        assert_eq!(view.built_at_ms, dashboard.built_at_ms);
    }

    #[test]
    fn served_counts_match_the_hand_computed_oracle() {
        // Oracle: the fixture doc comment, counted by hand — the
        // endpoint shows exactly the node's numbers, no others.
        let dashboard = fixture_dashboard();
        let view = serve(&dashboard, Some(&author_caller()), &no_opt_outs()).unwrap();
        let quiz = view.world("quiz-hall").unwrap();
        assert_eq!(quiz.joins_issued, 3);
        assert_eq!(quiz.joins_revoked, 1);
        assert_eq!(quiz.program_runs, 2);
        assert_eq!(quiz.draft_programs, 1);
        assert_eq!(quiz.published_programs, 1);
        let den = view.world("chat-den").unwrap();
        assert_eq!(den.joins_issued, 1);
        assert_eq!(den.program_runs, 1);
        assert_eq!(view.totals.worlds, 2);
        assert_eq!(view.totals.joins_issued, 4);
        assert_eq!(view.totals.joins_revoked, 1);
        assert_eq!(view.totals.program_runs, 3);
        assert_eq!(view.totals.draft_programs, 1);
        assert_eq!(view.totals.published_programs, 1);
    }

    #[test]
    fn unauthenticated_access_is_refused() {
        // Acceptance: unauthenticated access is refused — no caller
        // at all, and a caller whose key is not a well-formed author
        // key, both refuse as unauthenticated.
        let dashboard = fixture_dashboard();
        let err = serve(&dashboard, None, &no_opt_outs()).unwrap_err();
        assert!(matches!(err, EndpointError::Unauthenticated));
        let malformed = CallerAuth {
            author: "not-a-key".to_owned(),
            role: EndpointRole::Author,
        };
        let err = serve(&dashboard, Some(&malformed), &no_opt_outs()).unwrap_err();
        assert!(matches!(err, EndpointError::Unauthenticated));
    }

    #[test]
    fn non_author_access_is_refused() {
        // Acceptance: non-author access is refused — a caller
        // authenticated as another author never sees this dashboard.
        let dashboard = fixture_dashboard();
        let other = CallerAuth {
            author: other_key(),
            role: EndpointRole::Author,
        };
        let err = serve(&dashboard, Some(&other), &no_opt_outs()).unwrap_err();
        assert!(matches!(err, EndpointError::NotAuthor));
        let err = serve_world(&dashboard, Some(&other), &no_opt_outs(), "quiz-hall").unwrap_err();
        assert!(matches!(err, EndpointError::NotAuthor));
    }

    #[test]
    fn a_non_author_role_is_refused_even_with_the_authors_key() {
        // Acceptance: role checks — the author's key carried by a
        // moderator or visitor session does not pass.
        let dashboard = fixture_dashboard();
        for role in [EndpointRole::Moderator, EndpointRole::Visitor] {
            let caller = CallerAuth {
                author: my_key(),
                role,
            };
            let err = serve(&dashboard, Some(&caller), &no_opt_outs()).unwrap_err();
            assert!(matches!(err, EndpointError::WrongRole { role: r } if r == role));
        }
    }

    #[test]
    fn an_opted_out_world_never_appears() {
        // Acceptance: opt-out worlds never appear — not in the world
        // list, not in the totals, not in the encoded view, and a
        // single-world request refuses it exactly like a world the
        // dashboard does not hold.
        let dashboard = fixture_dashboard();
        let mut opted_out = no_opt_outs();
        opted_out.opt_out("chat-den");
        let view = serve(&dashboard, Some(&author_caller()), &opted_out).unwrap();
        assert_eq!(view.worlds.len(), 1);
        assert!(view.world("chat-den").is_none());
        // Oracle: the fixture doc comment's opted-out totals.
        assert_eq!(view.totals.worlds, 1);
        assert_eq!(view.totals.joins_issued, 3);
        assert_eq!(view.totals.joins_revoked, 1);
        assert_eq!(view.totals.program_runs, 2);
        assert_eq!(view.totals.draft_programs, 1);
        assert_eq!(view.totals.published_programs, 1);
        let json = view.to_json().unwrap();
        assert!(!json.contains("chat-den"), "opted-out world leaked: {json}");
        assert_eq!(served_world_ids(&dashboard, &opted_out), ["quiz-hall"]);
        let err =
            serve_world(&dashboard, Some(&author_caller()), &opted_out, "chat-den").unwrap_err();
        assert!(matches!(err, EndpointError::WorldNotServed));
        let err = serve_world(
            &dashboard,
            Some(&author_caller()),
            &opted_out,
            "no-such-world",
        )
        .unwrap_err();
        assert!(matches!(err, EndpointError::WorldNotServed));
    }

    #[test]
    fn serve_world_returns_the_nodes_row_unchanged() {
        // No endpoint-only metrics, per world: the served row is the
        // node's row, field for field.
        let dashboard = fixture_dashboard();
        let row = serve_world(
            &dashboard,
            Some(&author_caller()),
            &no_opt_outs(),
            "quiz-hall",
        )
        .unwrap();
        assert_eq!(&row, dashboard.world("quiz-hall").unwrap());
    }

    #[test]
    fn opt_out_list_and_view_round_trip_and_refuse_other_schemas() {
        let mut opted_out = no_opt_outs();
        opted_out.opt_out("chat-den");
        opted_out.opt_out("chat-den");
        opted_out.opt_out("quiz-hall");
        opted_out.opt_in("quiz-hall");
        assert!(opted_out.is_opted_out("chat-den"));
        assert!(!opted_out.is_opted_out("quiz-hall"));
        let stored = OptOutList::from_json(&opted_out.to_json().unwrap()).unwrap();
        assert_eq!(stored, opted_out);
        let mut value: serde_json::Value =
            serde_json::from_str(&opted_out.to_json().unwrap()).unwrap();
        value["schema_version"] = serde_json::json!(999);
        assert!(OptOutList::from_json(&value.to_string()).is_none());

        let dashboard = fixture_dashboard();
        let view = serve(&dashboard, Some(&author_caller()), &no_opt_outs()).unwrap();
        let stored = EndpointView::from_json(&view.to_json().unwrap()).unwrap();
        assert_eq!(stored, view);
        let mut value: serde_json::Value = serde_json::from_str(&view.to_json().unwrap()).unwrap();
        value["schema_version"] = serde_json::json!(999);
        assert!(EndpointView::from_json(&value.to_string()).is_none());
    }

    mod prop_tests {
        use std::collections::BTreeSet;

        use proptest::prelude::*;

        use super::*;
        use crate::creator_dashboard::DASHBOARD_SCHEMA_VERSION;

        fn world_id_strategy() -> impl Strategy<Value = String> {
            "[a-z][a-z0-9-]{0,11}"
        }

        fn key_hex_strategy() -> impl Strategy<Value = String> {
            any::<[u8; 32]>().prop_map(|bytes| encode_hex(&bytes))
        }

        fn make_world(
            world_id: String,
            joins_issued: u64,
            joins_revoked: u64,
            program_runs: u64,
            draft_programs: u64,
            published_programs: u64,
        ) -> WorldDashboard {
            WorldDashboard {
                world_id,
                journal_bytes: 0,
                journal_entries: 1,
                journal_version: MAX_JOURNAL_VERSION,
                torn_tail: false,
                joins_issued,
                joins_revoked,
                program_runs,
                active_module: None,
                draft_programs,
                published_programs,
                queue_open: 0,
                queue_closed: 0,
                last_activity_ms: None,
            }
        }

        fn make_dashboard(
            author: String,
            built_at_ms: u64,
            worlds: Vec<WorldDashboard>,
        ) -> AuthorDashboard {
            AuthorDashboard {
                schema_version: DASHBOARD_SCHEMA_VERSION,
                author,
                built_at_ms,
                worlds,
                queue: QueueCounts::default(),
                totals: DashboardTotals::default(),
            }
        }

        proptest! {
            #[test]
            fn prop_opt_out_list_sorted_unique_idempotent_and_roundtrips(
                author in key_hex_strategy(),
                ids in proptest::collection::vec(world_id_strategy(), 0..12),
                remove_ids in proptest::collection::vec(world_id_strategy(), 0..6),
            ) {
                let mut list = OptOutList::new(&author).unwrap();
                let mut expected = BTreeSet::new();
                for id in &ids {
                    list.opt_out(id);
                    list.opt_out(id);
                    expected.insert(id.clone());
                }
                let expected_vec: Vec<String> = expected.iter().cloned().collect();
                prop_assert_eq!(&list.worlds, &expected_vec);
                for id in &expected {
                    prop_assert!(list.is_opted_out(id));
                }

                let json = list.to_json().unwrap();
                prop_assert_eq!(OptOutList::from_json(&json), Some(list.clone()));

                for id in &remove_ids {
                    list.opt_in(id);
                    expected.remove(id);
                }
                let after_vec: Vec<String> = expected.into_iter().collect();
                prop_assert_eq!(&list.worlds, &after_vec);
                for id in &remove_ids {
                    prop_assert!(!list.is_opted_out(id));
                }
            }

            #[test]
            fn prop_opt_out_new_rejects_malformed_author(bad in "[^0-9a-f]{1,32}|[0-9a-f]{0,63}|[0-9a-f]{65,80}") {
                let err = OptOutList::new(&bad).unwrap_err();
                prop_assert!(matches!(err, EndpointError::Unauthenticated));
            }

            #[test]
            fn prop_opt_out_and_view_reject_wrong_schema_version(
                author in key_hex_strategy(),
                bad_version in any::<u32>().prop_filter("non-current schema", |&v| v != OPT_OUT_SCHEMA_VERSION && v != ENDPOINT_SCHEMA_VERSION),
            ) {
                let list = OptOutList::new(&author).unwrap();
                let mut list_val: serde_json::Value = serde_json::from_str(&list.to_json().unwrap()).unwrap();
                list_val["schema_version"] = serde_json::json!(bad_version);
                prop_assert!(OptOutList::from_json(&list_val.to_string()).is_none());

                let dashboard = make_dashboard(author.clone(), 42, Vec::new());
                let caller = CallerAuth {
                    author,
                    role: EndpointRole::Author,
                };
                let view = serve(&dashboard, Some(&caller), &list).unwrap();
                let mut view_val: serde_json::Value = serde_json::from_str(&view.to_json().unwrap()).unwrap();
                view_val["schema_version"] = serde_json::json!(bad_version);
                prop_assert!(EndpointView::from_json(&view_val.to_string()).is_none());
            }

            #[test]
            fn prop_serve_opt_out_exclusion_and_saturating_totals(
                author in key_hex_strategy(),
                built_at_ms in any::<u64>(),
                rows in proptest::collection::vec(
                    (
                        world_id_strategy(),
                        prop_oneof![0_u64..1000, Just(u64::MAX - 2), Just(u64::MAX)],
                        prop_oneof![0_u64..1000, Just(u64::MAX - 2), Just(u64::MAX)],
                        prop_oneof![0_u64..1000, Just(u64::MAX - 2), Just(u64::MAX)],
                        prop_oneof![0_u64..1000, Just(u64::MAX - 2), Just(u64::MAX)],
                        prop_oneof![0_u64..1000, Just(u64::MAX - 2), Just(u64::MAX)],
                        any::<bool>(),
                    ),
                    0..8,
                ),
            ) {
                let mut seen = BTreeSet::new();
                let mut worlds = Vec::new();
                let mut opted_out = OptOutList::new(&author).unwrap();
                for (id, ji, jr, pr, dp, pp, hide) in rows {
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    if hide {
                        opted_out.opt_out(&id);
                    }
                    worlds.push(make_world(id, ji, jr, pr, dp, pp));
                }
                worlds.sort_by(|a, b| a.world_id.cmp(&b.world_id));
                let dashboard = make_dashboard(author.clone(), built_at_ms, worlds.clone());
                let caller = CallerAuth {
                    author: author.clone(),
                    role: EndpointRole::Author,
                };

                let view = serve(&dashboard, Some(&caller), &opted_out).unwrap();
                prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
                prop_assert_eq!(&view.author, &author);
                prop_assert_eq!(view.built_at_ms, built_at_ms);

                let expected_served: Vec<WorldDashboard> = worlds
                    .iter()
                    .filter(|w| !opted_out.is_opted_out(&w.world_id))
                    .cloned()
                    .collect();
                prop_assert_eq!(&view.worlds, &expected_served);

                let expected_ids: Vec<String> = expected_served.iter().map(|w| w.world_id.clone()).collect();
                prop_assert_eq!(served_world_ids(&dashboard, &opted_out), expected_ids);

                let mut exp_ji = 0_u64;
                let mut exp_jr = 0_u64;
                let mut exp_pr = 0_u64;
                let mut exp_dp = 0_u64;
                let mut exp_pp = 0_u64;
                for w in &expected_served {
                    exp_ji = exp_ji.saturating_add(w.joins_issued);
                    exp_jr = exp_jr.saturating_add(w.joins_revoked);
                    exp_pr = exp_pr.saturating_add(w.program_runs);
                    exp_dp = exp_dp.saturating_add(w.draft_programs);
                    exp_pp = exp_pp.saturating_add(w.published_programs);
                }
                prop_assert_eq!(view.totals.worlds, expected_served.len() as u64);
                prop_assert_eq!(view.totals.joins_issued, exp_ji);
                prop_assert_eq!(view.totals.joins_revoked, exp_jr);
                prop_assert_eq!(view.totals.program_runs, exp_pr);
                prop_assert_eq!(view.totals.draft_programs, exp_dp);
                prop_assert_eq!(view.totals.published_programs, exp_pp);

                let encoded = view.to_json().unwrap();
                prop_assert_eq!(EndpointView::from_json(&encoded), Some(view.clone()));

                for w in &worlds {
                    let single = serve_world(&dashboard, Some(&caller), &opted_out, &w.world_id);
                    if opted_out.is_opted_out(&w.world_id) {
                        prop_assert!(matches!(single, Err(EndpointError::WorldNotServed)));
                        prop_assert!(view.world(&w.world_id).is_none());
                    } else {
                        prop_assert_eq!(single.unwrap(), w.clone());
                        prop_assert_eq!(view.world(&w.world_id), Some(w));
                    }
                }
                let missing = serve_world(&dashboard, Some(&caller), &opted_out, "nonexistent-world-xyz");
                prop_assert!(matches!(missing, Err(EndpointError::WorldNotServed)));
            }

            #[test]
            fn prop_authorize_refuses_non_author_roles_and_other_authors(
                owner in key_hex_strategy(),
                other in key_hex_strategy(),
                role_idx in 0_u8..3,
            ) {
                let dashboard = make_dashboard(owner.clone(), 0, Vec::new());
                let list = OptOutList::new(&owner).unwrap();
                prop_assert!(matches!(
                    serve(&dashboard, None, &list),
                    Err(EndpointError::Unauthenticated)
                ));
                let role = match role_idx {
                    0 => EndpointRole::Author,
                    1 => EndpointRole::Moderator,
                    _ => EndpointRole::Visitor,
                };
                let caller = CallerAuth {
                    author: other.clone(),
                    role,
                };
                let res = serve(&dashboard, Some(&caller), &list);
                if role != EndpointRole::Author {
                    prop_assert!(matches!(res, Err(EndpointError::WrongRole { role: r }) if r == role), "expected WrongRole");
                } else if other != owner {
                    prop_assert!(matches!(res, Err(EndpointError::NotAuthor)));
                } else {
                    prop_assert!(res.is_ok());
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use super::*;
    use crate::creator_dashboard::DASHBOARD_SCHEMA_VERSION;
    use proptest::prelude::*;

    fn hex_key_strategy() -> impl Strategy<Value = String> {
        prop::array::uniform32(any::<u8>())
            .prop_map(|bytes| crate::world_session::encode_hex(&bytes))
    }

    fn world_id_strategy() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9-]{0,12}"
    }

    fn world_row_strategy() -> impl Strategy<Value = WorldDashboard> {
        (
            world_id_strategy(),
            any::<u64>(),
            any::<u64>(),
            any::<u64>(),
            any::<u64>(),
            any::<u64>(),
        )
            .prop_map(
                |(
                    world_id,
                    joins_issued,
                    joins_revoked,
                    program_runs,
                    draft_programs,
                    published_programs,
                )| {
                    WorldDashboard {
                        world_id,
                        journal_bytes: 0,
                        journal_entries: 0,
                        journal_version: 1,
                        torn_tail: false,
                        joins_issued,
                        joins_revoked,
                        program_runs,
                        active_module: None,
                        draft_programs,
                        published_programs,
                        queue_open: 0,
                        queue_closed: 0,
                        last_activity_ms: None,
                    }
                },
            )
    }

    fn dashboard_with_rows(author: String, mut worlds: Vec<WorldDashboard>) -> AuthorDashboard {
        let mut seen = BTreeSet::new();
        worlds.retain(|w| seen.insert(w.world_id.clone()));
        worlds.sort_by(|a, b| a.world_id.cmp(&b.world_id));
        AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author,
            built_at_ms: 1_795_000_000_000,
            worlds,
            queue: QueueCounts::default(),
            totals: DashboardTotals::default(),
        }
    }

    proptest! {
        #[test]
        fn serve_saturates_totals_and_never_panics_on_extreme_counts(
            author in hex_key_strategy(),
            rows in prop::collection::vec(world_row_strategy(), 0..=6),
        ) {
            let dashboard = dashboard_with_rows(author.clone(), rows);
            let caller = CallerAuth {
                author: author.clone(),
                role: EndpointRole::Author,
            };
            let opt_outs = OptOutList::new(&author).unwrap();
            let view = serve(&dashboard, Some(&caller), &opt_outs).unwrap();

            let expected_issued = view
                .worlds
                .iter()
                .fold(0_u64, |acc, w| acc.saturating_add(w.joins_issued));
            let expected_revoked = view
                .worlds
                .iter()
                .fold(0_u64, |acc, w| acc.saturating_add(w.joins_revoked));
            let expected_runs = view
                .worlds
                .iter()
                .fold(0_u64, |acc, w| acc.saturating_add(w.program_runs));
            let expected_drafts = view
                .worlds
                .iter()
                .fold(0_u64, |acc, w| acc.saturating_add(w.draft_programs));
            let expected_published = view
                .worlds
                .iter()
                .fold(0_u64, |acc, w| acc.saturating_add(w.published_programs));

            prop_assert_eq!(view.totals.worlds, view.worlds.len() as u64);
            prop_assert_eq!(view.totals.joins_issued, expected_issued);
            prop_assert_eq!(view.totals.joins_revoked, expected_revoked);
            prop_assert_eq!(view.totals.program_runs, expected_runs);
            prop_assert_eq!(view.totals.draft_programs, expected_drafts);
            prop_assert_eq!(view.totals.published_programs, expected_published);
        }

        #[test]
        fn opted_out_worlds_never_appear_and_match_missing_world_error(
            author in hex_key_strategy(),
            rows in prop::collection::vec(world_row_strategy(), 1..=6),
            opt_mask in prop::collection::vec(any::<bool>(), 1..=6),
        ) {
            let dashboard = dashboard_with_rows(author.clone(), rows);
            let caller = CallerAuth {
                author: author.clone(),
                role: EndpointRole::Author,
            };
            let mut opt_outs = OptOutList::new(&author).unwrap();
            for (idx, world) in dashboard.worlds.iter().enumerate() {
                if opt_mask.get(idx).copied().unwrap_or(false) {
                    opt_outs.opt_out(&world.world_id);
                }
            }

            let view = serve(&dashboard, Some(&caller), &opt_outs).unwrap();
            let listed_ids = served_world_ids(&dashboard, &opt_outs);
            let view_ids: Vec<String> = view.worlds.iter().map(|w| w.world_id.clone()).collect();
            prop_assert_eq!(&listed_ids, &view_ids);

            for world in &dashboard.worlds {
                if opt_outs.is_opted_out(&world.world_id) {
                    prop_assert!(view.world(&world.world_id).is_none());
                    let err = serve_world(&dashboard, Some(&caller), &opt_outs, &world.world_id)
                        .unwrap_err();
                    prop_assert!(matches!(err, EndpointError::WorldNotServed));
                } else {
                    let row =
                        serve_world(&dashboard, Some(&caller), &opt_outs, &world.world_id).unwrap();
                    prop_assert_eq!(&row, world);
                }
            }
        }

        #[test]
        fn authorization_refuses_unauthenticated_wrong_role_and_other_author(
            author in hex_key_strategy(),
            other in hex_key_strategy(),
        ) {
            prop_assume!(author != other);
            let dashboard = dashboard_with_rows(author.clone(), Vec::new());
            let opt_outs = OptOutList::new(&author).unwrap();

            prop_assert!(matches!(
                serve(&dashboard, None, &opt_outs),
                Err(EndpointError::Unauthenticated)
            ));
            let bad_key = CallerAuth {
                author: "short-invalid-key".to_owned(),
                role: EndpointRole::Author,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&bad_key), &opt_outs),
                Err(EndpointError::Unauthenticated)
            ));
            for role in [EndpointRole::Moderator, EndpointRole::Visitor] {
                let wrong_role = CallerAuth {
                    author: author.clone(),
                    role,
                };
                prop_assert!(matches!(
                    serve(&dashboard, Some(&wrong_role), &opt_outs),
                    Err(EndpointError::WrongRole { role: r }) if r == role
                ), "expected WrongRole for a mismatched caller role");
            }
            let wrong_author = CallerAuth {
                author: other,
                role: EndpointRole::Author,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&wrong_author), &opt_outs),
                Err(EndpointError::NotAuthor)
            ));
        }

        #[test]
        fn opt_out_list_and_endpoint_view_json_roundtrip_and_schema_guard(
            author in hex_key_strategy(),
            world_ids in prop::collection::vec(world_id_strategy(), 0..=6),
            bad_schema in 2_u32..=1_000,
        ) {
            let mut list = OptOutList::new(&author).unwrap();
            for id in &world_ids {
                list.opt_out(id);
            }
            let json = list.to_json().unwrap();
            prop_assert_eq!(OptOutList::from_json(&json), Some(list));

            let mut val: serde_json::Value = serde_json::from_str(&json).unwrap();
            val["schema_version"] = serde_json::json!(bad_schema);
            prop_assert_eq!(OptOutList::from_json(&val.to_string()), None);
        }
    }
}
