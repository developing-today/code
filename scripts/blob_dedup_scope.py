#!/usr/bin/env python3
"""Blob dedup-scope pure core (#21506, IDEA-0560).

Distinct deduplication scopes for id.blob/v1: full local
single-user dedup, strictly per-(tenant, jurisdiction) keyed-locator
dedup in shared buckets (no cross-tenant confirmation-of-file
oracle, no convergent-encryption brute-force leak), and opt-in
public-scope dedup. Plus the physical-deletion eligibility gate:
refcount zero, no waiting-pool or upload-intent leases, and a
current generation-authority epoch. The host wires this to
id-store ReferenceIndex + GenerationAuthority.
"""

from __future__ import annotations

import hashlib
import hmac
from dataclasses import dataclass

SCOPES = ("local", "tenant", "public")


def _hmac(key: bytes, payload: bytes) -> bytes:
    return hmac.new(key, payload, hashlib.sha256).digest()


@dataclass(frozen=True)
class DedupScope:
    kind: str
    tenant: str = ""
    jurisdiction: str = ""
    scope_key: bytes = b""

    def __post_init__(self) -> None:
        if self.kind not in SCOPES:
            raise ValueError(f"unknown dedup scope {self.kind!r}")
        if self.kind == "tenant":
            if not self.tenant or not self.jurisdiction:
                raise ValueError("tenant scope requires tenant and jurisdiction")
            if len(self.scope_key) < 16:
                raise ValueError("tenant scope requires a >=16-byte scope key")

    def locator(self, content: bytes) -> bytes:
        """Dedup locator for content in this scope. Local/public use
        the plain content digest (dedup is the point); tenant scope
        uses a keyed locator so another tenant holding the same
        content derives a different locator and learns nothing."""
        digest = hashlib.blake2b(content, digest_size=32, person=b"id-blob1").digest()
        if self.kind == "tenant":
            return _hmac(
                self.scope_key,
                b"\x00".join(
                    [self.tenant.encode(), self.jurisdiction.encode(), digest]
                ),
            )
        return digest

    def convergent_key_allowed(self) -> bool:
        """Convergent encryption (key derived from content) is refused
        in shared tenant buckets: anyone with a guessed plaintext can
        confirm its presence. Local single-user and explicitly
        public scopes may use it."""
        return self.kind != "tenant"


def locators_leak_across(a: DedupScope, b: DedupScope, content: bytes) -> bool:
    """True when two scopes derive the same locator for the same
    content — acceptable only when both are the same tenant scope
    or both are non-tenant; a tenant locator must never equal a
    local/public digest or another tenant's locator."""
    return hmac.compare_digest(a.locator(content), b.locator(content))


@dataclass(frozen=True)
class DeletionGate:
    refcount: int
    waiting_pool_leases: int
    upload_intent_leases: int
    blob_generation: int
    authority_generation: int


def deletion_eligible(gate: DeletionGate) -> tuple[bool, str]:
    """Physical deletion only when every guard is clear. Any live
    reference or lease blocks; a stale generation (blob written
    under an older authority epoch than current) also blocks until
    revalidated, so a fenced-off writer's blobs are not reaped
    under the new authority by mistake."""
    if (
        gate.refcount < 0
        or gate.waiting_pool_leases < 0
        or gate.upload_intent_leases < 0
    ):
        raise ValueError("counts must be non-negative")
    if gate.refcount > 0:
        return False, "referenced"
    if gate.waiting_pool_leases > 0:
        return False, "waiting-pool-lease"
    if gate.upload_intent_leases > 0:
        return False, "upload-intent-lease"
    if gate.blob_generation != gate.authority_generation:
        return False, "stale-generation"
    return True, "eligible"


def _self_check() -> None:
    a = DedupScope("tenant", "acme", "us", b"k" * 32)
    b = DedupScope("tenant", "globex", "us", b"k" * 32)
    assert not locators_leak_across(a, b, b"same content")
    assert deletion_eligible(DeletionGate(0, 0, 0, 3, 3))[0]
    print("blob_dedup_scope self-check ok")


if __name__ == "__main__":
    _self_check()
