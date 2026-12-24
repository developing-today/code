//! Serve-proxy session tokens and signed RESUME validation — slice 7 of
//! issue #14918, decision #5792 §5.
//!
//! The broker issues each endpoint leg an opaque session token bound to the
//! endpoint identity key that authenticated the leg. The token alone grants
//! nothing: a RESUME is accepted only when
//!
//! 1. the token names a live session whose resume window is still open,
//! 2. the new leg authenticated as the same identity the token is bound to,
//! 3. the request carries a valid Ed25519 signature by that identity over a
//!    domain-separated encoding of the token and the delivered-up-to vector,
//! 4. the vector names every open stream exactly once and each entry is
//!    acceptable to the [`ReplayBuffer`] (no regression, nothing ahead of
//!    what was sent).
//!
//! Validation is all-or-nothing: no replay state changes unless the whole
//! request passes. Sessions live only in memory for the five-minute window
//! after leg death and are discarded when it closes. Payload bytes are never
//! read, and errors carry only metadata (never token bytes or payloads).
//!
//! Testing oracle: an accepted RESUME returns exactly the per-stream suffix
//! of recorded DATA frames above each delivered sequence, ordered by stream
//! then sequence; every rejected RESUME leaves the registry unchanged.

use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

use crate::serve_proxy::{Frame, FrameType, HEADER_BYTES, MAX_FRAME_BODY};
use crate::serve_proxy_keepalive::ResumeWindow;
use crate::serve_proxy_resume::{ReplayBuffer, ReplayError};
use crate::serve_proxy_scheduler::StreamPriority;

/// Length of an opaque session token.
pub const SESSION_TOKEN_BYTES: usize = 32;

/// Length of an Ed25519 signature.
pub const RESUME_SIGNATURE_BYTES: usize = 64;

/// Domain separator prefixed to the signed RESUME message.
pub const RESUME_DOMAIN: &[u8] = b"id-serve-proxy/resume/v1\0";

const COUNT_BYTES: usize = 4;
const ENTRY_BYTES: usize = 4 + 8;
const FIXED_BYTES: usize = SESSION_TOKEN_BYTES + COUNT_BYTES + RESUME_SIGNATURE_BYTES;

/// Most delivered-up-to entries one RESUME frame can carry.
pub const MAX_RESUME_STREAMS: usize = (MAX_FRAME_BODY - HEADER_BYTES - FIXED_BYTES) / ENTRY_BYTES;

/// An opaque, broker-scoped session token. Its bytes are never printed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionToken([u8; SESSION_TOKEN_BYTES]);

impl SessionToken {
    /// Wraps raw token bytes (for example, read back from a RESUME frame).
    pub const fn from_bytes(bytes: [u8; SESSION_TOKEN_BYTES]) -> Self {
        Self(bytes)
    }

    /// A fresh token from the operating-system random source.
    pub fn random() -> Self {
        Self(rand::random::<[u8; SESSION_TOKEN_BYTES]>())
    }

    /// The raw token bytes, for writing onto the wire.
    pub const fn as_bytes(&self) -> &[u8; SESSION_TOKEN_BYTES] {
        &self.0
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionToken(<redacted>)")
    }
}

/// A RESUME request: the session token, the per-stream highest contiguous
/// delivered sequence, and the identity key's signature over both.
#[derive(Clone, PartialEq, Eq)]
pub struct ResumeRequest {
    token: SessionToken,
    delivered: Vec<(u32, u64)>,
    signature: [u8; RESUME_SIGNATURE_BYTES],
}

impl fmt::Debug for ResumeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResumeRequest")
            .field("token", &self.token)
            .field("streams", &self.delivered.len())
            .finish_non_exhaustive()
    }
}

impl ResumeRequest {
    /// Signs a RESUME for `token` with the endpoint identity key.
    pub fn sign(
        token: SessionToken,
        delivered: Vec<(u32, u64)>,
        identity: &SigningKey,
    ) -> Result<Self, ResumeError> {
        if delivered.len() > MAX_RESUME_STREAMS {
            return Err(ResumeError::Malformed);
        }
        let signature = identity
            .sign(&signed_message(&token, &delivered))
            .to_bytes();
        Ok(Self {
            token,
            delivered,
            signature,
        })
    }

    /// The session token this request names.
    pub const fn token(&self) -> &SessionToken {
        &self.token
    }

    /// The delivered-up-to vector, in request order.
    pub fn delivered(&self) -> &[(u32, u64)] {
        &self.delivered
    }

    /// Encodes the RESUME payload:
    /// token ‖ count (u32 BE) ‖ (stream u32 BE ‖ delivered u64 BE)* ‖ signature.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = unsigned_body(&self.token, &self.delivered);
        out.extend_from_slice(&self.signature);
        out
    }

    /// Decodes a RESUME payload. Any length or count mismatch is `Malformed`.
    pub fn decode(bytes: &[u8]) -> Result<Self, ResumeError> {
        let (token, rest) = bytes
            .split_first_chunk::<SESSION_TOKEN_BYTES>()
            .ok_or(ResumeError::Malformed)?;
        let (count, rest) = rest
            .split_first_chunk::<COUNT_BYTES>()
            .ok_or(ResumeError::Malformed)?;
        let count = usize::try_from(u32::from_be_bytes(*count))
            .map_err(|_overflow| ResumeError::Malformed)?;
        if count > MAX_RESUME_STREAMS {
            return Err(ResumeError::Malformed);
        }
        let entries_len = count * ENTRY_BYTES;
        if rest.len() != entries_len + RESUME_SIGNATURE_BYTES {
            return Err(ResumeError::Malformed);
        }
        let (entries, signature) = rest.split_at(entries_len);
        let signature = signature
            .first_chunk::<RESUME_SIGNATURE_BYTES>()
            .ok_or(ResumeError::Malformed)?;
        let delivered = entries
            .as_chunks::<ENTRY_BYTES>()
            .0
            .iter()
            .map(|entry| {
                let (stream, seq) = entry
                    .split_first_chunk::<4>()
                    .ok_or(ResumeError::Malformed)?;
                let seq = seq.first_chunk::<8>().ok_or(ResumeError::Malformed)?;
                Ok((u32::from_be_bytes(*stream), u64::from_be_bytes(*seq)))
            })
            .collect::<Result<Vec<_>, ResumeError>>()?;
        Ok(Self {
            token: SessionToken(*token),
            delivered,
            signature: *signature,
        })
    }

    /// The leg-level RESUME frame carrying this request.
    pub fn to_frame(&self) -> Result<Frame, ResumeError> {
        Frame::new(FrameType::Resume, 0, 0, self.encode())
            .map_err(|_invalid| ResumeError::Malformed)
    }

    /// Reads a request from a RESUME frame.
    pub fn from_frame(frame: &Frame) -> Result<Self, ResumeError> {
        if frame.ty != FrameType::Resume || frame.stream_id != 0 || frame.seq != 0 {
            return Err(ResumeError::Malformed);
        }
        Self::decode(&frame.payload)
    }

    fn verify(&self, identity: &VerifyingKey) -> bool {
        identity
            .verify_strict(
                &signed_message(&self.token, &self.delivered),
                &Signature::from_bytes(&self.signature),
            )
            .is_ok()
    }
}

/// A broker's accepted RESUME boundary: the highest contiguous sequence the
/// broker will deliver in this replay batch for each restored stream.
///
/// Wire payload: stream count (`u32` big-endian), followed by sorted
/// `(stream ID u32, replay-through sequence u64)` pairs, all big-endian.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeAck {
    replay_through: Vec<(u32, u64)>,
}

impl ResumeAck {
    /// Builds the replay high-water vector from the accepted request and the
    /// exact unacknowledged DATA frames returned by the registry.
    pub fn from_replay(request: &ResumeRequest, replay: &[Frame]) -> Result<Self, ResumeError> {
        let mut replay_through = request.delivered.clone();
        replay_through.sort_unstable_by_key(|&(stream_id, _)| stream_id);
        let mut previous: Option<u32> = None;
        for &(stream_id, _) in &replay_through {
            if stream_id == 0 {
                return Err(ResumeError::Malformed);
            }
            if previous == Some(stream_id) {
                return Err(ResumeError::DuplicateStream { stream_id });
            }
            previous = Some(stream_id);
        }
        for frame in replay {
            if frame.ty != FrameType::Data || frame.stream_id == 0 {
                return Err(ResumeError::Malformed);
            }
            let Ok(index) =
                replay_through.binary_search_by_key(&frame.stream_id, |&(stream_id, _)| stream_id)
            else {
                return Err(ResumeError::MissingStream {
                    stream_id: frame.stream_id,
                });
            };
            if let Some((_, through)) = replay_through.get_mut(index) {
                *through = (*through).max(frame.seq);
            }
        }
        Ok(Self { replay_through })
    }

    /// Highest sequence included in this replay batch per stream, sorted by
    /// leg-local stream ID. A value equal to the delivered position means
    /// that stream has no DATA frame to replay.
    pub fn replay_through(&self) -> &[(u32, u64)] {
        &self.replay_through
    }

    /// Encodes this acknowledgement as a leg-level RESUME_ACK frame.
    pub fn to_frame(&self) -> Result<Frame, ResumeError> {
        if self.replay_through.len() > MAX_RESUME_STREAMS
            || self
                .replay_through
                .iter()
                .any(|(stream_id, _)| *stream_id == 0)
            || !self
                .replay_through
                .windows(2)
                .all(|pair| pair[0].0 < pair[1].0)
        {
            return Err(ResumeError::Malformed);
        }
        let count =
            u32::try_from(self.replay_through.len()).map_err(|_overflow| ResumeError::Malformed)?;
        let mut payload = Vec::with_capacity(COUNT_BYTES + self.replay_through.len() * ENTRY_BYTES);
        payload.extend_from_slice(&count.to_be_bytes());
        for (stream_id, sequence) in &self.replay_through {
            payload.extend_from_slice(&stream_id.to_be_bytes());
            payload.extend_from_slice(&sequence.to_be_bytes());
        }
        Frame::new(FrameType::ResumeAck, 0, 0, payload).map_err(|_invalid| ResumeError::Malformed)
    }

    /// Decodes and validates a leg-level RESUME_ACK frame.
    pub fn from_frame(frame: &Frame) -> Result<Self, ResumeError> {
        if frame.ty != FrameType::ResumeAck || frame.stream_id != 0 || frame.seq != 0 {
            return Err(ResumeError::Malformed);
        }
        let (count, entries) = frame
            .payload
            .split_first_chunk::<COUNT_BYTES>()
            .ok_or(ResumeError::Malformed)?;
        let count = usize::try_from(u32::from_be_bytes(*count))
            .map_err(|_overflow| ResumeError::Malformed)?;
        if count > MAX_RESUME_STREAMS || entries.len() != count * ENTRY_BYTES {
            return Err(ResumeError::Malformed);
        }
        let mut replay_through = Vec::with_capacity(count);
        for entry in entries.as_chunks::<ENTRY_BYTES>().0 {
            let (stream_id, sequence) = entry
                .split_first_chunk::<4>()
                .ok_or(ResumeError::Malformed)?;
            let sequence = sequence.first_chunk::<8>().ok_or(ResumeError::Malformed)?;
            let stream_id = u32::from_be_bytes(*stream_id);
            if stream_id == 0
                || replay_through
                    .last()
                    .is_some_and(|(previous, _)| *previous >= stream_id)
            {
                return Err(ResumeError::Malformed);
            }
            replay_through.push((stream_id, u64::from_be_bytes(*sequence)));
        }
        Ok(Self { replay_through })
    }
}

fn write_unsigned_body(out: &mut Vec<u8>, token: &SessionToken, delivered: &[(u32, u64)]) {
    out.extend_from_slice(token.as_bytes());
    let count = u32::try_from(delivered.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&count.to_be_bytes());
    for (stream, seq) in delivered {
        out.extend_from_slice(&stream.to_be_bytes());
        out.extend_from_slice(&seq.to_be_bytes());
    }
}

fn unsigned_body(token: &SessionToken, delivered: &[(u32, u64)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(FIXED_BYTES + delivered.len() * ENTRY_BYTES);
    write_unsigned_body(&mut out, token, delivered);
    out
}

fn signed_message(token: &SessionToken, delivered: &[(u32, u64)]) -> Vec<u8> {
    let mut message = Vec::with_capacity(
        RESUME_DOMAIN.len() + SESSION_TOKEN_BYTES + COUNT_BYTES + delivered.len() * ENTRY_BYTES,
    );
    message.extend_from_slice(RESUME_DOMAIN);
    write_unsigned_body(&mut message, token, delivered);
    message
}

/// Why a session operation or RESUME was refused. Never carries token bytes
/// or payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeError {
    /// The RESUME frame or payload is not well formed.
    Malformed,
    /// No live session holds this token (never issued, or already discarded).
    UnknownSession,
    /// A session already holds this token.
    TokenInUse,
    /// The leg authenticated as a different identity than the token's.
    IdentityMismatch,
    /// The signature does not verify under the session's identity key.
    BadSignature,
    /// The resume window closed; the session has been discarded.
    WindowExpired,
    /// The vector names a stream more than once.
    DuplicateStream {
        /// The repeated stream.
        stream_id: u32,
    },
    /// An open stream is missing from the vector.
    MissingStream {
        /// The stream with no entry.
        stream_id: u32,
    },
    /// The replay buffer refused one entry.
    Replay {
        /// The stream whose entry was refused.
        stream_id: u32,
        /// The replay buffer's reason.
        error: ReplayError,
    },
}

impl fmt::Display for ResumeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("malformed RESUME"),
            Self::UnknownSession => f.write_str("unknown session"),
            Self::TokenInUse => f.write_str("session token already in use"),
            Self::IdentityMismatch => f.write_str("leg identity does not match the session"),
            Self::BadSignature => f.write_str("RESUME signature does not verify"),
            Self::WindowExpired => f.write_str("resume window expired"),
            Self::DuplicateStream { stream_id } => {
                write!(f, "stream {stream_id} appears more than once")
            }
            Self::MissingStream { stream_id } => write!(f, "stream {stream_id} is missing"),
            Self::Replay { stream_id, error } => {
                write!(f, "stream {stream_id} cannot resume: {error:?}")
            }
        }
    }
}

impl std::error::Error for ResumeError {}

#[derive(Debug)]
struct Session {
    identity: VerifyingKey,
    replay: ReplayBuffer,
    priorities: HashMap<u32, StreamPriority>,
    dead: Option<ResumeWindow>,
}

/// The broker's in-memory sessions, keyed by opaque token.
#[derive(Debug, Default)]
pub struct SessionRegistry {
    sessions: HashMap<SessionToken, Session>,
}

impl SessionRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Binds `token` to the identity that authenticated a new leg.
    pub fn issue(
        &mut self,
        identity: VerifyingKey,
        token: SessionToken,
    ) -> Result<(), ResumeError> {
        if self.sessions.contains_key(&token) {
            return Err(ResumeError::TokenInUse);
        }
        self.sessions.insert(
            token,
            Session {
                identity,
                replay: ReplayBuffer::new(),
                priorities: HashMap::new(),
                dead: None,
            },
        );
        Ok(())
    }

    /// Issues a fresh random token bound to `identity`.
    pub fn issue_random(&mut self, identity: VerifyingKey) -> SessionToken {
        loop {
            let token = SessionToken::random();
            if self.issue(identity, token).is_ok() {
                return token;
            }
        }
    }

    /// The replay buffer for a live session's leg.
    pub fn replay_mut(&mut self, token: &SessionToken) -> Option<&mut ReplayBuffer> {
        self.sessions
            .get_mut(token)
            .map(|session| &mut session.replay)
    }

    /// Opens a replay stream with the priority negotiated for the session.
    pub fn open_stream(
        &mut self,
        token: &SessionToken,
        stream_id: u32,
        priority: StreamPriority,
    ) -> bool {
        let Some(session) = self.sessions.get_mut(token) else {
            return false;
        };
        if !session.replay.open_stream(stream_id) {
            return false;
        }
        session.priorities.insert(stream_id, priority);
        true
    }

    /// Priority restored for one stream on a resumed leg.
    pub fn stream_priority(&self, token: &SessionToken, stream_id: u32) -> Option<StreamPriority> {
        self.sessions
            .get(token)
            .and_then(|session| session.priorities.get(&stream_id).copied())
    }

    /// Records that the session's leg died at `now`, opening its resume
    /// window. A second call keeps the earlier death. Returns false for an
    /// unknown token.
    pub fn mark_dead(&mut self, token: &SessionToken, now: Duration) -> bool {
        let Some(session) = self.sessions.get_mut(token) else {
            return false;
        };
        session
            .dead
            .get_or_insert_with(|| ResumeWindow::opened_at(now));
        true
    }

    /// Discards every session whose resume window closed by `now`, returning
    /// how many were dropped.
    pub fn expire(&mut self, now: Duration) -> usize {
        let before = self.sessions.len();
        self.sessions
            .retain(|_, session| session.dead.is_none_or(|window| window.is_open(now)));
        before - self.sessions.len()
    }

    /// Number of sessions held in memory.
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    /// Whether no sessions are held.
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Number of sessions currently holding a live leg (not waiting for resume).
    pub fn active_count(&self) -> usize {
        self.sessions
            .values()
            .filter(|session| session.dead.is_none())
            .count()
    }

    /// Number of disconnected sessions currently inside their resume window.
    pub fn dead_count(&self) -> usize {
        self.sessions
            .values()
            .filter(|session| session.dead.is_some())
            .count()
    }

    /// Validates a RESUME arriving on a leg that authenticated as
    /// `authenticated`, and on success returns the unacknowledged DATA tail
    /// ordered by stream then sequence. Nothing changes unless every check
    /// passes, except that an expired session is discarded.
    pub fn resume(
        &mut self,
        request: &ResumeRequest,
        authenticated: &VerifyingKey,
        now: Duration,
    ) -> Result<Vec<Frame>, ResumeError> {
        let session = self
            .sessions
            .get(&request.token)
            .ok_or(ResumeError::UnknownSession)?;
        if session.dead.is_some_and(|window| !window.is_open(now)) {
            self.sessions.remove(&request.token);
            return Err(ResumeError::WindowExpired);
        }
        if session.identity != *authenticated {
            return Err(ResumeError::IdentityMismatch);
        }
        if !request.verify(&session.identity) {
            return Err(ResumeError::BadSignature);
        }
        let mut ordered = request.delivered.clone();
        ordered.sort_unstable_by_key(|&(stream_id, _)| stream_id);
        let mut previous: Option<u32> = None;
        for &(stream_id, delivered) in &ordered {
            if previous == Some(stream_id) {
                return Err(ResumeError::DuplicateStream { stream_id });
            }
            previous = Some(stream_id);
            session
                .replay
                .check_resume(stream_id, delivered)
                .map_err(|error| ResumeError::Replay { stream_id, error })?;
        }
        if let Some(stream_id) = session
            .replay
            .stream_ids()
            .into_iter()
            .find(|stream_id| {
                ordered
                    .binary_search_by_key(stream_id, |&(seen_id, _)| seen_id)
                    .is_err()
            })
        {
            return Err(ResumeError::MissingStream { stream_id });
        }

        let session = self
            .sessions
            .get_mut(&request.token)
            .ok_or(ResumeError::UnknownSession)?;
        let mut frames = Vec::new();
        for (stream_id, delivered) in ordered {
            frames.extend(
                session
                    .replay
                    .resume_stream(stream_id, delivered)
                    .map_err(|error| ResumeError::Replay { stream_id, error })?,
            );
        }
        session.dead = None;
        Ok(frames)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use ed25519_dalek::SigningKey;
    use proptest::prelude::*;

    use super::{
        MAX_RESUME_STREAMS, ResumeAck, ResumeError, ResumeRequest, SessionRegistry, SessionToken,
    };
    use crate::serve_proxy::{Frame, FrameType};
    use crate::serve_proxy_keepalive::RESUME_WINDOW;
    use crate::serve_proxy_resume::ReplayError;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn token(byte: u8) -> SessionToken {
        SessionToken::from_bytes([byte; 32])
    }

    /// A registry with one session: streams 1 and 2, three and one frames.
    fn registry(identity: &SigningKey) -> (SessionRegistry, SessionToken) {
        let mut registry = SessionRegistry::new();
        let tok = token(7);
        registry.issue(identity.verifying_key(), tok).unwrap();
        let replay = registry.replay_mut(&tok).unwrap();
        assert!(replay.open_stream(1));
        assert!(replay.open_stream(2));
        for seq in 1..=3 {
            replay
                .record_sent(Frame::data(1, seq, vec![u8::try_from(seq).unwrap(); 4]).unwrap())
                .unwrap();
        }
        replay
            .record_sent(Frame::data(2, 1, b"two".to_vec()).unwrap())
            .unwrap();
        (registry, tok)
    }

    fn seqs(frames: &[Frame]) -> Vec<(u32, u64)> {
        frames.iter().map(|f| (f.stream_id, f.seq)).collect()
    }

    fn snapshot(registry: &mut SessionRegistry, tok: &SessionToken) -> Vec<(u32, u64, u64, u64)> {
        let replay = registry.replay_mut(tok).unwrap();
        replay
            .stream_ids()
            .into_iter()
            .map(|id| {
                (
                    id,
                    replay.delivered_up_to(id).unwrap(),
                    replay.last_sent(id).unwrap(),
                    replay.stream_buffered_bytes(id).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn signed_resume_replays_exact_tail_in_stream_order() {
        let identity = key(1);
        let (mut registry, tok) = registry(&identity);
        assert!(registry.mark_dead(&tok, Duration::from_secs(10)));
        let request = ResumeRequest::sign(tok, vec![(2, 0), (1, 1)], &identity).unwrap();
        let frames = registry
            .resume(&request, &identity.verifying_key(), Duration::from_secs(20))
            .unwrap();
        assert_eq!(seqs(&frames), vec![(1, 2), (1, 3), (2, 1)]);
        assert_eq!(frames[0].payload, vec![2; 4]);
    }

    #[test]
    fn token_alone_is_not_a_credential() {
        let identity = key(1);
        let thief = key(2);
        let (mut registry, tok) = registry(&identity);
        let before = snapshot(&mut registry, &tok);

        // The thief signs with its own key and authenticates as itself.
        let stolen = ResumeRequest::sign(tok, vec![(1, 3), (2, 1)], &thief).unwrap();
        assert_eq!(
            registry.resume(&stolen, &thief.verifying_key(), Duration::ZERO),
            Err(ResumeError::IdentityMismatch)
        );
        // The thief claims the victim's identity but cannot sign for it.
        assert_eq!(
            registry.resume(&stolen, &identity.verifying_key(), Duration::ZERO),
            Err(ResumeError::BadSignature)
        );
        assert_eq!(snapshot(&mut registry, &tok), before);
    }

    #[test]
    fn tampered_vector_fails_signature() {
        let identity = key(1);
        let (mut registry, tok) = registry(&identity);
        let mut payload = ResumeRequest::sign(tok, vec![(1, 1), (2, 0)], &identity)
            .unwrap()
            .encode();
        // Flip the low byte of stream 1's delivered sequence (1 -> 0).
        let at = 32 + 4 + 4 + 7;
        payload[at] ^= 1;
        let tampered = ResumeRequest::decode(&payload).unwrap();
        assert_eq!(tampered.delivered(), &[(1, 0), (2, 0)]);
        assert_eq!(
            registry.resume(&tampered, &identity.verifying_key(), Duration::ZERO),
            Err(ResumeError::BadSignature)
        );
    }

    #[test]
    fn signature_is_bound_to_the_token() {
        let identity = key(1);
        let (mut registry, tok) = registry(&identity);
        registry.issue(identity.verifying_key(), token(8)).unwrap();
        let other = ResumeRequest::sign(token(8), vec![(1, 0), (2, 0)], &identity).unwrap();
        let mut payload = other.encode();
        payload[..32].copy_from_slice(tok.as_bytes());
        let swapped = ResumeRequest::decode(&payload).unwrap();
        assert_eq!(
            registry.resume(&swapped, &identity.verifying_key(), Duration::ZERO),
            Err(ResumeError::BadSignature)
        );
    }

    #[test]
    fn window_is_five_minutes_from_leg_death() {
        let identity = key(1);
        let died = Duration::from_secs(100);
        let request = |tok| ResumeRequest::sign(tok, vec![(1, 0), (2, 0)], &identity).unwrap();

        let (mut open, tok) = registry(&identity);
        open.mark_dead(&tok, died);
        // A later mark keeps the earlier death.
        open.mark_dead(&tok, died + Duration::from_secs(60));
        let just_inside = died + RESUME_WINDOW - Duration::from_millis(1);
        assert!(
            open.resume(&request(tok), &identity.verifying_key(), just_inside)
                .is_ok()
        );

        let (mut closed, tok) = registry(&identity);
        closed.mark_dead(&tok, died);
        assert_eq!(
            closed.resume(
                &request(tok),
                &identity.verifying_key(),
                died + RESUME_WINDOW
            ),
            Err(ResumeError::WindowExpired)
        );
        assert!(closed.is_empty());
        assert_eq!(
            closed.resume(
                &request(tok),
                &identity.verifying_key(),
                died + RESUME_WINDOW
            ),
            Err(ResumeError::UnknownSession)
        );
    }

    #[test]
    fn resume_clears_death_and_expire_drops_only_closed_windows() {
        let identity = key(1);
        let (mut registry, tok) = registry(&identity);
        registry.issue(identity.verifying_key(), token(9)).unwrap();
        registry.mark_dead(&tok, Duration::ZERO);
        registry.mark_dead(&token(9), Duration::ZERO);
        let request = ResumeRequest::sign(tok, vec![(1, 0), (2, 0)], &identity).unwrap();
        registry
            .resume(&request, &identity.verifying_key(), Duration::from_secs(1))
            .unwrap();
        assert_eq!(registry.expire(RESUME_WINDOW), 1);
        assert_eq!(registry.len(), 1);
        assert!(registry.replay_mut(&tok).is_some());
        assert!(!registry.mark_dead(&token(9), RESUME_WINDOW));
    }

    #[test]
    fn vector_errors_are_atomic() {
        let identity = key(1);
        let (mut registry, tok) = registry(&identity);
        let before = snapshot(&mut registry, &tok);
        let cases = [
            (
                vec![(1, 2), (1, 2), (2, 0)],
                ResumeError::DuplicateStream { stream_id: 1 },
            ),
            (vec![(1, 2)], ResumeError::MissingStream { stream_id: 2 }),
            (
                vec![(1, 2), (2, 0), (5, 0)],
                ResumeError::Replay {
                    stream_id: 5,
                    error: ReplayError::UnknownStream,
                },
            ),
            (
                vec![(1, 2), (2, 2)],
                ResumeError::Replay {
                    stream_id: 2,
                    error: ReplayError::AcknowledgementAhead {
                        sent: 1,
                        acknowledged: 2,
                    },
                },
            ),
        ];
        for (vector, expected) in cases {
            let request = ResumeRequest::sign(tok, vector, &identity).unwrap();
            assert_eq!(
                registry.resume(&request, &identity.verifying_key(), Duration::ZERO),
                Err(expected)
            );
            assert_eq!(snapshot(&mut registry, &tok), before);
        }
    }

    #[test]
    fn acknowledgement_cannot_regress_across_resumes() {
        let identity = key(1);
        let (mut registry, tok) = registry(&identity);
        let first = ResumeRequest::sign(tok, vec![(1, 2), (2, 1)], &identity).unwrap();
        let frames = registry
            .resume(&first, &identity.verifying_key(), Duration::ZERO)
            .unwrap();
        assert_eq!(seqs(&frames), vec![(1, 3)]);
        let replayed_old = ResumeRequest::sign(tok, vec![(1, 1), (2, 1)], &identity).unwrap();
        assert_eq!(
            registry.resume(&replayed_old, &identity.verifying_key(), Duration::ZERO),
            Err(ResumeError::Replay {
                stream_id: 1,
                error: ReplayError::AcknowledgementRegressed {
                    delivered: 2,
                    acknowledged: 1,
                },
            })
        );
    }

    #[test]
    fn issue_refuses_duplicate_tokens_and_random_tokens_differ() {
        let identity = key(1);
        let mut registry = SessionRegistry::new();
        registry.issue(identity.verifying_key(), token(1)).unwrap();
        assert_eq!(
            registry.issue(key(2).verifying_key(), token(1)),
            Err(ResumeError::TokenInUse)
        );
        let a = registry.issue_random(identity.verifying_key());
        let b = registry.issue_random(identity.verifying_key());
        assert_ne!(a, b);
        assert_eq!(registry.len(), 3);
    }

    #[test]
    fn debug_and_errors_never_show_token_bytes() {
        let identity = key(1);
        let tok = token(0xab);
        let request = ResumeRequest::sign(tok, vec![(1, 0)], &identity).unwrap();
        let mut registry = SessionRegistry::new();
        registry.issue(identity.verifying_key(), tok).unwrap();
        let rendered = format!("{tok:?} {request:?}");
        assert_eq!(
            rendered,
            "SessionToken(<redacted>) ResumeRequest { token: SessionToken(<redacted>), streams: 1, .. }"
        );
        assert!(!format!("{registry:?}").contains("171, 171"));
        let error = ResumeError::Replay {
            stream_id: 3,
            error: ReplayError::UnknownStream,
        };
        assert_eq!(error.to_string(), "stream 3 cannot resume: UnknownStream");
    }

    #[test]
    fn malformed_payloads_and_frames_are_refused() {
        let identity = key(1);
        let request = ResumeRequest::sign(token(1), vec![(1, 5), (2, 6)], &identity).unwrap();
        let payload = request.encode();
        for cut in 0..payload.len() {
            assert_eq!(
                ResumeRequest::decode(&payload[..cut]),
                Err(ResumeError::Malformed),
                "cut {cut}"
            );
        }
        let mut extra = payload.clone();
        extra.push(0);
        assert_eq!(ResumeRequest::decode(&extra), Err(ResumeError::Malformed));
        let mut huge = payload;
        huge[32..36].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(ResumeRequest::decode(&huge), Err(ResumeError::Malformed));

        let ping = Frame::new(FrameType::Ping, 0, 0, Vec::new()).unwrap();
        assert_eq!(
            ResumeRequest::from_frame(&ping),
            Err(ResumeError::Malformed)
        );
        assert_eq!(
            ResumeRequest::sign(token(1), vec![(1, 0); MAX_RESUME_STREAMS + 1], &identity),
            Err(ResumeError::Malformed)
        );
        let largest =
            ResumeRequest::sign(token(1), vec![(1, 0); MAX_RESUME_STREAMS], &identity).unwrap();
        let frame = largest.to_frame().unwrap();
        assert_eq!(ResumeRequest::from_frame(&frame).unwrap(), largest);
    }

    #[test]
    fn registry_counts_active_and_dead_sessions_and_ack_rejects_bad_vectors() {
        let identity = key(1);
        let (mut registry, tok) = registry(&identity);
        let second = token(11);
        registry.issue(identity.verifying_key(), second).unwrap();
        assert_eq!(registry.active_count(), 2);
        assert_eq!(registry.dead_count(), 0);

        assert!(registry.mark_dead(&tok, Duration::from_secs(5)));
        assert_eq!(registry.active_count(), 1);
        assert_eq!(registry.dead_count(), 1);

        let dup_req = ResumeRequest::sign(tok, vec![(2, 0), (2, 1)], &identity).unwrap();
        assert_eq!(
            ResumeAck::from_replay(&dup_req, &[]),
            Err(ResumeError::DuplicateStream { stream_id: 2 })
        );
        let zero_req = ResumeRequest::sign(tok, vec![(0, 0), (1, 1)], &identity).unwrap();
        assert_eq!(
            ResumeAck::from_replay(&zero_req, &[]),
            Err(ResumeError::Malformed)
        );
    }

    proptest! {
        #[test]
        fn frame_round_trip(
            tok in any::<[u8; 32]>(),
            vector in prop::collection::vec((any::<u32>(), any::<u64>()), 0..64),
            seed in any::<[u8; 32]>(),
        ) {
            let identity = SigningKey::from_bytes(&seed);
            let request =
                ResumeRequest::sign(SessionToken::from_bytes(tok), vector, &identity).unwrap();
            let wire = request.to_frame().unwrap().encode().unwrap();
            let (frame, used) = Frame::decode_prefix(&wire).unwrap().unwrap();
            prop_assert_eq!(used, wire.len());
            let decoded = ResumeRequest::from_frame(&frame).unwrap();
            prop_assert!(decoded.verify(&identity.verifying_key()));
            prop_assert_eq!(decoded, request);
        }

        #[test]
        fn accepted_resume_equals_model_suffix(
            sent in prop::collection::btree_map(1u32..6, 0u64..8, 1..5),
            acks in prop::collection::vec(0u64..10, 5),
        ) {
            let identity = key(3);
            let mut registry = SessionRegistry::new();
            let tok = token(4);
            registry.issue(identity.verifying_key(), tok).unwrap();
            let replay = registry.replay_mut(&tok).unwrap();
            let mut model: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
            for (&stream, &count) in &sent {
                prop_assert!(replay.open_stream(stream));
                for seq in 1..=count {
                    replay.record_sent(Frame::data(stream, seq, vec![0; 3]).unwrap()).unwrap();
                }
                model.insert(stream, (1..=count).collect());
            }
            let vector: Vec<(u32, u64)> = sent
                .keys()
                .rev()
                .zip(&acks)
                .map(|(&stream, &ack)| (stream, ack))
                .collect();
            let request = ResumeRequest::sign(tok, vector.clone(), &identity).unwrap();
            let valid = vector.iter().all(|(stream, ack)| *ack <= sent[stream]);
            let result = registry.resume(&request, &identity.verifying_key(), Duration::ZERO);
            if valid {
                let expected: Vec<(u32, u64)> = model
                    .iter()
                    .flat_map(|(&stream, seqs)| {
                        let ack = vector.iter().find(|(s, _)| *s == stream).unwrap().1;
                        seqs.iter().filter(move |&&seq| seq > ack).map(move |&seq| (stream, seq))
                    })
                    .collect();
                prop_assert_eq!(seqs(&result.unwrap()), expected);
            } else {
                let is_ahead = matches!(
                    result,
                    Err(ResumeError::Replay { error: ReplayError::AcknowledgementAhead { .. }, .. })
                );
                prop_assert!(is_ahead);
                for (&stream, &count) in &sent {
                    let replay = registry.replay_mut(&tok).unwrap();
                    prop_assert_eq!(replay.delivered_up_to(stream), Some(0));
                    prop_assert_eq!(replay.last_sent(stream), Some(count));
                }
            }
        }
    }
}
