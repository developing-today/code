#!/usr/bin/env python3
"""Per-server identity key pinned on first contact (#22208, IDEA-0144).

Envelopes authenticate accounts, but not the delivering server. Each
server therefore has its own identity key, pinned trust-on-first-use:
the first key seen for a server name is recorded with its fingerprint,
and every later contact must present the same key. A mismatch is
refused and named -- never silently re-pinned. Legitimate rotation is
possible two ways only: a rotation statement signed by the old key
(verified by the caller's signature check, passed in as a boolean),
or an explicit operator re-pin carrying a reason, which is recorded
in the pin history. Pins go stale: a pin not seen within the stale
window is reported, not dropped, so silence cannot reset trust.
Pure policy core; transport wiring remains on #22208.
"""

import hashlib
import sys

DEFAULT_STALE_SECONDS = 90 * 24 * 3600


def fingerprint(public_key):
    if not isinstance(public_key, (bytes, bytearray)) or not public_key:
        raise ValueError("public_key must be non-empty bytes")
    digest = hashlib.sha256(bytes(public_key)).hexdigest()
    return ":".join(digest[i : i + 4] for i in range(0, 32, 4))


class PinStore:
    def __init__(self, stale_after=DEFAULT_STALE_SECONDS):
        if stale_after <= 0:
            raise ValueError("stale_after must be positive")
        self.stale_after = stale_after
        self.pins = {}  # server -> {key, fingerprint, first_seen, last_seen}
        self.history = []

    def contact(self, server, public_key, now):
        """Returns (status, detail): 'pinned' on first contact,
        'match' on a known key, 'mismatch' (refused) otherwise."""
        if not server:
            return "refused", "server name required"
        fp = fingerprint(public_key)
        pin = self.pins.get(server)
        if pin is None:
            self.pins[server] = {
                "key": bytes(public_key),
                "fingerprint": fp,
                "first_seen": now,
                "last_seen": now,
            }
            self.history.append(
                {"server": server, "event": "pinned", "fingerprint": fp, "at": now}
            )
            return "pinned", fp
        if pin["key"] != bytes(public_key):
            self.history.append(
                {"server": server, "event": "mismatch", "fingerprint": fp, "at": now}
            )
            return "mismatch", (
                f"{server} presented {fp}, pinned is "
                f"{pin['fingerprint']} since {pin['first_seen']}"
            )
        pin["last_seen"] = now
        return "match", fp

    def rotate(self, server, new_key, now, signed_by_old=False, operator_reason=None):
        """Rotate a pin. Requires a statement signed by the old key,
        or an explicit operator re-pin with a recorded reason."""
        pin = self.pins.get(server)
        if pin is None:
            return False, "no pin to rotate; use first contact"
        if not signed_by_old and not operator_reason:
            return False, ("rotation requires old-key signature or operator reason")
        old_fp = pin["fingerprint"]
        pin["key"] = bytes(new_key)
        pin["fingerprint"] = fingerprint(new_key)
        pin["last_seen"] = now
        self.history.append(
            {
                "server": server,
                "event": "rotated",
                "at": now,
                "from": old_fp,
                "to": pin["fingerprint"],
                "signed_by_old": bool(signed_by_old),
                "operator_reason": operator_reason,
            }
        )
        return True, pin["fingerprint"]

    def stale_pins(self, now):
        return sorted(
            server
            for server, pin in self.pins.items()
            if now - pin["last_seen"] > self.stale_after
        )


def _self_check():
    store = PinStore(stale_after=100)
    assert store.contact("relay.example", b"key-a", now=1000)[0] == "pinned"
    assert store.contact("relay.example", b"key-a", now=1010)[0] == "match"
    assert store.contact("relay.example", b"key-b", now=1020)[0] == "mismatch"
    ok, _ = store.rotate("relay.example", b"key-b", now=1030)
    assert not ok
    ok, _ = store.rotate("relay.example", b"key-b", now=1030, signed_by_old=True)
    assert ok and store.contact("relay.example", b"key-b", now=1040)[0] == "match"
    assert store.stale_pins(now=1040 + 101) == ["relay.example"]
    print("server_key_pin self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
