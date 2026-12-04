//! Verb adapter for the database-leg routing contract (#8581,
//! #8583): the client-side consumer `work::routing` was written
//! for ("adapters call `route_for`").
//!
//! The adapter turns what a verb actually observed — the broker
//! answered, the fallback guard could not read GitHub, the broker
//! never answered at all — into a [`LegAvailability`], selects the
//! mode and route through [`route_for`], and reports them as the
//! contract's [`ModeLine`] on the verb's printed output. It
//! performs no I/O of its own and attempts no route; the verbs
//! keep the serving code they already have (broker call, then the
//! #6741 fallback switch). What changes is that the route each
//! verb actually used is now selected by the one contract
//! function and named in the verb's machine-readable output,
//! instead of staying implicit in which code path happened to run.
//!
//! Leg honesty, from the client's seat:
//! - The database leg is the queue broker's store: up when the
//!   broker served the verb, down when the call failed into the
//!   fallback switch.
//! - The replica leg names a client-held local replica. Since
//!   #16874 the routed verbs (claim, heartbeat, checkpoint)
//!   serve through it on the store-down path when the replica
//!   route is actually taken (`client::replica`), and only an
//!   output a verb actually served that way carries
//!   `replica: true` ([`legs_store_down_replica`]). A store-down
//!   verb the replica did not serve still selects
//!   `github-markers`, exactly the route the fallback switch
//!   hands the work to.
//! - The GitHub legs are what the verb itself observed: claim's
//!   #6741 fallback guard reads GitHub on every served claim, so a
//!   guard read failure is a real gh-read observation; verbs that
//!   never touch GitHub report the legs unobserved (up), because
//!   no GitHub leg constrains them.

use serde_json::Value;

use crate::work::degraded::ModeLine;
use crate::work::routing::{LegAvailability, route_for};

/// The contract's verb name for a mode line. Callers hand the
/// adapter the broker path they called ("/claim", "/claim-flow",
/// "/heartbeat"); the contract's verbs are the bare CLI verbs,
/// and the bind path is the claim verb served in one round trip
/// (#5757-A), so "/claim-flow" reports as "claim".
fn contract_verb(path_or_verb: &str) -> &str {
    match path_or_verb.trim_start_matches('/') {
        "claim-flow" => "claim",
        other => other,
    }
}

/// Legs for a verb the broker just served: the database leg
/// answered. `github_write` / `github_read` are the legs the verb
/// itself observed while serving (claim's fallback guard is the
/// standing gh-read probe). The replica leg is filled false: the
/// broker served this verb, so the replica route was not taken
/// (see the module docs).
pub(super) fn legs_served(github_write: bool, github_read: bool) -> LegAvailability {
    LegAvailability {
        database: true,
        replica: false,
        github_write,
        github_read,
    }
}

/// Legs for the fallback switch: the database leg failed and
/// the local replica did not serve the verb, so `route_for`'s
/// order lands on the GitHub-marker fallback — the route the
/// switch hands the work to. The GitHub legs are filled unobserved (up):
/// `route_for` does not consult them once the database leg is
/// down, because the selected route is the database-degraded one.
pub(super) fn legs_store_down() -> LegAvailability {
    LegAvailability {
        database: false,
        replica: false,
        github_write: true,
        github_read: true,
    }
}

/// Legs for a verb the local replica just served (#16874): the
/// database leg is down and the replica answered, so
/// `route_for` selects `db-degraded` on `local-replica` — the
/// route the verb actually took. Used only on replica-served
/// outputs, built in `client::replica`; filling it anywhere else
/// would report a route no verb took. The GitHub legs are
/// unobserved (up), as in [`legs_store_down`].
pub(super) fn legs_store_down_replica() -> LegAvailability {
    LegAvailability {
        database: false,
        replica: true,
        github_write: true,
        github_read: true,
    }
}

/// The mode line a verb reports: the verb, the mode it actually
/// operated in, and the route it actually used, selected by
/// [`route_for`] from the observed legs.
pub(super) fn mode_line_for(verb: &str, legs: LegAvailability) -> ModeLine<'_> {
    let (mode, route) = route_for(legs);
    ModeLine {
        verb: contract_verb(verb),
        mode,
        route: route.label(),
    }
}

/// Attach the verb's mode line to its printed JSON object, under
/// the `mode_line` key — the same additive-key pattern the client
/// already uses for `guard_warning` and `claim_flow_partial`.
/// A non-object output has nowhere to carry it and is left alone.
pub(super) fn attach_mode_line(out: &mut Value, verb: &str, legs: LegAvailability) {
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "mode_line".to_string(),
            mode_line_for(verb, legs).json_value(),
        );
    }
}

/// Served-path row for a task verb the broker just served (#8581):
/// the database leg answered, so the GitHub legs are unobserved
/// (up) and `route_for` selects normal/cloud. Used by every
/// task-row lifecycle verb whose served path prints the broker's
/// row (release, lane, bind, park, wake, block, unblock,
/// dep-recheck, quarantine-recheck, cancel, revive, fail,
/// complete); claim/heartbeat/checkpoint wire their legs
/// explicitly because they observe the fallback guard — and,
/// since #16874, the replica route on the store-down path.
pub(super) fn served_row(row: Value, verb: &str) -> Value {
    let mut out = row;
    attach_mode_line(&mut out, verb, legs_served(true, true));
    out
}
