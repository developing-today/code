#!/usr/bin/env python3
"""#27932 Sha256 CPU ceiling / R2 write amplification — bounded guard slice (lane MC, 2026-12-24)."""


def validate(r):
    f = []
    if r.get("hash_backend") == "pure-ts":
        f.append("pure-TS Sha256 hot path forbidden")
    if r.get("hash_backend") not in ("digest-stream", "native", "wasm-simd"):
        f.append("hash backend must be native/digest-stream/wasm-simd")
    if (r.get("ms_per_8mib") or 999) > 100:
        f.append("hash exceeds 100ms per 8MiB part")
    if (r.get("write_passes") or 99) > 1 and not r.get("server_side_copy"):
        f.append("multi-pass write amplification without server-side copy")
    if (r.get("read_passes") or 99) > 1:
        f.append("multi-pass read amplification")
    if r.get("range_read_claims_full_hash"):
        f.append("range read must not claim full-object hash verification")
    if not r.get("receipt_bound"):
        f.append("promotion receipt not bound to etag/hash")
    if r.get("temp_leak_unbounded"):
        f.append("temp-file leak unbounded")
    return f


GOOD = dict(
    hash_backend="digest-stream",
    ms_per_8mib=8,
    write_passes=1,
    read_passes=1,
    server_side_copy=True,
    range_read_claims_full_hash=False,
    receipt_bound=True,
    temp_leak_unbounded=False,
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
