#!/usr/bin/env python3
"""Privacy Pass batched issuance + issuer key consistency (#26537).

Batch rules: one issuer + token type per batch, blinded elements distinct
(no replay/linkability), bounded batch size. Issuer directory: a kid
must always map to the same key; rotation needs an overlap window where
old and new kids are both listed; token types must not silently change.
"""

MAX_BATCH = 256


def validate_batch(requests, max_batch=MAX_BATCH):
    errors = []
    if not requests:
        errors.append("empty batch")
    if len(requests) > max_batch:
        errors.append(f"batch {len(requests)} exceeds {max_batch}")
    issuers = {r["issuer"] for r in requests}
    types = {r["token_type"] for r in requests}
    if len(issuers) > 1:
        errors.append(f"mixed issuers: {sorted(issuers)}")
    if len(types) > 1:
        errors.append(f"mixed token types: {sorted(types)}")
    blinded = [r["blinded_element"] for r in requests]
    if len(set(blinded)) != len(blinded):
        errors.append("duplicate blinded element (replay/linkability)")
    if any(not b for b in blinded):
        errors.append("empty blinded element")
    return errors


def directory_consistency(snapshots):
    """snapshots: list of {kid: (key, token_type)} in observation order."""
    errors, seen = [], {}
    for i, snap in enumerate(snapshots):
        for kid, (key, ttype) in snap.items():
            if kid in seen and seen[kid] != (key, ttype):
                errors.append(f"kid {kid} changed key/type at snapshot {i}")
            seen[kid] = (key, ttype)
        if i and snap and snapshots[i - 1] and not (set(snap) & set(snapshots[i - 1])):
            errors.append(f"rotation at snapshot {i} has no overlap kid")
    return errors
