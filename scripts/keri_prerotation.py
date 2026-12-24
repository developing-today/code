#!/usr/bin/env python3
"""KERI pre-rotation commitment core (#22025, IDEA-0638/0632).

Pure core for pre-rotation commitments and threshold archive-KEK
recovery: each keyset state commits to the digest of its successor
key before that key is used, so a stolen active key cannot rotate
to an attacker key.  Rotation is accepted only when the revealed
key hashes to the prior commitment and the sequence advances by
exactly one.  Threshold recovery requires m distinct shares of n
with no duplicate share indices.  Key storage, FROST/Shamir math
and guided drills stay with the umbrella; digests here are SHA-256
over the canonical key bytes (host binds BLAKE3).
"""

import hashlib
from dataclasses import dataclass


class KeriError(ValueError):
    """Broken pre-rotation chain or threshold set."""


def key_digest(key_bytes):
    if not isinstance(key_bytes, (bytes, bytearray)) or not key_bytes:
        raise KeriError("key material must be non-empty bytes")
    return hashlib.sha256(bytes(key_bytes)).hexdigest()


@dataclass(frozen=True)
class KeyState:
    identity_id: str      # stable inception identity, never rotates
    sequence: int         # 0 at inception, +1 per rotation
    current_digest: str   # digest of the active key
    next_digest: str      # pre-rotation commitment to the successor


def incept(identity_id, current_key, next_key):
    if not identity_id:
        raise KeriError("inception needs a stable identity_id")
    if bytes(current_key) == bytes(next_key):
        raise KeriError("successor key must differ from the active key")
    return KeyState(identity_id, 0, key_digest(current_key),
                    key_digest(next_key))


def rotate(state, revealed_key, new_next_key):
    """Accept a rotation only against the prior commitment."""
    if key_digest(revealed_key) != state.next_digest:
        raise KeriError("revealed key does not match pre-rotation commitment")
    if bytes(revealed_key) == bytes(new_next_key):
        raise KeriError("successor key must differ from the revealed key")
    return KeyState(state.identity_id, state.sequence + 1,
                    state.next_digest, key_digest(new_next_key))


def verify_chain(states):
    """A presented history must be one identity, gap-free, linked."""
    if not states:
        raise KeriError("empty key history")
    first = states[0]
    if first.sequence != 0:
        raise KeriError("history must start at inception (sequence 0)")
    for prev, cur in zip(states, states[1:]):
        if cur.identity_id != first.identity_id:
            raise KeriError("identity_id changed across rotation")
        if cur.sequence != prev.sequence + 1:
            raise KeriError("sequence gap or replay in key history")
        if cur.current_digest != prev.next_digest:
            raise KeriError("rotation not bound to prior commitment")
    return states[-1]


def check_threshold(shares, *, threshold, total):
    """Validate an m-of-n recovery share set before reconstruction.

    shares: iterable of (index, share_bytes).  Indices are 1..n,
    distinct; at least `threshold` shares must be present.  Returns
    the sorted share indices accepted.
    """
    if not (1 <= threshold <= total):
        raise KeriError("threshold must satisfy 1 <= m <= n")
    seen = {}
    for index, blob in shares:
        if not (1 <= index <= total):
            raise KeriError(f"share index {index} outside 1..{total}")
        if index in seen:
            raise KeriError(f"duplicate share index {index}")
        if not blob:
            raise KeriError(f"share {index} is empty")
        seen[index] = blob
    if len(seen) < threshold:
        raise KeriError(
            f"{len(seen)} shares below threshold {threshold}")
    return tuple(sorted(seen))


def _demo():
    s0 = incept("id:demo", b"key-a", b"key-b")
    s1 = rotate(s0, b"key-b", b"key-c")
    assert verify_chain([s0, s1]).sequence == 1
    assert check_threshold([(2, b"x"), (1, b"y")], threshold=2, total=3) == (1, 2)
    print("keri_prerotation ok")


if __name__ == "__main__":
    _demo()
