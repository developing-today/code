//! Sign a private group's existing editor operation format in memory.
//! Never create a plaintext document just to obtain a signed header.
//! The complete original frame is checked by SignedBatch before release.

use std::io::{Cursor, Read as _};

use anyhow::{Context as _, Result, ensure};
use ed25519_dalek::SigningKey;
use id_core::frames::MAX_FRAME_BYTES;
use id_core::hex::hex_encode;
use id_events::groups::Role;
use id_store::collab_graph::{Batch, Session, SignedBatch};
use p2panda_core::{Hash, Header};
use serde::{Deserialize as _, de::IgnoredAny};
use serde_json::{Value, json};

use super::Delivery;

/// The trusted editor supplies both independently verified tips. The
/// session cursor orders edits across authors. The author cursor spans
/// sessions on this document. A relay cannot invent either commitment.
#[derive(Clone, Copy, Default)]
pub struct Position<'a> {
    /// Last committed session batch, absent at session start.
    pub session: Option<&'a Batch>,
    /// Last committed author operation, absent on this author's first edit.
    pub author: Option<&'a Batch>,
}

fn array(input: &mut Cursor<&[u8]>) -> Result<u64> {
    let mut first = [0; 1];
    input.read_exact(&mut first)?;
    let mut size = [0; 4];
    match first[0] {
        n @ 0x90..=0x9f => return Ok(u64::from(n & 15)),
        0xdc => input.read_exact(&mut size[2..])?,
        0xdd => input.read_exact(&mut size)?,
        _ => anyhow::bail!("expected editor array"),
    }
    Ok(u64::from(u32::from_be_bytes(size)))
}

// Measure spans without re-encoding steps, which would change the lengths
// of non-minimal integers and could reorder map keys.
fn measure(bytes: &[u8]) -> Result<(u64, u64, u64)> {
    ensure!(bytes.len() <= MAX_FRAME_BYTES, "oversize editor frame");
    let mut input = Cursor::new(bytes);
    ensure!(array(&mut input)? == 4, "frame width");
    let tag = u8::deserialize(&mut rmp_serde::Deserializer::new(&mut input))?;
    let base = u64::deserialize(&mut rmp_serde::Deserializer::new(&mut input))?;
    let count = array(&mut input)?;
    ensure!(
        tag == 1 && (1..=1000).contains(&count),
        "expected editor steps"
    );
    let start = input.position();
    for _ in 0..count {
        IgnoredAny::deserialize(&mut rmp_serde::Deserializer::new(&mut input))?;
    }
    Ok((base, count, input.position() - start))
}

struct Links {
    sequence: u64,
    previous: Option<String>,
    seq_num: u32,
    backlink: Option<Hash>,
}

impl Position<'_> {
    fn links(
        self,
        opening: &Session,
        classification: &str,
        actor: [u8; 32],
        version: u64,
    ) -> Result<Links> {
        let (sequence, previous) = if let Some(last) = self.session {
            ensure!(
                last.doc == opening.doc
                    && last.host == opening.host
                    && last.session == opening.session
                    && last.classification == classification
                    && last.base_version.checked_add(last.steps) == Some(version)
                    && (last.author != hex_encode(&actor) || self.author == Some(last)),
                "stale document tip"
            );
            (
                last.sequence.checked_add(1).context("session limit")?,
                Some(last.operation.clone()),
            )
        } else {
            ensure!(opening.initial_version == version, "opening mismatch");
            (0, None)
        };
        let (seq_num, backlink) = if let Some(last) = self.author {
            ensure!(
                last.doc == opening.doc
                    && last.author == hex_encode(&actor)
                    && last.classification == classification
                    && (last.session != opening.session || last.sequence < sequence),
                "stale author tip"
            );
            let hash = super::super::super::super::parse_note_hash(&last.operation)
                .context("author link")?;
            (
                u32::try_from(last.author_sequence)?
                    .checked_add(1)
                    .context("author limit")?,
                Some(hash),
            )
        } else {
            (0, None)
        };
        Ok(Links {
            sequence,
            previous,
            seq_num,
            backlink,
        })
    }
}

impl super::Packet {
    /// Verify both the cross-author session order and the per-author
    /// sequence against independently retained tips, without body keys.
    pub fn audit_at(
        &self,
        require_encryption: bool,
        position: Position<'_>,
    ) -> Result<(&Session, &Batch)> {
        let (opening, batch) = self.audit(require_encryption)?;
        let links = position.links(
            opening,
            &batch.classification,
            super::author(batch)?,
            batch.base_version,
        )?;
        ensure!(
            batch.sequence == links.sequence
                && batch.previous_batch == links.previous
                && batch.author_sequence == u64::from(links.seq_num)
                && batch.backlink == links.backlink.map(|h| h.to_hex()),
            "wrong relay position"
        );
        Ok((opening, batch))
    }
}

impl Delivery<'_> {
    /// Sign an in-memory operation before encryption, verifying the two
    /// pinned tips and the original step frame. This does not commit it.
    pub fn sign(
        &self,
        signer: &SigningKey,
        position: Position<'_>,
        frame: &[u8],
    ) -> Result<SignedBatch> {
        let actor = signer.verifying_key().to_bytes();
        ensure!(
            self.audience
                .members
                .get(&actor)
                .is_some_and(|r| *r >= Role::Write),
            "document edit denied"
        );
        let (version, count, bytes) = measure(frame)?;
        let opening = self.opening;
        let Links {
            sequence,
            previous,
            seq_num,
            backlink,
        } = position.links(opening, self.classification, actor, version)?;
        let extension = json!({
            "schema":"id.collab.steps/v1", "doc":opening.doc, "classification":self.classification,
            "session":opening.session, "host":opening.host, "initialHead":opening.initial_head,
            "initialVersion":opening.initial_version, "sequence":sequence, "previousBatch":previous,
            "authority":self.authority, "baseVersion":version, "steps":count, "stepBytes":bytes,
            "encoding":"msgpack"
        });
        let author = p2panda_core::SigningKey::from_bytes(&signer.to_bytes());
        let header = Header::<Value>::builder()
            .seq_num(seq_num)
            .backlink(backlink)
            .body(frame)
            .build(&author, extension)
            .encode();
        let signed = SignedBatch {
            header,
            frame: frame.to_vec(),
        };
        signed.decode()?;
        Ok(signed)
    }
}
