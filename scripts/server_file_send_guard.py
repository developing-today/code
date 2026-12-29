#!/usr/bin/env python3
"""Server-to-server file sending guard (#22391, IDEA-0335).

Servers send files directly to other servers over envelope transport
with verified server identities, without a client intermediary. This
guard names: unverified sender/recipient identity, missing envelope
transport, a required client intermediary, unverified content hash,
an unauthorized recipient, an unbounded transfer, and a transfer
without replay protection.
"""


def evaluate(snap):
    f = []
    if not snap.get("sender_identity_verified"):
        f.append("sender-identity-unverified")
    if not snap.get("recipient_identity_verified"):
        f.append("recipient-identity-unverified")
    if not snap.get("envelope_transport"):
        f.append("envelope-transport-missing")
    if snap.get("client_intermediary_required"):
        f.append("client-intermediary-required")
    if not snap.get("content_hash_verified"):
        f.append("content-hash-unverified")
    if not snap.get("recipient_authorized"):
        f.append("recipient-unauthorized")
    if not snap.get("max_bytes"):
        f.append("unbounded-transfer")
    if not snap.get("replay_protected"):
        f.append("replay-unprotected")
    return f


def _self_check():
    ok = {
        "sender_identity_verified": True,
        "recipient_identity_verified": True,
        "envelope_transport": True,
        "content_hash_verified": True,
        "recipient_authorized": True,
        "max_bytes": 1048576,
        "replay_protected": True,
    }
    assert evaluate(ok) == []
    assert "client-intermediary-required" in evaluate(
        dict(ok, client_intermediary_required=True)
    )
    print("server_file_send_guard self-check OK")


if __name__ == "__main__":
    _self_check()
