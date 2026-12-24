#!/usr/bin/env python3
"""RFC 8879 TLS 1.3 certificate-compression policy (#24854).

Certificate compression (extension ``compress_certificate``, 27) is
only worth offering where chains are large, and only safe when the
receiver's decompression is strictly bounded: a peer that advertises
``uncompressed_length`` and then streams more than that -- or more
than the local maximum certificate size -- is either broken or
attacking, and the handshake must abort mid-stream rather than buffer
the whole payload and check afterwards.

Policy encoded here:

* TLS 1.3 only; the extension is meaningless on earlier versions.
* Offer brotli (2) and/or zstd (3); zlib (1) is not offered (poor
  ratio, and the fleet evaluation names brotli/zstd only).
* Offer only when the served chain is large enough to justify it
  (default >= 4096 bytes -- post-quantum and long X.509 chains).
* Streaming decompression cap is
  ``min(uncompressed_length, local_max_cert_size)``; exceeding it at
  any chunk aborts.  A final length different from the advertised
  ``uncompressed_length`` also aborts (RFC 8879 section 4).
* A compressed payload that is not smaller than the original is
  rejected as pointless/mislabelled rather than silently accepted.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass

EXTENSION_TYPE = 27
ALGORITHMS = {"zlib": 1, "brotli": 2, "zstd": 3}
OFFERED = ("brotli", "zstd")
DEFAULT_MIN_CHAIN_BYTES = 4096
DEFAULT_MAX_CERT_BYTES = 1 << 20  # 1 MiB local ceiling


@dataclass
class EndpointConfig:
    name: str
    tls_version: str = "1.3"
    chain_bytes: int = 0
    offered_algorithms: tuple[str, ...] = ()
    max_cert_bytes: int = DEFAULT_MAX_CERT_BYTES
    min_chain_bytes: int = DEFAULT_MIN_CHAIN_BYTES


def evaluate_endpoint(config: EndpointConfig) -> list[str]:
    findings: list[str] = []
    offered = config.offered_algorithms
    if not offered:
        return findings  # not offering compression is always safe
    if config.tls_version != "1.3":
        findings.append(
            f"{config.name}: compress_certificate offered on TLS "
            f"{config.tls_version}; RFC 8879 is TLS 1.3 only"
        )
    for algo in offered:
        if algo not in ALGORITHMS:
            findings.append(f"{config.name}: unknown compression algorithm {algo!r}")
        elif algo not in OFFERED:
            findings.append(
                f"{config.name}: {algo} ({ALGORITHMS[algo]}) offered; policy "
                "offers brotli (2) and/or zstd (3) only"
            )
    if len(set(offered)) != len(offered):
        findings.append(f"{config.name}: duplicate algorithms in offer {offered}")
    if config.chain_bytes < config.min_chain_bytes:
        findings.append(
            f"{config.name}: chain is {config.chain_bytes} bytes "
            f"(< {config.min_chain_bytes}); compression is not justified "
            "for chains this small"
        )
    if config.max_cert_bytes <= 0:
        findings.append(
            f"{config.name}: no local maximum certificate size; "
            "decompression would be unbounded"
        )
    return findings


def decompression_cap(uncompressed_length: int, max_cert_bytes: int) -> int:
    if uncompressed_length < 0:
        raise ValueError("uncompressed_length must be non-negative")
    if max_cert_bytes <= 0:
        raise ValueError("max_cert_bytes must be positive")
    return min(uncompressed_length, max_cert_bytes)


@dataclass
class DecompressResult:
    ok: bool
    reason: str = ""
    produced: int = 0


def simulate_decompress(
    chunks: list[bytes],
    uncompressed_length: int,
    compressed_length: int,
    max_cert_bytes: int = DEFAULT_MAX_CERT_BYTES,
) -> DecompressResult:
    """Stream chunks through the cap; abort the moment it is exceeded."""
    if uncompressed_length <= 0:
        return DecompressResult(False, "uncompressed_length must be positive")
    if compressed_length >= uncompressed_length:
        return DecompressResult(
            False,
            f"compressed length {compressed_length} is not smaller than "
            f"uncompressed_length {uncompressed_length}",
        )
    cap = decompression_cap(uncompressed_length, max_cert_bytes)
    produced = 0
    for chunk in chunks:
        produced += len(chunk)
        if produced > cap:
            return DecompressResult(
                False,
                f"decompressed output exceeded cap {cap} "
                f"(uncompressed_length={uncompressed_length}, "
                f"local max={max_cert_bytes}); aborting mid-stream",
                produced,
            )
    if produced != uncompressed_length:
        return DecompressResult(
            False,
            f"decompressed length {produced} != advertised "
            f"uncompressed_length {uncompressed_length}",
            produced,
        )
    return DecompressResult(True, "", produced)


def _self_check() -> int:
    good = EndpointConfig("edge", chain_bytes=8192,
                          offered_algorithms=("brotli", "zstd"))
    assert evaluate_endpoint(good) == []
    oversize = simulate_decompress([b"x" * 6000, b"x" * 6000],
                                   uncompressed_length=8192,
                                   compressed_length=4000)
    assert not oversize.ok
    exact = simulate_decompress([b"x" * 8192], 8192, 4000)
    assert exact.ok
    print("tls_cert_compression_policy: ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
