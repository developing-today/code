//! The document changelog and the independently authenticated group feed
//! must agree. Never pass a peer-selected prefix as the verified feed.
use anyhow::{Context as _, Result, ensure};
use id_events::groups::{Body, Event, Outcome, Projection, event, fold};
use id_store::collab_graph::{AccessChange, AccessEvent, AccessOp, Descriptor, DocumentLog};
use p2panda_core::Hash;

use super::{Check, GroupAuthority};

// Replaying every prefix detects intervening removals even if the member
// later rejoins. Bound that work separately from the byte and grant limits.
const MAX_MEMBERSHIP_EVENTS: usize = 256;

/// Access at a particular signed decision. Re-check time and clearance
/// against the current principal before reading, writing or distributing.
pub struct AccessHistory {
    /// Membership and scoped grant gate rebuilt in admission order.
    pub authority: GroupAuthority,
    /// Graph ID to pin in signed batches.
    pub current: String,
    /// Settled membership for key distribution.
    pub projection: Projection,
}

pub(super) fn rebuild(
    d: &Descriptor,
    group: Hash,
    verified: &[Event],
    changes: &[AccessEvent],
    ceiling: &str,
) -> Result<AccessHistory> {
    ensure!(
        (1..=MAX_MEMBERSHIP_EVENTS).contains(&verified.len()),
        "membership history limit"
    );
    let mut authority = GroupAuthority::new(d, group)?;
    let mut projection = None;
    let mut count = 0;
    for change in changes {
        match &change.op {
            AccessOp::Membership(bytes) => {
                let next = verified
                    .get(count)
                    .context("missing authenticated group event")?;
                let bound = if count == 0 {
                    next.id == group && next.group.is_none() && matches!(next.body, Body::Create(_))
                } else {
                    next.group == Some(group) && !matches!(next.body, Body::Create(_))
                };
                ensure!(
                    bound && next.author == change.actor && event::encode(next)? == *bytes,
                    "document and group history disagree"
                );
                count += 1;
                let prefix = &verified[..count];
                let settled = fold(prefix)
                    .map_err(|err| anyhow::anyhow!("group projection failed {err:?}"))?;
                ensure!(
                    prefix
                        .iter()
                        .all(|e| settled.outcome(&e.id) == Some(&Outcome::Applied)),
                    "refused membership operation"
                );
                authority.membership(&settled);
                projection = Some(settled);
            }
            AccessOp::Grant(envelope) => {
                authority.admit(
                    envelope,
                    Check {
                        now: change.at_ms / 1000,
                        ceiling,
                    },
                )?;
            }
            AccessOp::Revoke(envelope) => {
                authority.revoke(envelope)?;
            }
        }
    }
    ensure!(
        count == verified.len(),
        "incomplete document access history"
    );
    Ok(AccessHistory {
        authority,
        current: changes
            .last()
            .context("empty access history")?
            .authority
            .clone(),
        projection: projection.context("missing group")?,
    })
}

/// Reconstruct from the retained signed chain and the complete verified,
/// ordered group history. The host must first authorize access to history.
pub fn replay(
    log: &DocumentLog,
    d: &Descriptor,
    group: Hash,
    verified: &[Event],
    ceiling: &str,
) -> Result<AccessHistory> {
    rebuild(
        d,
        group,
        verified,
        &log.access_history(d, ceiling)?,
        ceiling,
    )
}

/// Enter a signed decision only if the entire proposed history agrees with
/// the independently authenticated group feed through this transition.
/// Serialize changes to that feed with admission and live use of the result.
pub fn record(
    log: &DocumentLog,
    d: &Descriptor,
    group: Hash,
    verified: &[Event],
    op: AccessOp,
    change: AccessChange<'_>,
) -> Result<AccessHistory> {
    let mut updated = None;
    log.record_access(d, op, change, |proposed| {
        updated = Some(rebuild(d, group, verified, proposed, change.ceiling)?);
        Ok(())
    })?;
    updated.context("missing access decision")
}
