//! Command execution for the world actor: journal persistence,
//! entity transfer, delivery, and the program-request executors
//! (provider, forms, location, records, chat, schedules, portals),
//! plus moderation and caps reporting.
//! Extracted from `actor.rs` for the production-line guard (#10456;
//! split tracked in #8592): moves only, no behaviour change.

use super::*;

use crate::world_caps::{CapError, CapsReport, Decision, Request, Subscription};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeSet, HashMap};
use tokio::sync::oneshot;

mod admission;
mod delivery;
#[cfg(feature = "sandbox-exec")]
mod function_tick;
mod membership;
mod moderation;
mod portal;
mod requests;
#[cfg(test)]
mod socket_tests;

// Re-exported so `execution::DeliveryOutcome` paths keep working (#16255 slice 8).
pub(in crate::world::actor) use delivery::DeliveryOutcome;

/// Publish replicated journal lines only when at least one subscriber is
/// attached, avoiding unconditional JSON encoding on the write path
/// (#28258 item 2).
pub(super) fn publish_replication_appends(
    replication_sender: &broadcast::Sender<ReplicationUpdate>,
    header_version: u32,
    entries: &[JournalEntry],
    mut encode: impl FnMut(&JournalEntry) -> Vec<u8>,
) {
    if replication_sender.receiver_count() == 0 {
        return;
    }
    for entry in entries {
        let _ = replication_sender.send(ReplicationUpdate::Append {
            header_version,
            entry: encode(entry),
        });
    }
}

impl WorldActor {
    /// Recheck a participant's authority after program preparation and
    /// immediately before a retained event reaches the journal.
    pub(super) fn reauthorize_event(
        &self,
        token: &JoinCapability,
        required: WorldScopes,
        event: &WorldEvent,
    ) -> Result<()> {
        let participant = self.core.authorize(token, required)?;
        ensure!(
            participant == event.participant_id,
            "prepared event participant changed during admission"
        );
        Ok(())
    }

    /// Repeat the complete input validation at commit time, including the
    /// signed-move check when the client supplied a signed move.
    pub(super) fn reauthorize_input(
        &self,
        token: &JoinCapability,
        input: &[u8],
        signed_move: Option<&[u8]>,
        event: &WorldEvent,
    ) -> Result<()> {
        let checked = match signed_move {
            Some(bytes) => self
                .core
                .prepare_input_signed(token, input, bytes)
                .map(|(event, _)| event)?,
            None => self.core.prepare_input(token, input)?,
        };
        ensure!(
            checked == *event,
            "prepared world input changed during admission"
        );
        Ok(())
    }

    /// Repeat entity reference, scope, capability and input-bound validation
    /// at the commit boundary.
    pub(super) fn reauthorize_entity_input(
        &self,
        token: &JoinCapability,
        entity_ref: &str,
        input: &[u8],
        event: &WorldEvent,
    ) -> Result<()> {
        let checked = self.core.prepare_entity_input(token, entity_ref, input)?;
        ensure!(
            checked == *event,
            "prepared entity input changed during admission"
        );
        Ok(())
    }

    /// Fixed journal commit gate shared by append, batch and transaction
    /// paths. Validate the replay fence, actor state, write lease and
    /// prepared sequence before any append stamp or event is written.
    fn check_commit_gate(&self, entries: &[JournalEntry]) -> Result<()> {
        let mut next_sequence = self.core.sequence;
        for entry in entries {
            self.core
                .check_replay_barrier(entry)
                .map_err(anyhow::Error::new)?;
            if let JournalEntry::Committed { event } = entry {
                next_sequence = next_sequence
                    .checked_add(1)
                    .context("world sequence exhausted")?;
                ensure!(
                    event.sequence == next_sequence,
                    "prepared world event is stale"
                );
            }
        }
        ensure!(
            !self.read_only,
            "world is read-only (replica); local mutations are refused"
        );
        ensure!(
            !self.storage_failed,
            "world storage failed; the world is read-only"
        );
        let lease_control_only = !entries.is_empty()
            && entries.iter().all(|entry| {
                matches!(
                    entry,
                    JournalEntry::LeaseGranted { .. }
                        | JournalEntry::LeaseRenewed { .. }
                        | JournalEntry::LeaseHandedOff { .. }
                        | JournalEntry::LeaseRevoked { .. }
                        | JournalEntry::LeaseWriteRejected { .. }
                )
            });
        if !lease_control_only {
            self.check_do_lease()?;
        }
        Ok(())
    }

    /// Durably record `entry`, or turn the world read-only.
    pub(super) fn persist(&mut self, entry: JournalEntry) -> Result<()> {
        self.check_commit_gate(std::slice::from_ref(&entry))?;
        let world_id = self.core.world_id().to_owned();
        let replication_sender = self.replication_sender.clone();
        if let Some(journal) = self.journal.as_mut() {
            // The append includes its fsync, so this is the full durable
            // cost of the entry (F11.7 journal append + fsync latency).
            let started = std::time::Instant::now();
            let version_before = journal.replication_header_version();
            // Every mutation append carries the append funnel's stamp
            // (#13938 item 1): writer, epoch and operation ID from the
            // write lease in force, journaled immediately ahead of the
            // entry it covers. Passing both in one `append_batch` call
            // avoids a second sequential `sync_data` (#28258 item 1);
            // on per-entry fallback or a crash mid-write a trailing
            // stamp is still tolerated by replay. A failed batch fails
            // the world read-only exactly as before, and the stamp
            // sequence is only advanced once the batch is durable, so a
            // retry after restart re-derives the same sequence from the
            // journal.
            let stamp = self.core.append_stamp();
            let stamped = [stamp, entry];
            if let Err(error) = journal.append_batch(&stamped) {
                self.storage_failed = true;
                tracing::error!("world journal append failed: {error:#}");
                if version_before != journal.replication_header_version() {
                    let _ = replication_sender.send(ReplicationUpdate::ResetFailed);
                }
                return Err(error.context("world storage failed; the world is read-only"));
            }
            let [stamp, entry] = &stamped;
            self.core.note_append_stamp(stamp);
            self.metrics.record_journal_append(started.elapsed());
            // Write locality (#2275): an entity-addressed input is a
            // region-scoped write, so it lands in the locality table
            // under its entity reference.
            if let JournalEntry::Committed { event } | JournalEntry::System { event } = entry {
                if let WorldEventKind::EntityInput { entity_ref, .. } = &event.kind {
                    self.metrics.record_write_locality(entity_ref);
                }
            }
            if let Some(header_version) = journal.replication_header_version() {
                if version_before != Some(header_version) {
                    let update = journal
                        .replication_snapshot_source()
                        .map(ReplicationUpdate::Reset)
                        .unwrap_or_else(|error| {
                            tracing::error!(
                                "world {world_id}: replication reset snapshot failed: {error:#}"
                            );
                            ReplicationUpdate::ResetFailed
                        });
                    let _ = replication_sender.send(update);
                } else {
                    publish_replication_appends(
                        &replication_sender,
                        header_version,
                        &stamped,
                        journal_entry_line,
                    );
                }
            }
        }
        Ok(())
    }

    /// Durably record a batch of entries with one journal sync (group
    /// commit, #8239), or turn the world read-only. Replication feed
    /// semantics mirror `persist`: a header version change resets the
    /// feed from a snapshot; otherwise each entry is appended to the
    /// feed in order.
    pub(super) fn persist_batch(&mut self, entries: &[JournalEntry]) -> Result<()> {
        self.check_commit_gate(entries)?;
        let world_id = self.core.world_id().to_owned();
        let replication_sender = self.replication_sender.clone();
        if let Some(journal) = self.journal.as_mut() {
            let started = std::time::Instant::now();
            let version_before = journal.replication_header_version();
            // One stamp covers the whole batch (#13938 item 1): the
            // batch is one append operation at the funnel, admitted
            // under the lease in force, so it carries one operation
            // ID. The stamp rides inside the batch, so the batch's
            // single sync covers it too.
            let stamp = self.core.append_stamp();
            let mut stamped: Vec<JournalEntry> = Vec::with_capacity(entries.len() + 1);
            stamped.push(stamp.clone());
            stamped.extend_from_slice(entries);
            if let Err(error) = journal.append_batch(&stamped) {
                self.storage_failed = true;
                tracing::error!("world journal batch append failed: {error:#}");
                if version_before != journal.replication_header_version() {
                    let _ = replication_sender.send(ReplicationUpdate::ResetFailed);
                }
                return Err(error.context("world storage failed; the world is read-only"));
            }
            self.core.note_append_stamp(&stamp);
            self.metrics.record_journal_append(started.elapsed());
            if let Some(header_version) = journal.replication_header_version() {
                if version_before != Some(header_version) {
                    let update = journal
                        .replication_snapshot_source()
                        .map(ReplicationUpdate::Reset)
                        .unwrap_or_else(|error| {
                            tracing::error!(
                                "world {world_id}: replication reset snapshot failed: {error:#}"
                            );
                            ReplicationUpdate::ResetFailed
                        });
                    let _ = replication_sender.send(update);
                } else {
                    for entry in &stamped {
                        let _ = replication_sender.send(ReplicationUpdate::Append {
                            header_version,
                            entry: journal_entry_line(entry),
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// Handle a drained batch of unsigned Inputs as one group commit
    /// (#8239). Staging runs in queue order - prepare at an explicit
    /// sequence with staged-spend accounting, then the program's update,
    /// exactly as the single-Input path orders them - and stops at the
    /// first failure: the staged prefix is persisted with one sync and
    /// committed in order, the failing input is answered with the error
    /// the single path would have produced for it, and every input after
    /// it goes through the ordinary single-command path untouched, so
    /// later inputs see exactly today's semantics (a program the batch
    /// marked unhealthy refuses them as unavailable, and so on).
    pub(crate) async fn handle_input_batch(&mut self, batch: Vec<WorldCommand>) {
        type InputParts = (
            JoinCapability,
            Vec<u8>,
            Option<SessionId>,
            Option<String>,
            Option<serde_json::Value>,
            oneshot::Sender<Result<WorldEvent>>,
        );
        let mut items: std::collections::VecDeque<InputParts> = batch
            .into_iter()
            .filter_map(|command| match command {
                WorldCommand::Input {
                    token,
                    input,
                    session_id,
                    caller_account,
                    device_input,
                    signed_move: None,
                    reply,
                } => Some((
                    token,
                    input,
                    session_id,
                    caller_account,
                    device_input,
                    reply,
                )),
                // The run loop only drains unsigned Inputs into a batch.
                _ => None,
            })
            .collect();
        if let Err(error) = self.check_writable() {
            let message = format!("{error:#}");
            for (_, _, _, _, _, reply) in items {
                let _ = reply.send(Err(anyhow::anyhow!(message.clone())));
            }
            return;
        }
        struct Staged {
            token: JoinCapability,
            input: Vec<u8>,
            candidate: WorldEvent,
            records: Option<Records>,
            reply: oneshot::Sender<Result<WorldEvent>>,
        }
        let mut staged: Vec<Staged> = Vec::new();
        let mut staged_spends: HashMap<u64, u32> = HashMap::new();
        let mut failed: Option<(oneshot::Sender<Result<WorldEvent>>, anyhow::Error)> = None;
        while let Some((token, input, session_id, caller_account, device_input, reply)) =
            items.pop_front()
        {
            let sequence = self.core.sequence + staged.len() as u64 + 1;
            let candidate =
                match self
                    .core
                    .prepare_input_staged(&token, &input, sequence, &staged_spends)
                {
                    Ok(candidate) => candidate,
                    Err(error) => {
                        failed = Some((reply, error));
                        break;
                    }
                };
            if self.storage_failed {
                failed = Some((
                    reply,
                    anyhow::anyhow!("world storage failed; the world is read-only"),
                ));
                break;
            }
            if !self.program_healthy {
                failed = Some((
                    reply,
                    anyhow::anyhow!("world program is unavailable after a previous failure"),
                ));
                break;
            }
            self.acting = Some(candidate.participant_id);
            self.acting_session = session_id;
            self.acting_account = caller_account;
            self.acting_device_input = device_input;
            match self.update_for_caller(&candidate) {
                Ok(records) => {
                    self.core
                        .note_staged_spend(candidate.participant_id, &mut staged_spends);
                    staged.push(Staged {
                        token,
                        input,
                        candidate,
                        records,
                        reply,
                    });
                }
                Err(error) => {
                    if super::is_fuel_rate_refusal(&error) {
                        // Recoverable admission refusal (#1067): the
                        // program never ran and stays healthy, so the
                        // failing input is answered with the refusal and
                        // the inputs after it go through the single
                        // path, where the same refusal — not an
                        // unavailable program — answers them too.
                        failed = Some((
                            reply,
                            error.context("world program refused input at its fuel rate"),
                        ));
                    } else {
                        self.program_healthy = false;
                        failed = Some((reply, error.context("world program rejected input")));
                    }
                    break;
                }
            }
        }
        if !staged.is_empty() {
            let entries: Vec<JournalEntry> = staged
                .iter()
                .map(|staged| JournalEntry::Committed {
                    event: staged.candidate.clone(),
                })
                .collect();
            let mut staged_spends = HashMap::new();
            let reauthorized = staged.iter().try_for_each(|staged| {
                let checked = self.core.prepare_input_staged(
                    &staged.token,
                    &staged.input,
                    staged.candidate.sequence,
                    &staged_spends,
                )?;
                ensure!(
                    checked == staged.candidate,
                    "prepared world input changed during admission"
                );
                self.core
                    .note_staged_spend(staged.candidate.participant_id, &mut staged_spends);
                Ok(())
            });
            if reauthorized.is_err() {
                // The staged prefix has already run through the program;
                // don't serve that uncommitted state after policy changed.
                self.program_healthy = false;
            }
            match reauthorized.and_then(|()| self.persist_batch(&entries)) {
                Ok(()) => {
                    for staged in staged {
                        match self.core.commit_prepared(staged.candidate) {
                            Ok(event) => {
                                let records = staged.records.unwrap_or_default();
                                self.republished(records, event.sequence);
                                let _ = self.event_sender.send(event.clone());
                                let _ = staged.reply.send(Ok(event));
                            }
                            Err(error) => {
                                let _ = staged.reply.send(Err(error));
                            }
                        }
                    }
                }
                Err(error) => {
                    // The staged prefix ran through the program but was not
                    // committed, regardless of whether admission or journal
                    // persistence refused it.
                    self.program_healthy = false;
                    if self.storage_failed {
                        // persist_batch has marked storage failed; no staged
                        // input may be acknowledged. The first reply carries
                        // the append error itself, the rest the storage state
                        // every later command will also see.
                        let mut replies = staged.into_iter();
                        if let Some(first) = replies.next() {
                            let _ = first.reply.send(Err(error));
                        }
                        for staged in replies {
                            let _ = staged.reply.send(Err(anyhow::anyhow!(
                                "world storage failed; the world is read-only"
                            )));
                        }
                    } else {
                        // A batch is one admission transaction: if any
                        // staged participant is no longer authorized, none
                        // of its prepared events may reach the journal.
                        let message = format!("{error:#}");
                        for staged in staged {
                            let _ = staged.reply.send(Err(anyhow::anyhow!(message.clone())));
                        }
                    }
                }
            }
        }
        if let Some((reply, error)) = failed {
            let _ = reply.send(Err(error));
        }
        // Whatever the batch did not stage goes through the single-command
        // path, in order, with its semantics untouched.
        for (token, input, session_id, caller_account, device_input, reply) in items {
            self.handle(WorldCommand::Input {
                token,
                input,
                session_id,
                caller_account,
                device_input,
                signed_move: None,
                reply,
            })
            .await;
        }
    }

    /// Durably record related entries as one transaction, or turn the world
    /// read-only. Builder install events and their audit attribution must never
    /// be split across a crash.
    pub(super) fn persist_transaction(&mut self, entries: &[JournalEntry]) -> Result<()> {
        self.check_commit_gate(entries)?;
        if let Some(journal) = self.journal.as_mut() {
            let started = std::time::Instant::now();
            // The transaction is one append operation at the funnel:
            // its stamp rides inside the transaction, so the pair is
            // still all-or-nothing (#13938 item 1).
            let stamp = self.core.append_stamp();
            let mut stamped: Vec<JournalEntry> = Vec::with_capacity(entries.len() + 1);
            stamped.push(stamp.clone());
            stamped.extend_from_slice(entries);
            if let Err(error) = journal.append_transaction(&stamped) {
                self.storage_failed = true;
                tracing::error!("world journal transaction failed: {error:#}");
                return Err(error.context("world storage failed; the world is read-only"));
            }
            self.core.note_append_stamp(&stamp);
            self.metrics.record_journal_append(started.elapsed());
        }
        Ok(())
    }

    pub(super) fn export_entity(
        &mut self,
        dispatch: crate::world::ExportDispatchPermit,
    ) -> Result<HandoffTransferState> {
        let crate::world::ExportDispatchPermit {
            handoff_id,
            entity_ref,
            source_region,
            target_region,
            prior_owner_epoch,
        } = dispatch;
        self.check_storage()?;
        ensure!(self.program_healthy, "world program is unavailable");
        ensure!(
            self.journal.is_some(),
            "entity export requires a durable world journal"
        );
        ensure!(
            self.core.limits.region_sharded,
            "entity export requires a region-sharded world"
        );
        ensure!(
            handoff_id.len() == 32 && handoff_id.bytes().all(|b| b.is_ascii_hexdigit()),
            "handoff ID must be 128-bit hexadecimal"
        );
        core::validate_entity_ref(&entity_ref)?;
        for (name, value) in [
            ("source region", source_region.as_str()),
            ("target region", target_region.as_str()),
        ] {
            ensure!(!value.trim().is_empty(), "{name} must not be empty");
            ensure!(value.len() <= 256, "{name} exceeds 256 bytes");
            ensure!(
                !value.chars().any(char::is_control),
                "{name} contains a control character"
            );
        }
        ensure!(
            source_region != target_region,
            "source and target regions match"
        );
        let program_module_hash = self
            .core
            .active_module_hash
            .clone()
            .context("world has no installed program for entity export")?;
        // Exact-retry recovery: if this export already committed (its reply
        // was lost, or the actor restarted and replayed it), return the
        // stored receipt instead of preparing a duplicate the core would
        // refuse. A stored export whose fields differ from the request is
        // not a retry — it falls through and validate_entity_export
        // rejects the conflicting handoff ID / entity.
        if let Some(existing) = self.core.handoff_transfers.iter().find(|transfer| {
            transfer.direction == HandoffDirection::Export && transfer.handoff_id == handoff_id
        }) && existing.entity_ref == entity_ref
            && existing.source_region == source_region
            && existing.target_region == target_region
            && existing.prior_owner_epoch == prior_owner_epoch
            && existing.program_module_hash == program_module_hash
        {
            ensure!(
                !self.transfer_replay_pending(HandoffDirection::Export, &handoff_id),
                "entity export {handoff_id:?} is durably recorded but has not been applied; replay required"
            );
            return Ok(existing.clone());
        }
        let request = EntityTransferRequest::Export {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            prior_owner_epoch,
            program_module_hash: program_module_hash.clone(),
        };
        let EntityTransferPlan::Export {
            payload_schema,
            payload,
            app_event,
        } = self.program.prepare_entity_transfer(&request)?
        else {
            bail!("world program returned an import plan for an export request");
        };
        ensure!(
            !payload_schema.trim().is_empty() && payload_schema.len() <= 128,
            "entity transfer payload schema must be 1..=128 bytes"
        );
        ensure!(
            !payload_schema.chars().any(char::is_control),
            "entity transfer payload schema contains a control character"
        );
        ensure!(
            payload.len() <= MAX_ENTITY_TRANSFER_PAYLOAD_BYTES,
            "entity transfer payload exceeds {MAX_ENTITY_TRANSFER_PAYLOAD_BYTES} bytes"
        );
        let payload_digest = hex_encode(blake3::hash(&payload).as_bytes());
        let event_text = serde_json::json!({
            "protocol": "world.entity-transfer.v1",
            "direction": "export",
            "handoff_id": handoff_id,
            "entity_ref": entity_ref,
            "source_region": source_region,
            "target_region": target_region,
            "prior_owner_epoch": prior_owner_epoch,
            "module_hash": program_module_hash,
            "payload_schema": payload_schema,
            "payload_digest": payload_digest,
            "app_event": app_event,
        })
        .to_string();
        ensure!(
            event_text.len() <= crate::world_caps::MAX_EVENT_BYTES,
            "entity transfer event exceeds {} bytes",
            crate::world_caps::MAX_EVENT_BYTES
        );
        let source_event = WorldEvent {
            sequence: 0,
            participant_id: 0,
            kind: WorldEventKind::System { event: event_text },
        };
        let transfer = HandoffTransferState {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            direction: HandoffDirection::Export,
            prior_owner_epoch,
            new_owner_epoch: None,
            program_module_hash: program_module_hash.clone(),
            payload_schema: payload_schema.clone(),
            payload_digest: payload_digest.clone(),
            payload: Some(payload.clone()),
            event: source_event.clone(),
        };
        self.core.validate_entity_export(&transfer)?;

        // The durable entry is the source-side fence. Install it before
        // applying the prepared event so no subsequent command can mutate
        // this entity, even when the program rejects the post-append update.
        self.persist(JournalEntry::EntityExported {
            handoff_id,
            entity_ref,
            source_region,
            target_region,
            prior_owner_epoch,
            source_event: source_event.clone(),
            payload_schema,
            program_module_hash,
            payload,
            payload_digest,
        })?;
        self.core.record_entity_export(transfer.clone());
        if let Err(error) = self.program.update(&source_event) {
            self.pending_transfer_replays.push(transfer);
            self.program_healthy = false;
            tracing::error!("world program rejected a durable entity export: {error:#}");
            return Err(
                error.context("world program rejected a durable entity export; replay required")
            );
        }
        let records = match program_records(self.program.as_mut()) {
            Ok(records) => records.unwrap_or_default(),
            Err(error) => {
                self.program_healthy = false;
                tracing::error!("world program records failed after entity export: {error:#}");
                return Err(error.context(
                    "world program failed after a durable entity export; replay required",
                ));
            }
        };
        self.republished(records, self.core.sequence);
        let _ = self.view_changed.send(self.core.sequence);
        Ok(transfer)
    }

    /// Whether a durably recorded transfer is still waiting for a program
    /// to apply it (#3902): while it is, its stored receipt is withheld
    /// from exact retries instead of being acknowledged.
    pub(super) fn transfer_replay_pending(
        &self,
        direction: HandoffDirection,
        handoff_id: &str,
    ) -> bool {
        self.pending_transfer_replays
            .iter()
            .any(|pending| pending.direction == direction && pending.handoff_id == handoff_id)
    }

    pub(super) fn import_entity(
        &mut self,
        handoff_id: String,
        entity_ref: String,
        source_region: String,
        target_region: String,
        prior_owner_epoch: u64,
        program_module_hash: String,
        payload_schema: String,
        payload: Vec<u8>,
        payload_digest: String,
    ) -> Result<HandoffTransferState> {
        self.check_storage()?;
        ensure!(self.program_healthy, "world program is unavailable");
        ensure!(
            self.journal.is_some(),
            "entity import requires a durable world journal"
        );
        ensure!(
            self.core.limits.region_sharded,
            "entity import requires a region-sharded world"
        );
        ensure!(
            handoff_id.len() == 32 && handoff_id.bytes().all(|b| b.is_ascii_hexdigit()),
            "handoff ID must be 128-bit hexadecimal"
        );
        core::validate_entity_ref(&entity_ref)?;
        for (name, value) in [
            ("source region", source_region.as_str()),
            ("target region", target_region.as_str()),
        ] {
            ensure!(!value.trim().is_empty(), "{name} must not be empty");
            ensure!(value.len() <= 256, "{name} exceeds 256 bytes");
            ensure!(
                !value.chars().any(char::is_control),
                "{name} contains a control character"
            );
        }
        ensure!(
            source_region != target_region,
            "source and target regions match"
        );
        // Validate the envelope before any mutation (design #2818 \§3):
        // the module hash and payload schema must be ones this destination
        // runs, and the payload must hash to the digest the source recorded.
        let active_module_hash = self
            .core
            .active_module_hash
            .clone()
            .context("world has no installed program for entity import")?;
        ensure!(
            program_module_hash == active_module_hash,
            "entity import program module hash does not match the destination program"
        );
        ensure!(
            !payload_schema.trim().is_empty() && payload_schema.len() <= 128,
            "entity transfer payload schema must be 1..=128 bytes"
        );
        ensure!(
            !payload_schema.chars().any(char::is_control),
            "entity transfer payload schema contains a control character"
        );
        ensure!(
            payload.len() <= MAX_ENTITY_TRANSFER_PAYLOAD_BYTES,
            "entity transfer payload exceeds {MAX_ENTITY_TRANSFER_PAYLOAD_BYTES} bytes"
        );
        ensure!(
            payload_digest == hex_encode(blake3::hash(&payload).as_bytes()),
            "entity transfer payload digest does not match"
        );
        let new_owner_epoch = prior_owner_epoch
            .checked_add(1)
            .context("entity import owner epoch overflow")?;
        // Exact-retry recovery: if this import already committed (its reply
        // was lost, or the actor restarted and replayed it), return the
        // stored receipt instead of applying the entity twice. A stored
        // import whose fields differ from the request is not a retry \— it
        // falls through and validate_entity_import rejects the conflicting
        // handoff ID / entity, failing closed, never overwriting.
        if let Some(existing) = self.core.handoff_transfers.iter().find(|transfer| {
            transfer.direction == HandoffDirection::Import && transfer.handoff_id == handoff_id
        }) && existing.entity_ref == entity_ref
            && existing.source_region == source_region
            && existing.target_region == target_region
            && existing.prior_owner_epoch == prior_owner_epoch
            && existing.new_owner_epoch == Some(new_owner_epoch)
            && existing.program_module_hash == program_module_hash
            && existing.payload_schema == payload_schema
            && existing.payload_digest == payload_digest
        {
            ensure!(
                !self.transfer_replay_pending(HandoffDirection::Import, &handoff_id),
                "entity import {handoff_id:?} is durably recorded but has not been applied; replay required"
            );
            return Ok(existing.clone());
        }
        let request = EntityTransferRequest::Import {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            prior_owner_epoch,
            program_module_hash: program_module_hash.clone(),
            payload_schema: payload_schema.clone(),
            payload: payload.clone(),
            payload_digest: payload_digest.clone(),
        };
        let EntityTransferPlan::Import { app_event } =
            self.program.prepare_entity_transfer(&request)?
        else {
            bail!("world program returned an export plan for an import request");
        };
        let event_text = serde_json::json!({
            "protocol": "world.entity-transfer.v1",
            "direction": "import",
            "handoff_id": handoff_id,
            "entity_ref": entity_ref,
            "source_region": source_region,
            "target_region": target_region,
            "prior_owner_epoch": prior_owner_epoch,
            "new_owner_epoch": new_owner_epoch,
            "module_hash": program_module_hash,
            "payload_schema": payload_schema,
            "payload_digest": payload_digest,
            "payload_hex": hex_encode(&payload),
            "app_event": app_event,
        })
        .to_string();
        ensure!(
            event_text.len() <= crate::world_caps::MAX_EVENT_BYTES,
            "entity transfer event exceeds {} bytes",
            crate::world_caps::MAX_EVENT_BYTES
        );
        let destination_event = WorldEvent {
            sequence: 0,
            participant_id: 0,
            kind: WorldEventKind::System { event: event_text },
        };
        let transfer = HandoffTransferState {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            direction: HandoffDirection::Import,
            prior_owner_epoch,
            new_owner_epoch: Some(new_owner_epoch),
            program_module_hash: program_module_hash.clone(),
            payload_schema: payload_schema.clone(),
            payload_digest: payload_digest.clone(),
            payload: None,
            event: destination_event.clone(),
        };
        self.core.validate_entity_import(&transfer)?;

        // Persist-before-apply: the durable entry is the import receipt.
        // Record it in the dedupe ledger before applying the prepared
        // event, so a retry after a crash observes the receipt instead of
        // applying the entity twice. The receipt is returned only after
        // the program applies the event; a post-append failure withholds
        // it and recovery replays the durable entry.
        self.persist(JournalEntry::EntityImported {
            handoff_id,
            entity_ref,
            source_region,
            target_region,
            prior_owner_epoch,
            new_owner_epoch,
            program_module_hash,
            payload_schema,
            payload_digest,
            destination_event: destination_event.clone(),
        })?;
        self.core.record_entity_import(transfer.clone());
        if let Err(error) = self.program.update(&destination_event) {
            self.pending_transfer_replays.push(transfer);
            self.program_healthy = false;
            tracing::error!("world program rejected a durable entity import: {error:#}");
            return Err(
                error.context("world program rejected a durable entity import; replay required")
            );
        }
        let records = match program_records(self.program.as_mut()) {
            Ok(records) => records.unwrap_or_default(),
            Err(error) => {
                self.program_healthy = false;
                tracing::error!("world program records failed after entity import: {error:#}");
                return Err(error.context(
                    "world program failed after a durable entity import; replay required",
                ));
            }
        };
        self.republished(records, self.core.sequence);
        let _ = self.view_changed.send(self.core.sequence);
        Ok(transfer)
    }

    /// Publish freshly recomputed records. Participant events push their own
    /// view frame right after the event; host events signal the views watch.
    pub(super) fn republished(&mut self, records: Records, sequence: u64) {
        publish_records(&self.records_sender, sequence, records);
    }
}
