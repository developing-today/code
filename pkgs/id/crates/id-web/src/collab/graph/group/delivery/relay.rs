//! Durable, keyless storage for opaque group operations. The authenticated
//! adapter supplies the signed group feed and the independent session and
//! author positions. The relay never accepts a plaintext editor frame or
//! a decryption session. An opaque receipt is not proof of a valid PM fold.
//! Endpoints must still call SignedGroup::receive and apply the editor frame.

use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use id_events::groups::Key;
use id_store::collab_graph::{Batch, Descriptor, DocumentConflict, Session};
use p2panda_core::Hash;
use redb::{
    Database, ReadableDatabase as _, ReadableTable as _, ReadableTableMetadata as _,
    TableDefinition,
};

use super::super::signed::{Live, SignedGroup};
use super::audit::{Admission, Evidence};
use super::{Delivery, Packet, Position};

const RECORDS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("encrypted_group_packets_v1");

/// A host-owned database for one group document. The byte budget bounds
/// retained wire bytes and conflicting signed headers. Exhaustion refuses
/// new records without eviction.
#[derive(Debug)]
pub struct OpaqueRelay {
    db: Database,
    doc: String,
    limit: u64,
}

fn session_id(opening: &Session) -> String {
    Hash::digest(opening.session.as_bytes()).to_hex()
}

fn slot(opening: &Session, seq: u64) -> String {
    format!("packet/{}/{seq}", session_id(opening))
}

fn next(position: Position<'_>) -> Result<u64> {
    match position.session {
        Some(previous) => previous.sequence.checked_add(1).context("session full"),
        None => Ok(0),
    }
}

impl OpaqueRelay {
    /// Create or reopen a dedicated private database at a trusted host path.
    /// Reusing a path for a different descriptor fails closed.
    pub fn open(path: impl AsRef<Path>, descriptor: &Descriptor, limit: u64) -> Result<Self> {
        ensure!(
            descriptor.owner.kind == "group" && limit > 0,
            "invalid relay configuration"
        );
        let doc = descriptor.id()?;
        let db = Database::create(path)?;
        let tx = db.begin_write()?;
        {
            let mut table = tx.open_table(RECORDS)?;
            if table.is_empty()? {
                table.insert("document", doc.as_bytes())?;
                table.insert("used", 0_u64.to_le_bytes().as_slice())?;
            } else {
                let stored = table.get("document")?.context("missing relay identity")?;
                ensure!(stored.value() == doc.as_bytes(), "wrong document");
            }
        }
        tx.commit()?;
        Ok(Self { db, doc, limit })
    }

    fn retain(
        &mut self,
        opening: &Session,
        position: Position<'_>,
        packet: &Packet,
        wire: &[u8],
    ) -> Result<()> {
        ensure!(opening.doc == self.doc, "wrong document");
        let batch = &packet.batch;
        let tx = self.db.begin_write()?;
        {
            let mut rows = tx.open_table(RECORDS)?;
            let key = slot(opening, batch.sequence);
            let author_key = format!("operation/{}/{}", batch.author, batch.author_sequence);
            let used = u64::from_le_bytes(
                rows.get("used")?
                    .context("missing relay charge")?
                    .value()
                    .try_into()?,
            );
            let charge = |size: usize| -> Result<u64> {
                let total = used
                    .checked_add(u64::try_from(size)?)
                    .context("relay capacity")?;
                ensure!(total <= self.limit, "relay capacity");
                Ok(total)
            };
            let occupied = rows.get(key.as_str())?.map(|item| item.value().to_vec());
            if occupied.as_deref() == Some(wire) {
                // An exact retry must retain the same author position.
                let recorded = rows
                    .get(author_key.as_str())?
                    .context("missing author position")?;
                ensure!(
                    recorded.value() == batch.operation.as_bytes(),
                    "wrong author position"
                );
                return Ok(());
            }
            if occupied.is_some() || rows.get(author_key.as_str())?.is_some() {
                // Preserve the conflicting signed commitment, never a
                // replacement body. This does not advance either frontier.
                let conflict = format!("conflict/{}", batch.operation);
                if rows.get(conflict.as_str())?.is_none() {
                    let total = charge(packet.header.len())?;
                    rows.insert(conflict.as_str(), packet.header.as_slice())?;
                    rows.insert("used", total.to_le_bytes().as_slice())?;
                }
                drop(rows);
                tx.commit()?;
                return Err(DocumentConflict { rebase_at: None }.into());
            }
            // Compare both persisted frontiers. A restarted session may
            // reset the session tip but never the per-document author tip.
            for (key, prior) in [
                (format!("session/{}", session_id(opening)), position.session),
                (format!("author/{}", batch.author), position.author),
            ] {
                let wanted = prior.map(rmp_serde::to_vec_named).transpose()?;
                let found = rows.get(key.as_str())?;
                ensure!(
                    found.as_ref().map(|v| v.value()) == wanted.as_deref(),
                    "stale relay tip"
                );
                drop(found);
                rows.insert(key.as_str(), rmp_serde::to_vec_named(batch)?.as_slice())?;
            }
            if let Some(last) = position.session {
                let prior = slot(opening, last.sequence);
                let stored = rows.get(prior.as_str())?.context("missing predecessor")?;
                let packet = Packet::decode(stored.value(), true)?;
                ensure!(
                    packet.opening == *opening && packet.batch == *last,
                    "opening changed"
                );
            }
            let total = charge(wire.len())?;
            rows.insert(key.as_str(), wire)?;
            rows.insert(author_key.as_str(), batch.operation.as_bytes())?;
            rows.insert("used", total.to_le_bytes().as_slice())?;
        }
        tx.commit()?;
        Ok(())
    }

    fn packet(&self, opening: &Session, position: Position<'_>) -> Result<Packet> {
        ensure!(opening.doc == self.doc, "wrong document");
        let tx = self.db.begin_read()?;
        let rows = tx.open_table(RECORDS)?;
        let key = slot(opening, next(position)?);
        let wire = rows.get(key.as_str())?.context("missing relay packet")?;
        let packet = Packet::decode(wire.value(), true)?;
        ensure!(packet.opening == *opening, "wrong opening");
        Ok(packet)
    }

    /// For a separately authorized auditor only. Return verified metadata,
    /// never the body. The caller pins historical authority and position;
    /// the database cannot select either to justify its own contents.
    pub fn audit(
        &self,
        evidence: Evidence<'_>,
        admission: Admission<'_>,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<Batch> {
        let packet = self.packet(admission.opening, admission.position)?;
        Ok(packet.audit_history(evidence, admission, cleared)?.clone())
    }
}

fn checked<'a>(
    delivery: &Delivery<'_>,
    live: Live<'_>,
    packet: &'a Packet,
) -> Result<(&'a Batch, Key)> {
    ensure!(delivery.encrypted(), "unavailable");
    let (opening, batch) = packet.audit_at(true, live.position)?;
    Ok((batch, delivery.writer(opening, batch)?))
}

impl SignedGroup<'_> {
    /// Admit a ciphertext from the authenticated writer only. The relay
    /// needs no device, signing key, plaintext, or group membership.
    pub fn retain_packet(
        &self,
        live: Live<'_>,
        relay: &mut OpaqueRelay,
        wire: &[u8],
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<Batch> {
        self.authorized(live, cleared, |delivery, _| {
            let packet = Packet::decode(wire, true)?;
            let (batch, author) = checked(&delivery, live, &packet)?;
            ensure!(author == live.actor, "wrong writer");
            relay.retain(live.opening, live.position, &packet, wire)?;
            Ok(batch.clone())
        })
    }

    /// Read the next encrypted packet only at the authorized live cursor.
    /// The endpoint rechecks membership and keys before exposing a frame.
    pub fn relay_packet(
        &self,
        live: Live<'_>,
        relay: &OpaqueRelay,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<Packet> {
        self.authorized(live, cleared, |delivery, _| {
            ensure!(
                delivery.encrypted() && delivery.audience().members.contains_key(&live.actor),
                "unavailable"
            );
            let packet = relay.packet(live.opening, live.position)?;
            checked(&delivery, live, &packet)?;
            Ok(packet)
        })
    }
}
