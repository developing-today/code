//! Player-signed move capture for world games (#2814).
//!
//! The attestation design (#2037, synthesis #2039) rests on move evidence
//! being **player-signed**: a witness replays both players' signed move
//! logs, and a rewritten move history collapses via the event store's fork
//! proofs. The world path used to journal only host-committed events —
//! `WorldEvent` carries a host sequence and a server-assigned participant
//! id, with no signature and no chain link — so the signed chains the
//! event store already verifies ([`crate::chain`]) were not what game
//! moves were.
//!
//! Design (recorded on issue #2814, 2026-11-01, lane F): the player signs
//! each move with [`chain::sign`] under their own key **before**
//! submitting it; the world verifies at the input seam and cross-references
//! the signed event in its accepted-move records. Actor-side signing was
//! rejected: the actor holds no player keys, and a host-held key would
//! make the signature prove the host, not the player — exactly the gap
//! Codex flagged on PR #2805.
//!
//! A signed move is a chain event of kind [`MOVE_KIND`] whose extension
//! group names the world ([`world_group`]) and whose body is exactly the
//! submitted input bytes, so the header's payload hash commits to the
//! move. Verification checks, in order: canonical decode and signature
//! ([`chain::decode`]), kind, world group, author equals the participant's
//! bound key, sequence equals the author's next expected sequence, and
//! backlink equals the author's current frontier. Two distinct signed
//! events at one author sequence are therefore both valid chain events
//! whose conflict the event store's existing ingest rules turn into a
//! fork proof; neither is ever accepted here as the author's next move
//! once the other has been.
//!
//! Scope of this first pass: plain [`WorldEventKind::Input`] moves only,
//! with the binding and the accepted-move records held by
//! [`WorldCore`](super::WorldCore) at runtime. Since #4346 the binding
//! and the accepted records are journaled (`JournalEntry::AuthorKeyBound`
//! / `JournalEntry::SignedMoveAccepted`) and restored by journal replay
//! with chain re-verification, so signed play survives a restart without
//! re-anchoring; the accepted bytes reach the event store through
//! `WorldCore::ingest_signed_moves`. Entity-addressed input
//! (`WorldEventKind::EntityInput`, #3870) is out of scope here.
//!
//! [`WorldEventKind::Input`]: super::WorldEventKind::Input

use anyhow::{Result, ensure};
use p2panda_core::{Hash, SigningKey};

use crate::chain::{self, ChainExt, Event};

/// The chain event kind every signed world move carries.
pub const MOVE_KIND: &str = "world.move";

/// Ensure a signed move carries no extraneous chain-control extensions beyond
/// `kind` and `group`, matching [`sign_move`].
fn verify_clean_move_extensions(ext: &ChainExt) -> Result<()> {
    ensure!(
        ext.after.is_empty()
            && ext.tag.is_none()
            && ext.document.is_none()
            && ext.removes.is_none()
            && ext.note.is_none()
            && ext.link.is_none()
            && ext.checkpoint.is_none()
            && ext.rotation.is_none()
            && ext.chat.is_none()
            && ext.anchor.is_none()
            && ext.thread.is_none(),
        "signed move carries unexpected chain extension fields"
    );
    Ok(())
}

/// The chain group naming the world a move belongs to: the BLAKE3 digest
/// of the world id, so a move event names its world inside its signed
/// extension and cannot be replayed as a move in another world.
#[must_use]
pub fn world_group(world_id: &str) -> Hash {
    Hash::digest(world_id.as_bytes())
}

/// Sign one move with the player's own key.
///
/// `seq_num` counts the author's signed moves from 0; sequence 0 takes no
/// backlink, and every later sequence names the author's previous signed
/// move's event id. The event body is exactly `input`, so the signed
/// header commits to the submitted bytes.
///
/// # Errors
///
/// Returns [`chain::ChainError::BlankWorldId`] if `world_id` is empty or
/// whitespace-only and [`chain::ChainError::EmptyInput`] if `input` is
/// empty, the same domain a world accepts (`WorldCore::new` and
/// `prepare_input_signed`), so no move is signed that no world can accept.
/// Returns the chain error if the sequence/backlink pair is inconsistent.
pub fn sign_move(
    key: &SigningKey,
    world_id: &str,
    seq_num: u32,
    backlink: Option<Hash>,
    input: &[u8],
) -> Result<Event, chain::ChainError> {
    if world_id.trim().is_empty() {
        return Err(chain::ChainError::BlankWorldId);
    }
    if input.is_empty() {
        return Err(chain::ChainError::EmptyInput);
    }
    chain::sign(
        key,
        seq_num,
        backlink,
        Some(input),
        ChainExt {
            kind: MOVE_KIND.to_owned(),
            group: Some(world_group(world_id)),
            after: Vec::new(),
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,

            chat: None,
            anchor: None,
            thread: None,
        },
    )
}

/// One accepted signed move, cross-referenced both ways: the world
/// sequence it committed as, and the chain position (author, author
/// sequence, event id) it occupies in the author's signed chain. The
/// signed bytes are kept with the record so an attestation witness can
/// ingest them into the event store without further capture work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedMoveRecord {
    /// Host world sequence of the committed input event.
    pub world_sequence: u64,
    /// Server-assigned participant that submitted the move.
    pub participant_id: u64,
    /// The author's verifying key bytes, as bound to the participant.
    pub author: [u8; 32],
    /// The move's sequence in the author's own chain.
    pub author_seq: u32,
    /// The signed event's id (BLAKE3 over its encoded header).
    pub event_id: Hash,
    /// The signed event's encoded header bytes.
    pub bytes: Vec<u8>,
}

/// One author's expected chain position: the next sequence a signed move
/// must carry, and the event id it must name as its backlink.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoveChain {
    next_seq: u32,
    frontier: Option<Hash>,
}

impl MoveChain {
    /// A fresh chain position: sequence 0, no frontier.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The sequence the author's next signed move must carry.
    #[must_use]
    pub fn next_seq(&self) -> u32 {
        self.next_seq
    }

    /// The event id the author's next signed move must name as backlink.
    #[must_use]
    pub fn frontier(&self) -> Option<Hash> {
        self.frontier
    }

    /// Verify `bytes` as `author`'s next signed move in `world_id`,
    /// committing to exactly `input`. Does not advance the chain: the
    /// move is only the author's next move once the world commits it
    /// (see [`MoveChain::accept`]).
    ///
    /// # Errors
    ///
    /// Refuses bytes that do not decode as a signed chain event, a kind
    /// or world group other than a move in this world, an author other
    /// than the bound key, a sequence or backlink other than the expected
    /// next position, or a payload hash that does not commit to `input`
    /// (a tampered or substituted move).
    pub fn verify(
        &self,
        bytes: &[u8],
        world_id: &str,
        input: &[u8],
        author: &[u8; 32],
    ) -> Result<Event> {
        // #6447, defense in depth for the witness-replay path (#4346):
        // the same acceptance domain sign_move refuses to sign. A move
        // for a blank world verifies against that same blank ID, yet no
        // WorldCore can ever bear it; an empty input can never commit.
        // Neither arises from a constructed world, whose constructor
        // and input seam refuse both before verify is reached.
        ensure!(!world_id.trim().is_empty(), "world ID must not be empty");
        ensure!(!input.is_empty(), "world input must not be empty");
        let event = chain::decode(bytes)
            .map_err(|err| anyhow::anyhow!("signed move does not decode: {err}"))?;
        ensure!(
            event.header.extensions.kind == MOVE_KIND,
            "signed move has kind {:?}, not {MOVE_KIND:?}",
            event.header.extensions.kind
        );
        ensure!(
            event.header.extensions.group == Some(world_group(world_id)),
            "signed move names another world"
        );
        verify_clean_move_extensions(&event.header.extensions)?;
        ensure!(
            event.header.verifying_key.as_bytes() == author,
            "signed move author is not the participant's bound key"
        );
        ensure!(
            event.header.seq_num == self.next_seq,
            "signed move sequence {} is not the expected {}",
            event.header.seq_num,
            self.next_seq
        );
        ensure!(
            event.header.backlink == self.frontier,
            "signed move backlink does not name the author's current frontier"
        );
        ensure!(
            event.header.payload_hash == Some(Hash::digest(input)),
            "signed move does not commit to the submitted input bytes"
        );
        Ok(event)
    }

    /// Verify `bytes` as `author`'s next signed move during journal
    /// replay (#4346): every [`MoveChain::verify`] check except the
    /// payload commitment, which replay cannot recompute when the
    /// committed input event has aged out of the journal's retained
    /// window under compaction. The signature, kind, world group,
    /// author, sequence, and backlink are all still verified, and the
    /// caller cross-references the committed input event whenever it
    /// is retained. The payload commitment itself was verified at
    /// acceptance time, before the move was journaled.
    ///
    /// # Errors
    ///
    /// As [`MoveChain::verify`], minus the payload-commitment refusal.
    pub fn verify_journaled(
        &self,
        bytes: &[u8],
        world_id: &str,
        author: &[u8; 32],
    ) -> Result<Event> {
        ensure!(!world_id.trim().is_empty(), "world ID must not be empty");
        let event = chain::decode(bytes)
            .map_err(|err| anyhow::anyhow!("signed move does not decode: {err}"))?;
        ensure!(
            event.header.extensions.kind == MOVE_KIND,
            "signed move has kind {:?}, not {MOVE_KIND:?}",
            event.header.extensions.kind
        );
        ensure!(
            event.header.extensions.group == Some(world_group(world_id)),
            "signed move names another world"
        );
        verify_clean_move_extensions(&event.header.extensions)?;
        ensure!(
            event.header.verifying_key.as_bytes() == author,
            "signed move author is not the participant's bound key"
        );
        ensure!(
            event.header.seq_num == self.next_seq,
            "signed move sequence {} is not the expected {}",
            event.header.seq_num,
            self.next_seq
        );
        ensure!(
            event.header.backlink == self.frontier,
            "signed move backlink does not name the author's current frontier"
        );
        ensure!(
            event.header.payload_hash.is_some(),
            "journaled signed move must commit to a payload"
        );
        Ok(event)
    }

    /// Advance the chain past an accepted move.
    ///
    /// Uses saturating addition so an event at `u32::MAX` cannot panic in
    /// debug builds or wrap back to sequence `0` in release builds.
    pub fn accept(&mut self, event: &Event) {
        self.next_seq = event.header.seq_num.saturating_add(1);
        self.frontier = Some(event.id);
    }

    /// Verify a move and advance the chain past it in one step.
    ///
    /// # Errors
    ///
    /// As [`MoveChain::verify`]; the chain does not advance on failure.
    pub fn verify_and_accept(
        &mut self,
        bytes: &[u8],
        world_id: &str,
        input: &[u8],
        author: &[u8; 32],
    ) -> Result<Event> {
        let event = self.verify(bytes, world_id, input, author)?;
        self.accept(&event);
        Ok(event)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    #[test]
    fn sign_move_refuses_a_blank_world_id() {
        for world_id in ["", " ", "   ", "\t", "\n "] {
            let err = sign_move(&key(), world_id, 0, None, b"cell-0").unwrap_err();
            assert!(
                matches!(err, chain::ChainError::BlankWorldId),
                "{world_id:?}"
            );
        }
    }

    #[test]
    fn sign_move_refuses_an_empty_input() {
        let err = sign_move(&key(), "ttt", 0, None, b"").unwrap_err();
        assert!(matches!(err, chain::ChainError::EmptyInput));
    }

    #[test]
    fn sign_move_still_signs_and_verifies_a_control_move() {
        let key = key();
        let author = *key.verifying_key().as_bytes();
        let event = sign_move(&key, "ttt", 0, None, b"cell-0").unwrap();
        MoveChain::new()
            .verify(&event.bytes, "ttt", b"cell-0", &author)
            .unwrap();
    }

    #[test]
    fn verify_refuses_a_blank_world_id_and_an_empty_input() {
        let key = key();
        let author = *key.verifying_key().as_bytes();
        let event = sign_move(&key, "ttt", 0, None, b"cell-0").unwrap();
        let chain = MoveChain::new();
        // The control verifies; the same bytes against a blank world
        // or with an empty input do not (#6447 triage decision).
        assert!(
            chain
                .verify(&event.bytes, "ttt", b"cell-0", &author)
                .is_ok()
        );
        for world_id in ["", " ", "\t"] {
            assert!(
                chain
                    .verify(&event.bytes, world_id, b"cell-0", &author)
                    .is_err(),
                "{world_id:?}"
            );
        }
        assert!(chain.verify(&event.bytes, "ttt", b"", &author).is_err());
    }

    // #6487 acceptance: sign-accept implies receipt-accept for generated
    // objects. Every move `sign_move` signs at the author's expected
    // position verifies (live and journaled) and advances the chain, and
    // the only moves it refuses there are the ones `verify` refuses on
    // its intrinsic domain (blank world ID, empty input).
    fn world_id_strategy() -> impl Strategy<Value = String> {
        prop_oneof![
            "[ \t\n]{0,3}",
            "[a-z0-9_-]{1,8}",
            "[ ]{0,2}[a-z0-9]{1,6}[ ]{0,2}",
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn signed_moves_are_moves_the_world_accepts(
            seed in any::<[u8; 32]>(),
            world_id in world_id_strategy(),
            inputs in proptest::collection::vec(
                proptest::collection::vec(any::<u8>(), 0..12),
                1..6,
            ),
        ) {
            let key = SigningKey::from_bytes(&seed);
            let author = *key.verifying_key().as_bytes();
            let mut chain = MoveChain::new();
            for input in &inputs {
                let signed = sign_move(&key, &world_id, chain.next_seq(), chain.frontier(), input);
                let in_domain = !world_id.trim().is_empty() && !input.is_empty();
                match signed {
                    Ok(event) => {
                        prop_assert!(in_domain, "signed a move outside the acceptance domain");
                        let journaled = chain
                            .verify_journaled(&event.bytes, &world_id, &author)
                            .map_err(|err| TestCaseError::fail(format!("journaled verify refused a signed move: {err}")))?;
                        prop_assert_eq!(journaled.id, event.id);
                        let accepted = chain
                            .verify_and_accept(&event.bytes, &world_id, input, &author)
                            .map_err(|err| TestCaseError::fail(format!("verify refused a signed move: {err}")))?;
                        prop_assert_eq!(accepted.id, event.id);
                        prop_assert_eq!(chain.frontier(), Some(event.id));
                    }
                    Err(err) => {
                        prop_assert!(!in_domain, "refused an in-domain move at the expected position: {err:?}");
                        prop_assert!(matches!(
                            err,
                            chain::ChainError::BlankWorldId | chain::ChainError::EmptyInput
                        ));
                    }
                }
            }
        }
    }

    #[test]
    fn sign_move_keeps_the_sequence_and_backlink_refusals() {
        assert!(sign_move(&key(), "ttt", 1, None, b"cell-0").is_err());
        let first = sign_move(&key(), "ttt", 0, None, b"cell-0").unwrap();
        assert!(sign_move(&key(), "ttt", 0, Some(first.id), b"cell-1").is_err());
    }

    #[test]
    fn verify_and_verify_journaled_reject_extraneous_chain_extensions() {
        let key = key();
        let author = *key.verifying_key().as_bytes();
        let chain = MoveChain::new();

        let with_after = chain::sign(
            &key,
            0,
            None,
            Some(b"cell-0"),
            ChainExt {
                kind: MOVE_KIND.to_owned(),
                group: Some(world_group("ttt")),
                after: vec![Hash::digest(b"unrelated")],
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        assert!(
            chain
                .verify(&with_after.bytes, "ttt", b"cell-0", &author)
                .is_err()
        );
        assert!(
            chain
                .verify_journaled(&with_after.bytes, "ttt", &author)
                .is_err()
        );

        let with_removes = chain::sign(
            &key,
            0,
            None,
            Some(b"cell-0"),
            ChainExt {
                kind: MOVE_KIND.to_owned(),
                group: Some(world_group("ttt")),
                after: Vec::new(),
                tag: None,
                document: None,
                removes: Some(Hash::digest(b"target")),
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        );
        // Current id-store contract: `chain::sign` itself validates the
        // extension (ext.validate at sign time rejects `removes` on a
        // non-removal kind), so the extraneous field may already be
        // refused at signing; if it signs, both verifies must refuse it.
        if let Ok(with_removes) = with_removes {
            assert!(
                chain
                    .verify(&with_removes.bytes, "ttt", b"cell-0", &author)
                    .is_err()
            );
            assert!(
                chain
                    .verify_journaled(&with_removes.bytes, "ttt", &author)
                    .is_err()
            );
        }
    }

    #[test]
    fn verify_journaled_rejects_payloadless_move() {
        let key = key();
        let author = *key.verifying_key().as_bytes();
        let payloadless = chain::sign(
            &key,
            0,
            None,
            None,
            ChainExt {
                kind: MOVE_KIND.to_owned(),
                group: Some(world_group("ttt")),
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        assert!(
            MoveChain::new()
                .verify_journaled(&payloadless.bytes, "ttt", &author)
                .is_err()
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn world_group_is_deterministic_and_separates_distinct_worlds(
            a in "[a-z0-9_-]{1,24}",
            b in "[a-z0-9_-]{1,24}",
        ) {
            prop_assert_eq!(world_group(&a), world_group(&a));
            if a != b {
                prop_assert_ne!(world_group(&a), world_group(&b));
            }
        }

        #[test]
        fn verify_and_accept_rejects_wrong_world_author_or_tampered_input_without_advancing(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
            world_a in "[a-z0-9_-]{1,12}",
            world_b in "[a-z0-9_-]{1,12}",
            input in proptest::collection::vec(any::<u8>(), 1..32),
            tampered in proptest::collection::vec(any::<u8>(), 1..32),
        ) {
            let key_a = SigningKey::from_bytes(&seed_a);
            let author_a = *key_a.verifying_key().as_bytes();
            let key_b = SigningKey::from_bytes(&seed_b);
            let author_b = *key_b.verifying_key().as_bytes();

            let event = sign_move(&key_a, &world_a, 0, None, &input)
                .expect("in-domain move signs");
            let mut chain = MoveChain::new();

            if world_a != world_b {
                prop_assert!(chain.verify_and_accept(&event.bytes, &world_b, &input, &author_a).is_err());
                prop_assert_eq!(chain.next_seq(), 0);
                prop_assert_eq!(chain.frontier(), None);
            }
            if author_a != author_b {
                prop_assert!(chain.verify_and_accept(&event.bytes, &world_a, &input, &author_b).is_err());
                prop_assert_eq!(chain.next_seq(), 0);
                prop_assert_eq!(chain.frontier(), None);
            }
            if input != tampered {
                prop_assert!(chain.verify_and_accept(&event.bytes, &world_a, &tampered, &author_a).is_err());
                prop_assert_eq!(chain.next_seq(), 0);
                prop_assert_eq!(chain.frontier(), None);
            }

            let accepted = chain
                .verify_and_accept(&event.bytes, &world_a, &input, &author_a)
                .expect("matching move verifies and advances");
            prop_assert_eq!(accepted.id, event.id);
            prop_assert_eq!(chain.next_seq(), 1);
            prop_assert_eq!(chain.frontier(), Some(event.id));
        }

        #[test]
        fn verify_and_verify_journaled_reject_mismatched_sequence_or_backlink(
            seed in any::<[u8; 32]>(),
            world_id in "[a-z0-9_-]{1,12}",
            first_input in proptest::collection::vec(any::<u8>(), 1..24),
            second_input in proptest::collection::vec(any::<u8>(), 1..24),
        ) {
            let key = SigningKey::from_bytes(&seed);
            let author = *key.verifying_key().as_bytes();

            let ev0 = sign_move(&key, &world_id, 0, None, &first_input)
                .expect("first move signs");
            let ev1 = sign_move(&key, &world_id, 1, Some(ev0.id), &second_input)
                .expect("second move signs");

            let mut chain = MoveChain::new();
            // Sequence 1 cannot be accepted at sequence 0.
            prop_assert!(chain.verify(&ev1.bytes, &world_id, &second_input, &author).is_err());
            prop_assert!(chain.verify_journaled(&ev1.bytes, &world_id, &author).is_err());
            prop_assert_eq!(chain.next_seq(), 0);
            prop_assert_eq!(chain.frontier(), None);

            chain
                .verify_and_accept(&ev0.bytes, &world_id, &first_input, &author)
                .expect("first move accepted");

            // Replaying sequence 0 fails at sequence 1 without mutating the chain.
            prop_assert!(chain.verify(&ev0.bytes, &world_id, &first_input, &author).is_err());
            prop_assert!(chain.verify_journaled(&ev0.bytes, &world_id, &author).is_err());
            prop_assert_eq!(chain.next_seq(), 1);
            prop_assert_eq!(chain.frontier(), Some(ev0.id));

            // Sequence 1 with a mismatched backlink fails both live and journaled verification.
            let forged_backlink = Hash::digest(b"forged-backlink");
            if forged_backlink != ev0.id {
                let bad_link = sign_move(&key, &world_id, 1, Some(forged_backlink), &second_input)
                    .expect("forged-backlink move signs");
                prop_assert!(chain.verify(&bad_link.bytes, &world_id, &second_input, &author).is_err());
                prop_assert!(chain.verify_journaled(&bad_link.bytes, &world_id, &author).is_err());
                prop_assert_eq!(chain.next_seq(), 1);
                prop_assert_eq!(chain.frontier(), Some(ev0.id));
            }
        }

        #[test]
        fn accept_saturates_at_u32_max_without_panicking_or_wrapping(
            seed in any::<[u8; 32]>(),
            world_id in "[a-z0-9_-]{1,12}",
            input in proptest::collection::vec(any::<u8>(), 1..24),
        ) {
            let key = SigningKey::from_bytes(&seed);
            let mut event = sign_move(&key, &world_id, 0, None, &input)
                .expect("in-domain move signs");
            event.header.seq_num = u32::MAX;
            let mut chain = MoveChain::new();
            chain.accept(&event);
            prop_assert_eq!(chain.next_seq(), u32::MAX);
            prop_assert_eq!(chain.frontier(), Some(event.id));
        }
    }
}
