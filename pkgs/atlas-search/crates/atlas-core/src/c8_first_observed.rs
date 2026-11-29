//! C8 error-driven investigation — first-observed search
//! (design slice C8-E, developing-today/code#9576, follow-on
//! #16674).
//!
//! The fingerprint core ([`crate::c8_fingerprint`]) computes the
//! earliest exact occurrence inside a set it is handed, and labels
//! it against a retention floor. This module is the search that
//! produces that set from retained telemetry — design §5 step 2:
//! find the first **observed** occurrence within retained,
//! authorized telemetry, and state the search window and the
//! retention floor on the result.
//!
//! Like the provenance join ([`crate::c8_provenance`]), the search
//! fetches nothing. A gatherer reads the retained telemetry stores
//! it is authorized to read into [`TelemetryOccurrence`] records;
//! the search over those records is pure and deterministic, so the
//! design's investigation model test exercises it against a
//! fixture exactly as a gatherer's reads would arrive. The search
//! adds over the core's `first_observation`:
//!
//! - **Authorization first (design §4/§6).** A record contributes
//!   only when its scope is in the query's authorized scope set.
//!   An excluded record is invisible to the search: it is not
//!   matched, not counted in any total the result reports, and
//!   never represented by a placeholder or a gap line — an
//!   investigation must not learn that an unauthorized record
//!   exists, let alone when it fired.
//! - **Exact matches only (design §4).** Matching is by the
//!   recorded fingerprint, so occurrences whose originals differ
//!   in any non-whitespace character never match — merely similar
//!   errors are not merged, and ordinary (non-investigation)
//!   search is untouched.
//! - **Window and floor stated on every result (design §5
//!   step 2).** The result carries the query's search window and
//!   retention floor verbatim, whether or not a match was found.
//!   The first-vs-earliest-retained labelling itself is delegated
//!   to the core's [`first_observation`], so the two can never
//!   disagree: "first observed" only when a known floor strictly
//!   predates the occurrence, otherwise "earliest retained
//!   observation" — never "first ever". An unknown floor is
//!   reported as a gap on the result, not silently dropped.
//! - **Absence is a gap, not a negative fact (design §6).** A
//!   search with no exact occurrence in the retained, authorized,
//!   in-window records reports that as a gap line naming the
//!   fingerprint; it does not claim the error never happened —
//!   only that retention, scope, or the window may hide it.
//!
//! Timestamps are RFC 3339 strings, compared lexicographically —
//! the convention of the C8 profile in [`crate::c8_profile`]. The
//! search window is start-inclusive and end-exclusive:
//! `window_start <= observed_at < window_end`, each bound
//! optional.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::c8_fingerprint::{
    first_observation, ErrorFingerprint, ErrorOccurrence, FirstObservation,
};

/// Version of the C8-E first-observed-search record shapes
/// (additive-only changes, as in the design §2 envelope rule).
pub const C8_FIRST_OBSERVED_SCHEMA_VERSION: u32 = 1;

/// One retained telemetry occurrence, as a gatherer read it from
/// a telemetry store: the occurrence record itself, plus the
/// authorized-scope tag of the source it was retained under. The
/// scope is the unit authorization is checked against — a record
/// whose scope the investigation is not authorized for is
/// invisible to the search (design §6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryOccurrence {
    /// The observed error occurrence, original string preserved
    /// verbatim (see [`ErrorOccurrence`]).
    pub occurrence: ErrorOccurrence,
    /// Authorized-scope tag of the retaining source, e.g. a
    /// tenant, dataset, or classification scope identifier.
    pub scope: String,
}

/// A first-observed search (design §5 step 2): an exact
/// fingerprint, the retained window to search, and the scopes
/// the investigation is authorized to see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstObservedQuery {
    /// The exact fingerprint to find occurrences of.
    pub fingerprint: ErrorFingerprint,
    /// Start of the search window (RFC 3339, inclusive); absent
    /// searches from the retention floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_start: Option<String>,
    /// End of the search window (RFC 3339, exclusive); absent
    /// searches to the newest retained record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_end: Option<String>,
    /// The retention floor the search states on its result
    /// (RFC 3339): the start of the retained window in the
    /// stores searched. Absent when the floor is unknown —
    /// which always labels a match "earliest retained
    /// observation" and is reported as a gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_floor: Option<String>,
    /// The scopes this investigation is authorized to search.
    /// Records under any other scope are invisible.
    pub authorized_scopes: BTreeSet<String>,
}

/// The result of a first-observed search: the first observation
/// when one was found, with the search window and retention
/// floor stated on every result (design §5 step 2), the counts
/// of what the search actually covered, and the gap lines for
/// what it could not establish.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstObservedResult {
    /// Canonical ID of the fingerprint searched,
    /// `"<algorithm>:<digest>"`.
    pub fingerprint_id: String,
    /// The first observation, labelled first-observed vs
    /// earliest-retained by the fingerprint core; absent when
    /// the searched records held no exact occurrence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<FirstObservation>,
    /// The retention floor the search stated (RFC 3339),
    /// carried verbatim from the query — present on every
    /// result whose floor was known, match or no match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_floor: Option<String>,
    /// The search window's start, as queried (RFC 3339).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_start: Option<String>,
    /// The search window's end, as queried (RFC 3339).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_end: Option<String>,
    /// How many retained records the search covered: authorized
    /// scope and inside the window, any fingerprint.
    /// Unauthorized and out-of-window records are not counted —
    /// they are invisible, not tallied (design §6).
    pub searched_records: usize,
    /// How many of the searched records were exact occurrences
    /// of the fingerprint.
    pub exact_occurrences: usize,
    /// What the search could not establish: a no-exact-occurrence
    /// line, an unknown retention floor. Never a claim that the
    /// error did not occur.
    pub gaps: Vec<String>,
}

/// Search retained telemetry for the first observed occurrence
/// of a query's exact fingerprint (design §5 step 2).
///
/// Authorization and window filters apply before matching, so
/// an unauthorized or out-of-window occurrence can neither be
/// returned nor influence the counts. The labelling of the
/// earliest match is the fingerprint core's
/// [`first_observation`] over the searched exact occurrences,
/// so this search and the core's bundle assembly always agree.
pub fn search_first_observed(
    records: &[TelemetryOccurrence],
    query: &FirstObservedQuery,
) -> FirstObservedResult {
    let searched: Vec<&ErrorOccurrence> = records
        .iter()
        .filter(|r| query.authorized_scopes.contains(&r.scope))
        .map(|r| &r.occurrence)
        .filter(|o| {
            query
                .window_start
                .as_deref()
                .map_or(true, |start| o.observed_at.as_str() >= start)
                && query
                    .window_end
                    .as_deref()
                    .map_or(true, |end| o.observed_at.as_str() < end)
        })
        .collect();
    let exact: Vec<ErrorOccurrence> = searched
        .iter()
        .filter(|o| o.fingerprint.id() == query.fingerprint.id())
        .map(|o| (*o).clone())
        .collect();
    let first = first_observation(&exact, &query.fingerprint, query.retention_floor.as_deref());
    let mut gaps = Vec::new();
    if first.is_none() {
        gaps.push(format!(
            "no exact occurrence of {} in retained, authorized telemetry within the stated window",
            query.fingerprint.id()
        ));
    }
    if query.retention_floor.is_none() {
        gaps.push(
            "retention floor unknown: a match is labelled earliest retained observation, never first ever"
                .to_string(),
        );
    }
    FirstObservedResult {
        fingerprint_id: query.fingerprint.id(),
        first,
        retention_floor: query.retention_floor.clone(),
        window_start: query.window_start.clone(),
        window_end: query.window_end.clone(),
        searched_records: searched.len(),
        exact_occurrences: exact.len(),
        gaps,
    }
}
