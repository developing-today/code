//! Portal grants, sends and delivery for the world handle (F12.14).
//! Extracted from `handle.rs` for the production-line guard (#1411):
//! moves only, no behaviour change.
//!
//! ABI.md drift audit (Run 85): pure Rust async `WorldHandle` portal command
//! methods; exposes no `extern "C"` FFI exports or Roc host shims and
//! introduces no drift against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, or `pkgs/id/examples/roc-stdio/platform.roc`.

use super::*;

impl WorldHandle {
    /// Admin: set this world's F12.14 portal grant for one peer world
    /// (code#1068 wiring slice): `granted: true` grants the portal to
    /// `peer`, `granted: false` revokes a live grant (a no-op for a
    /// peer never granted). Journaled before it is visible and
    /// audit-recorded like every admin command. Returns the full
    /// grant book after the change.
    ///
    /// # Errors
    ///
    /// A malformed peer name or world storage failure.
    pub async fn admin_set_portal_grant(
        &self,
        peer: String,
        granted: bool,
    ) -> Result<id_caps::portal::PortalGrants> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::AdminSetPortalGrant {
                peer,
                granted,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped portal grant response")?
    }

    /// This world's current F12.14 portal grant book.
    ///
    /// # Errors
    ///
    /// Fails if the world actor is closed.
    pub async fn portal_grants(&self) -> Result<id_caps::portal::PortalGrants> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::PortalGrantsInfo { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped portal grants response")
    }

    /// Send one F12.14 portal message to `target` (code#1068 wiring
    /// slice). The send runs the mutual-grant check against both
    /// worlds' books, the 16 KiB size bound (and the delivered-
    /// envelope bound), and the per-ordered-pair rate window
    /// (32 per 60 s), and records the send-side audit entry; the
    /// target records the deliver-side entry on acceptance.
    ///
    /// The orchestration runs HERE, outside the actor's command
    /// loop, in five phases (the actor phases are local-only; the
    /// transport phases run while no actor loop is held):
    /// 1. actor: writability fence + this world's own grant;
    /// 2. transport: read the peer's grant book through the sink -
    ///    an unreadable book (no sink installed, unknown, busy, or
    ///    closed peer) is `Unavailable`, never a peer-not-granted
    ///    refusal, because no book was ever read;
    /// 3. actor: full mutual check + envelope bound + rate admit;
    /// 4. transport: deliver through the sink (the target's
    ///    delivery handler is local-only, so it answers promptly);
    /// 5. actor: record the send-side audit shape for the outcome.
    /// Because no actor ever awaits a peer while processing a
    /// command, simultaneous sends in both directions - and a send
    /// to one's own world - cannot deadlock the command loops
    /// (CodeRabbit finding on PR #10840).
    ///
    /// # Errors
    ///
    /// `PortalSendError::Refused` with the kernel's refusal for a
    /// policy refusal, or `PortalSendError::Unavailable` for a
    /// transport/fencing failure (including a closed actor).
    pub async fn send_portal_message(
        &self,
        target: String,
        message: String,
    ) -> Result<(), PortalSendError> {
        let bytes = message.len();
        // Phase 1 (actor-local).
        self.portal_send_precheck(&target, bytes).await?;
        // Phase 2 (transport, outside the actor).
        let Some(sink) = self.portal_delivery.get() else {
            return Err(PortalSendError::Unavailable(
                "no portal transport installed on this world".to_owned(),
            ));
        };
        let Some(peer_grants) = sink.peer_portal_grants(&target).await else {
            return Err(PortalSendError::Unavailable(format!(
                "portal peer {target} grant book could not be read"
            )));
        };
        // Phase 3 (actor-local): replies with this world's id.
        let from_world = self
            .portal_send_admit(&target, peer_grants, &message)
            .await?;
        // Phase 4 (transport, outside the actor).
        match sink.deliver_portal(&from_world, &target, &message).await {
            Ok(()) => {
                // Phase 5 (actor-local): the accepted audit shape.
                self.portal_send_record(&target, bytes, None).await
            }
            Err(PortalSendError::Refused(refusal)) => {
                // Phase 5: record the target's refusal on this side
                // too; the record call replies with that same
                // refusal, which is the error returned here.
                let _ = self
                    .portal_send_record(&target, bytes, Some(refusal.clone()))
                    .await;
                Err(PortalSendError::Refused(refusal))
            }
            Err(unavailable) => Err(unavailable),
        }
    }

    /// Phase 1 of [`WorldHandle::send_portal_message`]: the actor
    /// fences writability and checks this world's own grant book.
    async fn portal_send_precheck(
        &self,
        target: &str,
        bytes: usize,
    ) -> Result<(), PortalSendError> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::PortalSendPrecheck {
                target: target.to_owned(),
                bytes,
                reply,
            })
            .await
            .map_err(|_| PortalSendError::Unavailable("world actor is closed".to_owned()))?;
        response.await.unwrap_or_else(|_| {
            Err(PortalSendError::Unavailable(
                "world actor dropped portal precheck response".to_owned(),
            ))
        })
    }

    /// Phase 3 of [`WorldHandle::send_portal_message`]: the actor
    /// runs the full mutual check against `peer_grants`, the
    /// envelope bound, and rate admission. Replies with this
    /// world's id on success.
    async fn portal_send_admit(
        &self,
        target: &str,
        peer_grants: PortalGrants,
        message: &str,
    ) -> Result<String, PortalSendError> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::PortalSendAdmit {
                target: target.to_owned(),
                peer_grants,
                message: message.to_owned(),
                reply,
            })
            .await
            .map_err(|_| PortalSendError::Unavailable("world actor is closed".to_owned()))?;
        response.await.unwrap_or_else(|_| {
            Err(PortalSendError::Unavailable(
                "world actor dropped portal admit response".to_owned(),
            ))
        })
    }

    /// Phase 5 of [`WorldHandle::send_portal_message`]: the actor
    /// records the send-side audit shape for the observed outcome.
    async fn portal_send_record(
        &self,
        target: &str,
        bytes: usize,
        refusal: Option<PortalRefusal>,
    ) -> Result<(), PortalSendError> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::PortalSendRecord {
                target: target.to_owned(),
                bytes,
                refusal,
                reply,
            })
            .await
            .map_err(|_| PortalSendError::Unavailable("world actor is closed".to_owned()))?;
        response.await.unwrap_or_else(|_| {
            Err(PortalSendError::Unavailable(
                "world actor dropped portal record response".to_owned(),
            ))
        })
    }

    /// Deliver one F12.14 portal message arriving from `source`
    /// (code#1068 wiring slice): the receiving half of the transport,
    /// called by the hub sink. `Ok` only when this world accepted it.
    ///
    /// # Errors
    ///
    /// A policy refusal or transport failure, as for
    /// [`WorldHandle::send_portal_message`].
    pub async fn deliver_portal_message(
        &self,
        source: String,
        message: String,
    ) -> Result<(), PortalSendError> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::DeliverPortal {
                source,
                message,
                reply,
            })
            .await
            .map_err(|_| PortalSendError::Unavailable("world actor is closed".to_owned()))?;
        response.await.unwrap_or_else(|_| {
            Err(PortalSendError::Unavailable(
                "world actor dropped portal delivery response".to_owned(),
            ))
        })
    }

    /// Install the F12.14 portal transport sink used by this
    /// world's outbound portal sends (code#1068 wiring slice). The
    /// sink lives on the handle (shared by its clones), not on the
    /// actor: send orchestration runs outside the actor's command
    /// loop (see [`WorldHandle::send_portal_message`]).
    ///
    /// # Errors
    ///
    /// Never fails today; the `Result` keeps the install surface
    /// symmetric with the other composition installs.
    pub async fn set_portal_delivery(
        &self,
        delivery: std::sync::Arc<dyn PortalDelivery>,
    ) -> Result<()> {
        self.portal_delivery.set(delivery);
        Ok(())
    }

    /// Install the F12.14 portal transport sink only when none is
    /// installed yet (the hub's lease path, code#1068): a sink a
    /// world already carries - its own composition's - is never
    /// displaced by a lease. Returns whether it installed.
    pub(crate) fn install_portal_delivery(
        &self,
        delivery: std::sync::Arc<dyn PortalDelivery>,
    ) -> bool {
        self.portal_delivery.install(delivery)
    }
}
