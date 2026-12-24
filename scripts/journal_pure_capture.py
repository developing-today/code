#!/usr/bin/env python3
"""L3 JournalPure nondeterminism capture core (#22001, IDEA-0624).

Host-mediated capture of everything a guest update must not invent:
``time.now``, ``time.tick``, ``random.u64``, the ``players`` roster and
host numeric kernel results.  Each captured value becomes a signed,
hash-chained journal entry *before* the guest sees it.  Replay mode
serves only recorded values in order -- a live effect request, a kind
mismatch or a sequence gap is a ``JournalDivergenceError``, never a
fresh sample.  Periodic signed checkpoints (every K entries) bound
cold-join / time-travel replay to at most K entries past the latest
checkpoint.
"""

from __future__ import annotations

import hashlib
import hmac
import json

CAPTURE_KINDS = ("time.now", "time.tick", "random.u64", "players",
                 "host.kernel")
GENESIS = "0" * 64


class JournalDivergenceError(RuntimeError):
    """Replay asked for something the journal does not contain."""


def _digest(payload: dict) -> str:
    return hashlib.sha256(json.dumps(
        payload, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


class CaptureJournal:
    """Append-only signed capture journal with periodic checkpoints."""

    def __init__(self, *, key: bytes, checkpoint_every: int = 64):
        if checkpoint_every <= 0:
            raise ValueError("checkpoint_every must be > 0")
        self._key = key
        self.checkpoint_every = checkpoint_every
        self.entries: list[dict] = []
        self.checkpoints: list[dict] = []

    def _sign(self, payload: dict) -> str:
        return hmac.new(self._key, b"id.journal-pure/v1\x00" +
                        json.dumps(payload, sort_keys=True,
                                   separators=(",", ":")).encode(),
                        hashlib.sha256).hexdigest()

    def capture(self, kind: str, value, *, state_digest: str = "") -> dict:
        if kind not in CAPTURE_KINDS:
            raise JournalDivergenceError(f"uncapturable kind: {kind!r}")
        entry = {
            "seq": len(self.entries),
            "kind": kind,
            "value": value,
            "prev": self.entries[-1]["digest"] if self.entries else GENESIS,
        }
        entry["digest"] = _digest(entry)
        entry["sig"] = self._sign(entry)
        self.entries.append(entry)
        if len(self.entries) % self.checkpoint_every == 0:
            checkpoint = {
                "through_seq": entry["seq"],
                "head_digest": entry["digest"],
                "state_digest": state_digest,
            }
            checkpoint["sig"] = self._sign(checkpoint)
            self.checkpoints.append(checkpoint)
        return entry

    def verify_chain(self, *, from_checkpoint: dict | None = None) -> int:
        """Verify signatures + hash chain; returns entries verified."""
        if from_checkpoint is not None:
            expected = self._sign({k: v for k, v in from_checkpoint.items()
                                   if k != "sig"})
            if not hmac.compare_digest(from_checkpoint.get("sig", ""),
                                       expected):
                raise JournalDivergenceError("checkpoint signature mismatch")
            start = from_checkpoint["through_seq"] + 1
            prev = from_checkpoint["head_digest"]
        else:
            start, prev = 0, GENESIS
        verified = 0
        for entry in self.entries[start:]:
            body = {k: v for k, v in entry.items() if k != "sig"}
            if entry["prev"] != prev or entry["digest"] != _digest(
                    {k: v for k, v in body.items() if k != "digest"}):
                raise JournalDivergenceError(
                    f"hash chain broken at seq {entry['seq']}")
            if not hmac.compare_digest(entry["sig"], self._sign(body)):
                raise JournalDivergenceError(
                    f"entry signature mismatch at seq {entry['seq']}")
            prev = entry["digest"]
            verified += 1
        return verified

    def replay_bound(self) -> int:
        """Entries a cold join must replay past the latest checkpoint."""
        if not self.checkpoints:
            return len(self.entries)
        return len(self.entries) - (self.checkpoints[-1]["through_seq"] + 1)


class ReplayCursor:
    """Serves recorded values in order; live effects are divergence."""

    def __init__(self, journal: CaptureJournal):
        self._entries = journal.entries
        self._pos = 0

    def next(self, kind: str):
        if self._pos >= len(self._entries):
            raise JournalDivergenceError(
                f"replay requested live {kind!r} past journal end "
                f"(seq {self._pos})")
        entry = self._entries[self._pos]
        if entry["kind"] != kind:
            raise JournalDivergenceError(
                f"replay divergence at seq {self._pos}: journal has "
                f"{entry['kind']!r}, guest asked {kind!r}")
        self._pos += 1
        return entry["value"]

    @property
    def exhausted(self) -> bool:
        return self._pos == len(self._entries)


def _self_check() -> None:
    journal = CaptureJournal(key=b"k", checkpoint_every=2)
    journal.capture("time.now", 1000)
    journal.capture("random.u64", 42, state_digest="s2")
    journal.capture("players", ["a", "b"])
    assert journal.verify_chain() == 3
    assert journal.replay_bound() == 1
    cursor = ReplayCursor(journal)
    assert cursor.next("time.now") == 1000
    assert cursor.next("random.u64") == 42
    print("journal_pure_capture self-check ok")


if __name__ == "__main__":
    _self_check()
