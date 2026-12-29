#!/usr/bin/env python3
"""KeyKOS Discreet Factory pre-flight verifier + Sense-Key attenuation (#21477).

Pure-core slice of IDEA-0544. Two machine-checkable pieces:

1. ``verify_discreet`` -- pre-flight check over a signed app manifest and the
   static ``used_caps`` call-graph closure. An app is *discreet* only when a
   trusted signer signed the exact manifest, the declared capability set
   covers the transitive closure reachable from its entrypoints, and that
   closure holds zero exfiltration capabilities (``ExternalIo`` /
   ``StateWrite``). Unknown capabilities fail closed: a cap this verifier
   cannot classify is treated as exfiltrating until classified.

   Signature checking is injected (``verify_signature`` callable) so live
   wiring supplies the real scheme; with no verifier supplied the check
   refuses rather than assuming validity.

2. ``SenseKey`` -- transitive read-only attenuation. Every object reached
   through a sense key is handed out as a read-only handle, however deep,
   and there is no operation that widens a sense handle back to writable.

Live manifest wiring (real signer registry, real call-graph extraction)
remains with the umbrella issue; this module is the decision core it calls.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from typing import Any, Callable, Mapping, Optional, Sequence

EXFILTRATION_CAPS = frozenset({"ExternalIo", "StateWrite"})

# Capabilities this verifier knows how to classify as non-exfiltrating.
# Anything outside KNOWN_CAPS fails closed.
KNOWN_CAPS = EXFILTRATION_CAPS | frozenset(
    {
        "StateRead",
        "GraphRead",
        "GraphTraverse",
        "ClockRead",
        "RandomRead",
        "ComputeOnly",
        "RenderLocal",
        "InputLocal",
    }
)

VerifySignature = Callable[[str, bytes, str], bool]


def canonical_manifest_bytes(manifest: Mapping[str, Any]) -> bytes:
    """Canonical bytes a signature must cover: manifest minus its signature."""
    body = {k: v for k, v in manifest.items() if k != "signature"}
    return json.dumps(body, sort_keys=True, separators=(",", ":")).encode()


def used_caps_closure(
    call_graph: Mapping[str, Mapping[str, Sequence[str]]],
    entrypoints: Sequence[str],
) -> set[str]:
    """Transitive capability closure reachable from ``entrypoints``.

    ``call_graph`` maps function name -> {"caps": [...], "calls": [...]}.
    Unknown callees raise: an incomplete graph cannot prove discreetness.
    """
    seen: set[str] = set()
    caps: set[str] = set()
    stack = list(entrypoints)
    while stack:
        fn = stack.pop()
        if fn in seen:
            continue
        if fn not in call_graph:
            raise KeyError(f"call graph missing function {fn!r}")
        seen.add(fn)
        node = call_graph[fn]
        caps.update(node.get("caps", ()))
        stack.extend(node.get("calls", ()))
    return caps


@dataclass
class DiscreetVerdict:
    discreet: bool
    findings: list[str] = field(default_factory=list)
    used_caps: frozenset[str] = frozenset()


def verify_discreet(
    manifest: Mapping[str, Any],
    call_graph: Mapping[str, Mapping[str, Sequence[str]]],
    trusted_signers: Sequence[str],
    verify_signature: Optional[VerifySignature] = None,
) -> DiscreetVerdict:
    """Decide whether an app may receive sensitive private user data."""
    findings: list[str] = []

    signer = manifest.get("signer")
    signature = manifest.get("signature")
    if not signer or signer not in trusted_signers:
        findings.append(f"untrusted or missing signer: {signer!r}")
    elif not signature:
        findings.append("manifest carries no signature")
    elif verify_signature is None:
        findings.append("no signature verifier supplied; refusing to assume validity")
    elif not verify_signature(signer, canonical_manifest_bytes(manifest), signature):
        findings.append("signature does not cover this manifest")

    declared = set(manifest.get("declared_caps", ()))
    entrypoints = list(manifest.get("entrypoints", ()))
    if not entrypoints:
        findings.append("manifest declares no entrypoints")
        used: set[str] = set()
    else:
        try:
            used = used_caps_closure(call_graph, entrypoints)
        except KeyError as exc:
            findings.append(f"incomplete call graph: {exc.args[0]}")
            used = set()

    undeclared = used - declared
    if undeclared:
        findings.append(f"used caps not declared: {sorted(undeclared)}")

    unknown = (used | declared) - KNOWN_CAPS
    if unknown:
        findings.append(f"unclassified caps fail closed: {sorted(unknown)}")

    exfiltrating = (used | declared) & EXFILTRATION_CAPS
    if exfiltrating:
        findings.append(f"exfiltration caps present: {sorted(exfiltrating)}")

    return DiscreetVerdict(
        discreet=not findings,
        findings=findings,
        used_caps=frozenset(used),
    )


class SenseWriteRefused(PermissionError):
    """Raised on any write attempted through a Sense-Key handle."""


@dataclass(frozen=True)
class SenseHandle:
    """Read-only handle to one graph object reached through a Sense-Key."""

    object_id: str
    _fields: Mapping[str, Any]
    _links: Mapping[str, str]

    def read(self, field_name: str) -> Any:
        return self._fields[field_name]

    def fields(self) -> frozenset[str]:
        return frozenset(self._fields)

    def write(self, field_name: str, value: Any) -> None:
        raise SenseWriteRefused(
            f"sense handle for {self.object_id!r} is read-only; "
            f"write to {field_name!r} refused"
        )

    def delete(self) -> None:
        raise SenseWriteRefused(
            f"sense handle for {self.object_id!r} is read-only; delete refused"
        )


class SenseKey:
    """Transitive read-only attenuation over a graph object store.

    ``store`` maps object_id -> {"fields": {...}, "links": {name: object_id}}.
    Handles obtained directly or by following links any number of hops are
    all read-only; attenuation cannot be widened or undone.
    """

    def __init__(self, store: Mapping[str, Mapping[str, Any]]) -> None:
        self._store = store

    def handle(self, object_id: str) -> SenseHandle:
        node = self._store[object_id]
        return SenseHandle(
            object_id=object_id,
            _fields=dict(node.get("fields", {})),
            _links=dict(node.get("links", {})),
        )

    def follow(self, handle: SenseHandle, link_name: str) -> SenseHandle:
        return self.handle(handle._links[link_name])

    def reachable(self, root_id: str) -> list[SenseHandle]:
        """Every handle reachable from ``root_id``, each read-only."""
        seen: set[str] = set()
        out: list[SenseHandle] = []
        stack = [root_id]
        while stack:
            oid = stack.pop()
            if oid in seen:
                continue
            seen.add(oid)
            handle = self.handle(oid)
            out.append(handle)
            stack.extend(handle._links.values())
        return out
