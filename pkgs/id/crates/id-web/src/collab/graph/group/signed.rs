//! Admission for live group documents over a synchronized local event
//! store and a separately pinned, signed document changelog. Acquire both
//! stores under the host's synchronization boundary for each call. The
//! event-store borrow prevents ingest, and the exclusive document handle
//! prevents concurrent grants or revocations until the operation returns.
//!
//! The host supplies its authenticated principal, clock, clearances,
//! opening, current editor position and directory replica. A hint names
//! the current signed access entry. It never supplies authorization.
//! Return opaque refusals outside this boundary. No route is installed.

use anyhow::{Context as _, Result, ensure};
use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_core::signed_envelope::EnvelopeId;
use id_events::event_store::EventStore;
use id_events::groups::{Event, GroupView, Key, Role, event};
use id_groups::encryption::Session as Cipher;
use id_store::collab_graph::{
    AccessChange, AccessOp, Descriptor, DocumentLog, Session, SignedBatch,
};
use p2panda_core::Hash;

use super::super::directory::{Access, Carrier, Directory, Lookup, Target};
use super::delivery::{Delivery, Packet, Position};
use super::history::{self, AccessHistory};
use super::{Check, GroupAuthority};

/// Stores for one group-owned document. No cached membership or grants.
pub struct SignedGroup<'a> {
    events: &'a EventStore,
    log: &'a mut DocumentLog,
    descriptor: &'a Descriptor,
    group: Hash,
}

/// Fresh independent observations at one protected operation.
#[derive(Clone, Copy)]
pub struct Live<'a> {
    /// The locally verified directory with persistent serial watermarks.
    pub directory: &'a Directory,
    /// Transport choice from the authenticated host adapter.
    pub carrier: Carrier,
    /// Independently pinned opening, including the host and initial revision.
    pub opening: &'a Session,
    /// Authenticated host key from the carrier.
    pub host: Key,
    /// Last locally verified editor position, never from the hint.
    pub position: Position<'a>,
    /// Authenticated account key.
    pub actor: Key,
    /// Signed grant if the account uses delegated read access.
    pub leaf: Option<EnvelopeId>,
    /// Fresh trusted wall clock in milliseconds.
    pub now_ms: u64,
    /// Authenticated classification ceiling for this principal.
    pub ceiling: &'a str,
}

impl<'a> SignedGroup<'a> {
    /// Bind a descriptor to the hash of its signed group creation.
    pub fn new(
        events: &'a EventStore,
        log: &'a mut DocumentLog,
        descriptor: &'a Descriptor,
        group: Hash,
    ) -> Result<Self> {
        GroupAuthority::new(descriptor, group)?;
        Ok(Self {
            events,
            log,
            descriptor,
            group,
        })
    }

    fn verified(&self) -> Result<Vec<Event>> {
        self.events
            .membership_history(&self.group)?
            .context("group unavailable")
    }

    fn replay(&self, ceiling: &str) -> Result<AccessHistory> {
        history::replay(
            self.log,
            self.descriptor,
            self.group,
            &self.verified()?,
            ceiling,
        )
    }

    /// Mirror one applied membership event, signed by that same actor.
    /// Catch-up may append several in sequence. Live use, rekey and grants
    /// remain blocked until the complete local history matches the document.
    pub fn membership(&mut self, id: Hash, change: AccessChange<'_>) -> Result<String> {
        let feed = self.verified()?;
        let index = feed
            .iter()
            .position(|e| e.id == id)
            .context("operation unavailable")?;
        let op = AccessOp::Membership(event::encode(&feed[index])?);
        let state = history::record(
            self.log,
            self.descriptor,
            self.group,
            &feed[..=index],
            op,
            change,
        )?;
        Ok(state.current)
    }

    /// Validate a scoped grant or revocation against all applied membership
    /// changes and the serialized signed access chain before appending.
    pub fn access(&mut self, op: AccessOp, change: AccessChange<'_>) -> Result<String> {
        ensure!(
            !matches!(&op, AccessOp::Membership(_)),
            "expected grant or withdrawal"
        );
        let state = history::record(
            self.log,
            self.descriptor,
            self.group,
            &self.verified()?,
            op,
            change,
        )?;
        Ok(state.current)
    }

    /// An authenticated administrator supplies the exact current audience
    /// to the separate key-distribution channel before live joins can pass.
    pub fn audience(
        &self,
        opening: &Session,
        admin: Key,
        check: Check<'_>,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<GroupView> {
        let state = self.replay(check.ceiling)?;
        ensure!(
            state.authority.members.get(&admin) == Some(&Role::Admin),
            "document unavailable"
        );
        let delivery = state.delivery(opening, check.now, cleared)?;
        ensure!(
            delivery.audience().members.contains_key(&admin),
            "document unavailable"
        );
        Ok(delivery.audience().clone())
    }

    pub(super) fn authorized<T>(
        &self,
        live: Live<'_>,
        cleared: impl Fn(&Key, &str) -> bool,
        use_now: impl FnOnce(Delivery<'_>, Target) -> Result<T>,
    ) -> Result<T> {
        let state = self.replay(live.ceiling)?;
        let check = Check {
            now: live.now_ms / 1000,
            ceiling: live.ceiling,
        };
        let opening = live.opening;
        ensure!(
            opening.host == hex_encode(&live.host)
                && state.authority.authorize_live(
                    self.descriptor,
                    opening,
                    &state.current,
                    super::super::Access::Read(opening, &live.actor),
                    live.leaf,
                    check,
                ),
            "document unavailable"
        );
        let head = match live.position.session {
            Some(last) => {
                ensure!(
                    last.doc == opening.doc
                        && last.session == opening.session
                        && last.host == opening.host
                        && last.classification == self.descriptor.classification,
                    "stale session"
                );
                last.operation.as_str()
            }
            None => opening.initial_head.as_str(),
        };
        let Lookup::Found(target) = live.directory.lookup(
            &opening.doc,
            live.host,
            Some((&opening.session, head)),
            live.now_ms,
            Access::Member,
            live.carrier,
        ) else {
            anyhow::bail!("session unavailable")
        };
        ensure!(target.roster == state.current, "stale access record");
        let delivery = state.delivery(opening, check.now, cleared)?;
        use_now(delivery, target)
    }

    /// Check membership or a signed grant and require an exact current
    /// roster and key epoch before releasing the scoped transport target.
    pub fn join(
        &self,
        live: Live<'_>,
        cipher: Option<&Cipher>,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<Target> {
        Ok(self.join_access(live, cipher, cleared)?.0)
    }

    /// Return the verified target and whether this account may edit.
    /// Read-only guests cannot promote themselves through the editor.
    /// Recheck on role changes and authorize each operation separately.
    pub fn join_access(
        &self,
        live: Live<'_>,
        cipher: Option<&Cipher>,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<(Target, bool)> {
        self.authorized(live, cleared, |delivery, target| {
            delivery.join(&live.actor, cipher)?;
            let writable = delivery
                .audience()
                .members
                .get(&live.actor)
                .is_some_and(|role| *role >= Role::Write);
            Ok((target, writable))
        })
    }

    /// Sign and protect one original editor frame at the current position.
    /// The caller persists the new tips only after ordered acceptance.
    pub fn send(
        &self,
        live: Live<'_>,
        signer: &SigningKey,
        frame: &[u8],
        cipher: Option<&mut Cipher>,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<Packet> {
        ensure!(
            signer.verifying_key().to_bytes() == live.actor,
            "sender mismatch"
        );
        self.authorized(live, cleared, |delivery, _| {
            let signed = delivery.sign(signer, live.position, frame)?;
            delivery.protect(&signed, signer, cipher)
        })
    }

    /// Reauthorize both endpoints before releasing the verified editor frame.
    pub fn receive(
        &self,
        live: Live<'_>,
        packet: &Packet,
        cipher: Option<&mut Cipher>,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<SignedBatch> {
        self.authorized(live, cleared, |delivery, _| {
            delivery.open(packet, live.position, &live.actor, cipher)
        })
    }
}
