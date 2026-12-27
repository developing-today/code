//! Private-world holder discovery (IDEA-0385, #23399).
//!
//! [`crate::holders`] implements the public-world half of holder discovery:
//! a holder announces the blob hashes it carries for a public world on the
//! shared discovery topic. Membership-gated worlds were left out on purpose,
//! because announcing them there would tell everyone on the public plane
//! which content a private world holds.
//!
//! This module is the private-world half. It plugs into the same
//! [`ProviderTable`] and [`HolderAnnouncement`] shapes, so the multi-provider
//! scheduler reads private holders exactly as it reads public ones.
//!
//! ## Protocol
//!
//! Every member of a private world holds the world's 32-byte discovery
//! secret. Each membership epoch derives a [`WorldHolderKey`] from that
//! secret, and the key derives everything else:
//!
//! - **Topic.** [`WorldHolderKey::topic`] is the gossip topic the world's
//!   holders announce on. Only members can compute it, and it is never the
//!   public discovery topic.
//! - **World tag.** [`WorldHolderKey::world_tag`] names the world inside a
//!   frame without naming it. [`WorldHolderKey::world_label`] turns it into
//!   the `private:<hex>` world key used in the provider table, which
//!   [`crate::holders::is_public_world`] never treats as public.
//! - **Blinded holdings.** A frame never carries a real blob hash. Each one is
//!   replaced by [`WorldHolderKey::blind`], a keyed BLAKE3 hash under the
//!   epoch key. A member who wants a blob blinds its hash and looks that up;
//!   anyone without the key learns neither the hashes nor whether two worlds
//!   hold the same blob.
//! - **Signature.** The holder signs a domain-separated encoding of every
//!   field with its endpoint key, so a frame proves which endpoint holds the
//!   content and cannot be replayed into another world or epoch.
//!
//! Rotating the epoch (for example when a member leaves) rotates the topic,
//! the tag and every blinded value, so a removed member cannot follow new
//! announcements. [`PrivateHolderInbox`] accepts the current epoch and,
//! during a hand-over, the one before it.
//!
//! ## Bounds
//!
//! A frame is at most [`MAX_PRIVATE_HOLDER_FRAME_BYTES`], carries at most
//! [`HOLDER_ANNOUNCEMENT_CAP`] entries in strictly ascending blinded order and
//! at most [`MAX_RANGES_PER_ENTRY`] ranges per entry, and must be within
//! [`STALE_THRESHOLD`] of the receiver's clock. The inbox tracks at most
//! [`MAX_PEERS`] holders and refuses a replayed or older frame from a holder
//! it has already heard from.
//!
//! Range summaries stay in the clear for members. Their byte offsets reveal
//! approximate blob sizes to anyone who obtains a frame, so a holder that
//! must hide sizes announces [`HeldRanges::Complete`] or
//! [`HeldRanges::Unknown`] only.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Instant;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;
use serde::{Deserialize, Serialize};

use crate::discovery::{MAX_PEERS, STALE_THRESHOLD};
use crate::holders::{
    HOLDER_ANNOUNCEMENT_CAP, HeldRanges, HolderAnnouncement, HolderEntry, ProviderTable,
};

/// Prefix separating private holder frames from every other gossip payload.
pub const PRIVATE_HOLDER_FRAME_MAGIC: &[u8] = b"id-private-holders/v1\n";

/// The frame version this module writes and accepts.
pub const PRIVATE_HOLDER_VERSION: u8 = 1;

/// The largest frame accepted or produced, magic included.
pub const MAX_PRIVATE_HOLDER_FRAME_BYTES: usize = 16 * 1024;

/// The most `(start, end)` ranges one entry may carry.
pub const MAX_RANGES_PER_ENTRY: usize = 8;

/// The world-key prefix private holdings use in the provider table.
pub const PRIVATE_WORLD_PREFIX: &str = "private:";

const SIGNATURE_DOMAIN: &[u8] = b"developing-today/id/private-holders/v1\0";
const EPOCH_CONTEXT: &str = "developing-today/id/private-holders/epoch-key/v1";
const TOPIC_CONTEXT: &str = "developing-today/id/private-holders/topic/v1";
const TAG_CONTEXT: &str = "developing-today/id/private-holders/world-tag/v1";
const BLIND_CONTEXT: &str = "developing-today/id/private-holders/blind/v1";

/// Why a private holder frame was refused or could not be built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrivateHolderError {
    /// The frame is larger than [`MAX_PRIVATE_HOLDER_FRAME_BYTES`].
    #[error("private holder frame is {len} bytes, over the {max}-byte limit")]
    FrameTooLarge {
        /// The frame's length.
        len: usize,
        /// The limit.
        max: usize,
    },
    /// The frame does not start with [`PRIVATE_HOLDER_FRAME_MAGIC`].
    #[error("not a private holder frame")]
    NotAFrame,
    /// The frame did not decode, or had bytes after the envelope.
    #[error("malformed private holder frame")]
    Malformed,
    /// The frame's version is not [`PRIVATE_HOLDER_VERSION`].
    #[error("unsupported private holder frame version {0}")]
    UnsupportedVersion(u8),
    /// The frame belongs to another world or another epoch.
    #[error("private holder frame is for another world or epoch")]
    NotForThisWorld,
    /// The frame carries more than [`HOLDER_ANNOUNCEMENT_CAP`] entries.
    #[error("private holder frame carries {0} entries, over the cap")]
    TooManyEntries(usize),
    /// The entries are not in strictly ascending blinded order.
    #[error("private holder entries are not strictly ascending")]
    NotCanonical,
    /// An entry's ranges are over [`MAX_RANGES_PER_ENTRY`], empty or inverted.
    #[error("private holder entry has invalid ranges")]
    BadRanges,
    /// The frame's timestamp is too far from the receiver's clock.
    #[error("private holder frame timestamp {timestamp_secs} is not fresh at {now_secs}")]
    NotFresh {
        /// The frame's timestamp.
        timestamp_secs: u64,
        /// The receiver's clock.
        now_secs: u64,
    },
    /// The signature does not verify for the claimed endpoint.
    #[error("private holder frame signature does not verify")]
    BadSignature,
    /// The frame is not newer than the last one accepted from that holder.
    #[error("private holder frame replays or predates the holder's last frame")]
    Replay,
    /// The inbox already tracks [`MAX_PEERS`] fresh holders.
    #[error("private holder inbox is full")]
    InboxFull,
}

/// One membership epoch's discovery key for a private world.
#[derive(Clone, PartialEq, Eq)]
pub struct WorldHolderKey {
    epoch: u64,
    epoch_key: [u8; 32],
}

impl fmt::Debug for WorldHolderKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorldHolderKey")
            .field("epoch", &self.epoch)
            .field("epoch_key", &"<redacted>")
            .finish()
    }
}

impl WorldHolderKey {
    /// Derive the key for `epoch` from the world's discovery secret.
    #[must_use]
    pub fn derive(world_secret: &[u8; 32], epoch: u64) -> Self {
        let mut material = [0_u8; 40];
        material[..32].copy_from_slice(world_secret);
        material[32..].copy_from_slice(&epoch.to_le_bytes());
        Self {
            epoch,
            epoch_key: blake3::derive_key(EPOCH_CONTEXT, &material),
        }
    }

    /// The membership epoch this key belongs to.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The gossip topic this world's holders announce on in this epoch.
    #[must_use]
    pub fn topic(&self) -> [u8; 32] {
        blake3::derive_key(TOPIC_CONTEXT, &self.epoch_key)
    }

    /// The opaque tag naming this world and epoch inside a frame.
    #[must_use]
    pub fn world_tag(&self) -> [u8; 32] {
        blake3::derive_key(TAG_CONTEXT, &self.epoch_key)
    }

    /// The provider-table world key for this world: `private:` and the tag
    /// in lowercase hex. It never names a public world.
    #[must_use]
    pub fn world_label(&self) -> String {
        let mut label = String::with_capacity(PRIVATE_WORLD_PREFIX.len() + 64);
        label.push_str(PRIVATE_WORLD_PREFIX);
        for byte in self.world_tag() {
            label.push(char::from(b"0123456789abcdef"[usize::from(byte >> 4)]));
            label.push(char::from(b"0123456789abcdef"[usize::from(byte & 0x0f)]));
        }
        label
    }

    /// The blinded form of a blob hash, as frames and the provider table
    /// carry it.
    #[must_use]
    pub fn blind(&self, hash: &Hash) -> Hash {
        let blind_key = blake3::derive_key(BLIND_CONTEXT, &self.epoch_key);
        Hash::from_bytes(*blake3::keyed_hash(&blind_key, hash.as_bytes()).as_bytes())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    version: u8,
    world_tag: [u8; 32],
    epoch: u64,
    node_id: EndpointId,
    entries: Vec<([u8; 32], HeldRanges)>,
    truncated: bool,
    timestamp_secs: u64,
    signature: Vec<u8>,
}

impl Wire {
    fn signing_bytes(&self) -> Result<Vec<u8>, PrivateHolderError> {
        postcard::to_allocvec(&(
            SIGNATURE_DOMAIN,
            self.version,
            &self.world_tag,
            self.epoch,
            &self.node_id,
            &self.entries,
            self.truncated,
            self.timestamp_secs,
        ))
        .map_err(|_error| PrivateHolderError::Malformed)
    }

    fn sign(&mut self, signer: &SigningKey) -> Result<(), PrivateHolderError> {
        self.signature = signer.sign(&self.signing_bytes()?).to_bytes().to_vec();
        Ok(())
    }

    fn encode(&self) -> Result<Vec<u8>, PrivateHolderError> {
        let payload =
            postcard::to_allocvec(self).map_err(|_error| PrivateHolderError::Malformed)?;
        let mut frame = Vec::with_capacity(PRIVATE_HOLDER_FRAME_MAGIC.len() + payload.len());
        frame.extend_from_slice(PRIVATE_HOLDER_FRAME_MAGIC);
        frame.extend_from_slice(&payload);
        if frame.len() > MAX_PRIVATE_HOLDER_FRAME_BYTES {
            return Err(PrivateHolderError::FrameTooLarge {
                len: frame.len(),
                max: MAX_PRIVATE_HOLDER_FRAME_BYTES,
            });
        }
        Ok(frame)
    }

    fn decode(frame: &[u8]) -> Result<Self, PrivateHolderError> {
        if frame.len() > MAX_PRIVATE_HOLDER_FRAME_BYTES {
            return Err(PrivateHolderError::FrameTooLarge {
                len: frame.len(),
                max: MAX_PRIVATE_HOLDER_FRAME_BYTES,
            });
        }
        let payload = frame
            .strip_prefix(PRIVATE_HOLDER_FRAME_MAGIC)
            .ok_or(PrivateHolderError::NotAFrame)?;
        let (wire, rest) = postcard::take_from_bytes::<Self>(payload)
            .map_err(|_error| PrivateHolderError::Malformed)?;
        if !rest.is_empty() {
            return Err(PrivateHolderError::Malformed);
        }
        Ok(wire)
    }
}

fn ranges_valid(ranges: &HeldRanges) -> bool {
    match ranges {
        HeldRanges::Complete | HeldRanges::Unknown => true,
        HeldRanges::Ranges(list) => {
            !list.is_empty()
                && list.len() <= MAX_RANGES_PER_ENTRY
                && list.iter().all(|(start, end)| start < end)
        }
    }
}

/// Build a signed private holder frame for the world `key` names.
///
/// Every hash is blinded, duplicates collapse to one entry, and entries are
/// sorted by blinded value, so the frame does not reveal the order the holder
/// stores them in. More than [`HOLDER_ANNOUNCEMENT_CAP`] entries truncates
/// the frame, as public announcements do.
///
/// # Errors
///
/// [`PrivateHolderError::BadRanges`] when a range summary is invalid, or
/// [`PrivateHolderError::FrameTooLarge`] when the encoded frame is over the
/// limit (announce fewer range details).
pub fn seal(
    key: &WorldHolderKey,
    signer: &SigningKey,
    held: impl IntoIterator<Item = (Hash, HeldRanges)>,
    timestamp_secs: u64,
) -> Result<Vec<u8>, PrivateHolderError> {
    let mut blinded: BTreeMap<[u8; 32], HeldRanges> = BTreeMap::new();
    for (hash, ranges) in held {
        if !ranges_valid(&ranges) {
            return Err(PrivateHolderError::BadRanges);
        }
        blinded.insert(*key.blind(&hash).as_bytes(), ranges);
    }
    let truncated = blinded.len() > HOLDER_ANNOUNCEMENT_CAP;
    let entries: Vec<([u8; 32], HeldRanges)> =
        blinded.into_iter().take(HOLDER_ANNOUNCEMENT_CAP).collect();
    let mut wire = Wire {
        version: PRIVATE_HOLDER_VERSION,
        world_tag: key.world_tag(),
        epoch: key.epoch(),
        node_id: SecretKey::from_bytes(&signer.to_bytes()).public(),
        entries,
        truncated,
        timestamp_secs,
        signature: Vec::new(),
    };
    wire.sign(signer)?;
    wire.encode()
}

/// Authenticate a private holder frame for the world `key` names and open it
/// into a [`HolderAnnouncement`] for that world's provider-table key.
///
/// The announcement's hashes are blinded: look them up with
/// [`private_holders`], never as real blob hashes.
///
/// # Errors
///
/// Any [`PrivateHolderError`] except `Replay` and `InboxFull`, which only
/// [`PrivateHolderInbox`] reports.
pub fn open(
    key: &WorldHolderKey,
    frame: &[u8],
    now_secs: u64,
) -> Result<HolderAnnouncement, PrivateHolderError> {
    let wire = Wire::decode(frame)?;
    if wire.version != PRIVATE_HOLDER_VERSION {
        return Err(PrivateHolderError::UnsupportedVersion(wire.version));
    }
    if wire.world_tag != key.world_tag() || wire.epoch != key.epoch() {
        return Err(PrivateHolderError::NotForThisWorld);
    }
    if wire.entries.len() > HOLDER_ANNOUNCEMENT_CAP {
        return Err(PrivateHolderError::TooManyEntries(wire.entries.len()));
    }
    if wire.entries.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
        return Err(PrivateHolderError::NotCanonical);
    }
    if !wire.entries.iter().all(|(_, ranges)| ranges_valid(ranges)) {
        return Err(PrivateHolderError::BadRanges);
    }
    let skew = STALE_THRESHOLD.as_secs();
    if now_secs.saturating_sub(wire.timestamp_secs) > skew
        || wire.timestamp_secs.saturating_sub(now_secs) > skew
    {
        return Err(PrivateHolderError::NotFresh {
            timestamp_secs: wire.timestamp_secs,
            now_secs,
        });
    }
    let verifying_key = VerifyingKey::from_bytes(wire.node_id.as_bytes())
        .map_err(|_error| PrivateHolderError::BadSignature)?;
    let signature = Signature::from_slice(&wire.signature)
        .map_err(|_error| PrivateHolderError::BadSignature)?;
    verifying_key
        .verify_strict(&wire.signing_bytes()?, &signature)
        .map_err(|_error| PrivateHolderError::BadSignature)?;

    let ranges: Vec<(Hash, HeldRanges)> = wire
        .entries
        .into_iter()
        .map(|(blinded, ranges)| (Hash::from_bytes(blinded), ranges))
        .collect();
    let mut announcement = HolderAnnouncement::new_with_ranges(
        wire.node_id,
        Some(key.world_label()),
        ranges,
        wire.timestamp_secs,
    );
    announcement.truncated = wire.truncated;
    Ok(announcement)
}

/// The holders of `hash` in the private world `key` names, freshest first.
#[must_use]
pub fn private_holders(
    table: &ProviderTable,
    key: &WorldHolderKey,
    hash: &Hash,
) -> Vec<HolderEntry> {
    table.holders(Some(&key.world_label()), &key.blind(hash))
}

/// What [`PrivateHolderInbox::ingest`] did with a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ingested {
    /// The holder whose frame was applied.
    pub node_id: EndpointId,
    /// The epoch the frame belonged to.
    pub epoch: u64,
    /// How many blinded entries it carried.
    pub entries: usize,
}

/// A member's receiving side for one private world: the epoch keys it
/// accepts, the newest frame time per holder, and the provider table the
/// frames feed.
#[derive(Debug, Clone)]
pub struct PrivateHolderInbox {
    current: WorldHolderKey,
    previous: Option<WorldHolderKey>,
    last_seen: BTreeMap<(u64, [u8; 32]), u64>,
    table: ProviderTable,
}

impl PrivateHolderInbox {
    /// An inbox for the world `current` names, feeding `table`.
    #[must_use]
    pub const fn new(current: WorldHolderKey, table: ProviderTable) -> Self {
        Self {
            current,
            previous: None,
            last_seen: BTreeMap::new(),
            table,
        }
    }

    /// Move to a new epoch, keeping the current one as a hand-over grace
    /// epoch. Frames for any older epoch are refused from now on.
    pub fn rotate(&mut self, next: WorldHolderKey) {
        let previous = std::mem::replace(&mut self.current, next);
        let keep = previous.epoch();
        self.previous = Some(previous);
        self.last_seen
            .retain(|(epoch, _), _| *epoch == keep || *epoch == self.current.epoch());
    }

    /// The key for the current epoch.
    #[must_use]
    pub const fn current(&self) -> &WorldHolderKey {
        &self.current
    }

    /// How many holders the inbox tracks.
    #[must_use]
    pub fn tracked(&self) -> usize {
        self.last_seen.len()
    }

    /// The holders of `hash`, in either accepted epoch, freshest first.
    #[must_use]
    pub fn holders(&self, hash: &Hash) -> Vec<HolderEntry> {
        let mut found = private_holders(&self.table, &self.current, hash);
        if let Some(previous) = &self.previous {
            found.extend(private_holders(&self.table, previous, hash));
        }
        found.sort_by_key(|entry| std::cmp::Reverse(entry.last_seen));
        found
    }

    /// Authenticate `frame` under the current or grace epoch and apply it
    /// to the provider table.
    ///
    /// # Errors
    ///
    /// The [`open`] error for the current epoch when neither epoch accepts
    /// the frame, [`PrivateHolderError::Replay`] when it is not newer than
    /// that holder's last frame, or [`PrivateHolderError::InboxFull`] when a
    /// new holder arrives while [`MAX_PEERS`] fresh holders are tracked.
    pub fn ingest(
        &mut self,
        frame: &[u8],
        now_secs: u64,
        now: Instant,
    ) -> Result<Ingested, PrivateHolderError> {
        let (announcement, epoch) = match (open(&self.current, frame, now_secs), &self.previous) {
            (Ok(announcement), _) => (announcement, self.current.epoch()),
            (Err(PrivateHolderError::NotForThisWorld), Some(previous)) => {
                (open(previous, frame, now_secs)?, previous.epoch())
            }
            (Err(error), _) => return Err(error),
        };
        let slot = (epoch, *announcement.node_id.as_bytes());
        if let Some(last) = self.last_seen.get(&slot) {
            if announcement.timestamp_secs <= *last {
                return Err(PrivateHolderError::Replay);
            }
        } else if self.last_seen.len() >= MAX_PEERS {
            let skew = STALE_THRESHOLD.as_secs();
            let victim = self
                .last_seen
                .iter()
                .filter(|(_, seen)| now_secs.saturating_sub(**seen) > skew)
                .min_by_key(|(slot, seen)| (**seen, **slot))
                .map(|(slot, _)| *slot)
                .ok_or(PrivateHolderError::InboxFull)?;
            self.last_seen.remove(&victim);
        }
        self.last_seen.insert(slot, announcement.timestamp_secs);
        self.table.apply_announcement(&announcement, now);
        Ok(Ingested {
            node_id: announcement.node_id,
            epoch,
            entries: announcement.hashes.len(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::discovery::DEFAULT_TOPIC_SECRET;
    use crate::holders::is_public_world;

    const NOW: u64 = 1_800_000_000;

    fn signer(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn node(seed: u8) -> EndpointId {
        SecretKey::from_bytes(&[seed; 32]).public()
    }

    fn hash(seed: u8) -> Hash {
        Hash::from_bytes([seed; 32])
    }

    fn key(epoch: u64) -> WorldHolderKey {
        WorldHolderKey::derive(&[42; 32], epoch)
    }

    fn wire(frame: &[u8]) -> Wire {
        Wire::decode(frame).unwrap()
    }

    fn resign(mut wire: Wire, signer: &SigningKey) -> Vec<u8> {
        wire.sign(signer).unwrap();
        wire.encode().unwrap()
    }

    #[test]
    fn members_find_holders_by_real_hash_and_frames_carry_none() {
        let key = key(1);
        let frame = seal(
            &key,
            &signer(7),
            [
                (hash(1), HeldRanges::Complete),
                (hash(2), HeldRanges::Ranges(vec![(0, 64)])),
            ],
            NOW,
        )
        .unwrap();
        for seed in [1, 2] {
            let raw = hash(seed);
            assert!(
                !frame.windows(32).any(|window| window == raw.as_bytes()),
                "a frame must not carry a real hash"
            );
        }

        let announcement = open(&key, &frame, NOW).unwrap();
        assert_eq!(announcement.node_id, node(7));
        assert!(!is_public_world(announcement.world.as_deref().unwrap()));
        assert!(!announcement.truncated);

        let table = ProviderTable::new();
        table.apply_announcement(&announcement, Instant::now());
        let found = private_holders(&table, &key, &hash(2));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].endpoint, node(7));
        assert_eq!(found[0].ranges, HeldRanges::Ranges(vec![(0, 64)]));
        assert!(private_holders(&table, &key, &hash(3)).is_empty());
        assert!(table.holders(None, &hash(2)).is_empty());
    }

    #[test]
    fn epochs_rotate_topic_tag_and_blinding_and_never_reuse_the_public_topic() {
        let (one, two) = (key(1), key(2));
        assert_ne!(one.topic(), two.topic());
        assert_ne!(one.world_tag(), two.world_tag());
        assert_ne!(one.blind(&hash(1)), two.blind(&hash(1)));
        assert_ne!(one.blind(&hash(1)), hash(1));
        assert_ne!(&one.topic()[..], DEFAULT_TOPIC_SECRET);
        assert!(one.world_label().starts_with(PRIVATE_WORLD_PREFIX));
        assert_eq!(one.world_label().len(), PRIVATE_WORLD_PREFIX.len() + 64);
        assert!(!format!("{one:?}").contains(&format!("{:?}", one.epoch_key)));

        let frame = seal(&one, &signer(7), [(hash(1), HeldRanges::Complete)], NOW).unwrap();
        assert_eq!(
            open(&two, &frame, NOW),
            Err(PrivateHolderError::NotForThisWorld)
        );
        let stranger = WorldHolderKey::derive(&[43; 32], 1);
        assert_eq!(
            open(&stranger, &frame, NOW),
            Err(PrivateHolderError::NotForThisWorld)
        );
    }

    #[test]
    fn every_signed_field_and_the_framing_are_authenticated() {
        let key = key(1);
        let frame = seal(&key, &signer(7), [(hash(1), HeldRanges::Complete)], NOW).unwrap();

        let mut forged = wire(&frame);
        forged.node_id = node(8);
        let mut bytes = PRIVATE_HOLDER_FRAME_MAGIC.to_vec();
        bytes.extend(postcard::to_allocvec(&forged).unwrap());
        assert_eq!(
            open(&key, &bytes, NOW),
            Err(PrivateHolderError::BadSignature)
        );

        let mut moved = wire(&frame);
        moved.timestamp_secs += 1;
        moved.truncated = true;
        let mut bytes = PRIVATE_HOLDER_FRAME_MAGIC.to_vec();
        bytes.extend(postcard::to_allocvec(&moved).unwrap());
        assert_eq!(
            open(&key, &bytes, NOW),
            Err(PrivateHolderError::BadSignature)
        );

        let mut trailing = frame.clone();
        trailing.push(0);
        assert_eq!(
            open(&key, &trailing, NOW),
            Err(PrivateHolderError::Malformed)
        );
        assert_eq!(
            open(&key, &frame[1..], NOW),
            Err(PrivateHolderError::NotAFrame)
        );
        let huge = vec![0; MAX_PRIVATE_HOLDER_FRAME_BYTES + 1];
        assert!(matches!(
            open(&key, &huge, NOW),
            Err(PrivateHolderError::FrameTooLarge { .. })
        ));

        let mut future = wire(&frame);
        future.version = 2;
        assert_eq!(
            open(&key, &resign(future, &signer(7)), NOW),
            Err(PrivateHolderError::UnsupportedVersion(2))
        );
    }

    #[test]
    fn non_canonical_bad_range_and_stale_frames_are_refused() {
        let key = key(1);
        let frame = seal(
            &key,
            &signer(7),
            [
                (hash(1), HeldRanges::Complete),
                (hash(2), HeldRanges::Complete),
            ],
            NOW,
        )
        .unwrap();

        let mut reversed = wire(&frame);
        reversed.entries.reverse();
        assert_eq!(
            open(&key, &resign(reversed, &signer(7)), NOW),
            Err(PrivateHolderError::NotCanonical)
        );

        let mut inverted = wire(&frame);
        inverted.entries[0].1 = HeldRanges::Ranges(vec![(9, 3)]);
        assert_eq!(
            open(&key, &resign(inverted, &signer(7)), NOW),
            Err(PrivateHolderError::BadRanges)
        );
        assert_eq!(
            seal(
                &key,
                &signer(7),
                [(hash(1), HeldRanges::Ranges(Vec::new()))],
                NOW
            ),
            Err(PrivateHolderError::BadRanges)
        );

        let skew = STALE_THRESHOLD.as_secs();
        assert!(open(&key, &frame, NOW + skew).is_ok());
        assert!(matches!(
            open(&key, &frame, NOW + skew + 1),
            Err(PrivateHolderError::NotFresh { .. })
        ));
        assert!(matches!(
            open(&key, &frame, NOW - skew - 1),
            Err(PrivateHolderError::NotFresh { .. })
        ));
    }

    #[test]
    fn large_worlds_truncate_to_the_cap_and_duplicates_collapse() {
        let key = key(1);
        let held = (0..300_u16).map(|i| {
            let mut bytes = [0_u8; 32];
            bytes[..2].copy_from_slice(&i.to_le_bytes());
            (Hash::from_bytes(bytes), HeldRanges::Complete)
        });
        let frame = seal(&key, &signer(7), held, NOW).unwrap();
        assert!(frame.len() <= MAX_PRIVATE_HOLDER_FRAME_BYTES);
        let announcement = open(&key, &frame, NOW).unwrap();
        assert!(announcement.truncated);
        assert_eq!(announcement.hashes.len(), HOLDER_ANNOUNCEMENT_CAP);

        let twice = seal(
            &key,
            &signer(7),
            [
                (hash(1), HeldRanges::Unknown),
                (hash(1), HeldRanges::Complete),
            ],
            NOW,
        )
        .unwrap();
        assert_eq!(open(&key, &twice, NOW).unwrap().hashes.len(), 1);
    }

    #[test]
    fn inbox_refuses_replays_and_accepts_the_grace_epoch_after_rotation() {
        let mut inbox = PrivateHolderInbox::new(key(1), ProviderTable::new());
        let first = seal(&key(1), &signer(7), [(hash(1), HeldRanges::Complete)], NOW).unwrap();
        let got = inbox.ingest(&first, NOW, Instant::now()).unwrap();
        assert_eq!((got.node_id, got.epoch, got.entries), (node(7), 1, 1));
        assert_eq!(
            inbox.ingest(&first, NOW, Instant::now()),
            Err(PrivateHolderError::Replay)
        );

        let newer = seal(
            &key(1),
            &signer(7),
            [(hash(2), HeldRanges::Complete)],
            NOW + 1,
        )
        .unwrap();
        inbox.ingest(&newer, NOW + 1, Instant::now()).unwrap();
        assert!(
            inbox.holders(&hash(1)).is_empty(),
            "a complete frame replaces holdings"
        );
        assert_eq!(inbox.holders(&hash(2)).len(), 1);

        inbox.rotate(key(2));
        assert_eq!(inbox.current().epoch(), 2);
        let late = seal(
            &key(1),
            &signer(8),
            [(hash(3), HeldRanges::Complete)],
            NOW + 2,
        )
        .unwrap();
        assert_eq!(
            inbox.ingest(&late, NOW + 2, Instant::now()).unwrap().epoch,
            1
        );
        let fresh = seal(
            &key(2),
            &signer(9),
            [(hash(3), HeldRanges::Complete)],
            NOW + 2,
        )
        .unwrap();
        assert_eq!(
            inbox.ingest(&fresh, NOW + 2, Instant::now()).unwrap().epoch,
            2
        );
        assert_eq!(inbox.holders(&hash(3)).len(), 2);

        inbox.rotate(key(3));
        let old = seal(
            &key(1),
            &signer(10),
            [(hash(4), HeldRanges::Complete)],
            NOW + 3,
        )
        .unwrap();
        assert_eq!(
            inbox.ingest(&old, NOW + 3, Instant::now()),
            Err(PrivateHolderError::NotForThisWorld)
        );
    }

    #[test]
    fn inbox_stays_bounded_and_evicts_only_stale_holders() {
        let mut inbox = PrivateHolderInbox::new(key(1), ProviderTable::new());
        let skew = STALE_THRESHOLD.as_secs();
        for index in 0..MAX_PEERS {
            let slot = (1, *node_from_index(index).as_bytes());
            inbox.last_seen.insert(slot, NOW);
        }
        let newcomer = seal(&key(1), &signer(7), [(hash(1), HeldRanges::Complete)], NOW).unwrap();
        assert_eq!(
            inbox.ingest(&newcomer, NOW, Instant::now()),
            Err(PrivateHolderError::InboxFull)
        );

        let later = seal(
            &key(1),
            &signer(7),
            [(hash(1), HeldRanges::Complete)],
            NOW + skew + 1,
        )
        .unwrap();
        inbox
            .ingest(&later, NOW + skew + 1, Instant::now())
            .unwrap();
        assert_eq!(inbox.tracked(), MAX_PEERS);
    }

    #[test]
    fn serde_rejects_unknown_fields_on_private_holder_wire() {
        let wire = Wire {
            version: 1,
            world_tag: [7_u8; 32],
            epoch: 3,
            node_id: node_from_index(1),
            entries: vec![([9_u8; 32], HeldRanges::Complete)],
            truncated: false,
            timestamp_secs: NOW,
            signature: vec![0_u8; 64],
        };
        let mut val = serde_json::to_value(&wire).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<Wire>(val).is_err());
    }

    fn node_from_index(index: usize) -> EndpointId {
        let mut seed = [0_u8; 32];
        seed[..8].copy_from_slice(&u64::try_from(index).unwrap().to_le_bytes());
        seed[31] = 1;
        SecretKey::from_bytes(&seed).public()
    }
}
