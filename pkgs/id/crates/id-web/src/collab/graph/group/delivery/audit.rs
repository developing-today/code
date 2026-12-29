//! Historical authorization for a stored DCGKA packet. No group key or PM
//! body is needed. This does not release a delivery capability or classify
//! a document fold. The embedding host must authorize the audit reader.
use anyhow::{Context as _, Result, ensure};
use id_events::groups::{Event, Key};
use id_store::collab_graph::{AccessOp, Batch, Descriptor, DocumentLog, Session};
use p2panda_core::Hash;

use super::super::history::rebuild;
use super::{Packet, Position};

/// Cleared private history and the independently verified group log.
#[derive(Clone, Copy)]
pub struct Evidence<'a> {
    /// Original signed document change history.
    pub log: &'a DocumentLog,
    /// Independently pinned document.
    pub descriptor: &'a Descriptor,
    /// Authenticated group ID.
    pub group: Hash,
    /// Complete verified group feed, including later changes.
    pub verified: &'a [Event],
    /// Current auditor clearance.
    pub ceiling: &'a str,
}

/// These pins come from authenticated admission evidence, never the relay
/// or the incoming operation. The timestamp alone cannot resolve ties.
#[derive(Clone, Copy)]
pub struct Admission<'a> {
    /// Session admitted against the authenticated descriptor.
    pub opening: &'a Session,
    /// Both predecessors, or authenticated genesis.
    pub position: Position<'a>,
    /// Access head retained at the original admission position.
    pub authority: &'a str,
    /// Time at admission in UTC Unix milliseconds.
    pub at_ms: u64,
}

impl Packet {
    /// Check the ciphertext, authenticated ordering, and the writer's
    /// historical membership and clearance. The callback reconstructs
    /// eligibility at the pinned admission time, not current permissions.
    pub fn audit_history(
        &self,
        evidence: Evidence<'_>,
        admission: Admission<'_>,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<&Batch> {
        let (opening, batch) = self.audit_at(true, admission.position)?;
        ensure!(
            opening == admission.opening && batch.authority == admission.authority,
            "wrong historical authority or opening"
        );
        let Evidence {
            log,
            descriptor,
            group,
            verified,
            ceiling,
        } = evidence;
        let history = log.access_history(descriptor, ceiling)?;
        // Verify the complete retained feed before considering a prefix.
        // A missing later revocation must not validate a stale authority.
        rebuild(descriptor, group, verified, &history, ceiling)?;
        let index = history
            .iter()
            .position(|item| item.authority == admission.authority)
            .context("missing signed authority")?;
        ensure!(
            history[index].at_ms <= admission.at_ms
                && history
                    .get(index + 1)
                    .is_none_or(|next| admission.at_ms <= next.at_ms),
            "authority outside admission time"
        );
        let prefix = &history[..=index];
        let members = prefix
            .iter()
            .filter(|r| matches!(r.op, AccessOp::Membership(_)))
            .count();
        let events = verified
            .get(..members)
            .context("missing membership evidence")?;
        let past = rebuild(descriptor, group, events, prefix, ceiling)?;
        let scope = past.delivery(opening, admission.at_ms / 1000, cleared)?;
        ensure!(scope.encrypted(), "unrecorded encryption policy");
        scope.writer(opening, batch)?;
        Ok(batch)
    }
}
