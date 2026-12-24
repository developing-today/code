"""Kubernetes finalizer validation and deletion lifecycle (issue #27467).

Pure model of the controller-facing contract:

* custom finalizers are domain-qualified names (prefix/name, prefix a
  DNS subdomain <= 253 chars, name <= 63 chars); a small set of
  built-in unqualified finalizers is recognised;
* a delete request on an object with finalizers returns HTTP 202 and
  stamps deletionTimestamp; the timestamp is immutable — repeat
  deletes return the same stamp;
* no finalizer may be added once deletionTimestamp is set
  (the object is Terminating);
* cleanup is idempotent: running a finalizer's cleanup twice executes
  the work once and removes the finalizer once.

Grounded in doc/20261217211904_research_supplement-k8s-finalizers-deletion-timestamp-cleanup/README.md
(batch 21513-b316 Track F, cells F418-F420). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""
from __future__ import annotations

import re
from collections.abc import Callable

_NAME_RE = re.compile(r"^[A-Za-z0-9]([-A-Za-z0-9_.]*[A-Za-z0-9])?$")
_DNS_LABEL_RE = re.compile(r"^[a-z0-9]([-a-z0-9]*[a-z0-9])?$")
BUILTIN_FINALIZERS = frozenset({"kubernetes", "foregroundDeletion", "orphan"})


def validate_finalizer(name: object) -> list[str]:
    """Return validation errors for a finalizer name (empty = valid)."""
    if not isinstance(name, str) or not name:
        return [f"finalizer must be a non-empty string: {name!r}"]
    if name in BUILTIN_FINALIZERS:
        return []
    parts = name.split("/")
    if len(parts) != 2:
        return [
            f"custom finalizer must be domain-qualified (prefix/name): {name!r}"
        ]
    prefix, segment = parts
    errors: list[str] = []
    if len(prefix) > 253:
        errors.append(f"finalizer prefix exceeds 253 chars: {prefix!r}")
    if not prefix or any(
        len(label) > 63 or not _DNS_LABEL_RE.match(label)
        for label in prefix.split(".")
    ):
        errors.append(f"finalizer prefix is not a DNS subdomain: {prefix!r}")
    if not segment or len(segment) > 63:
        errors.append(f"finalizer name segment must be 1-63 chars: {segment!r}")
    elif not _NAME_RE.match(segment):
        errors.append(
            f"finalizer name segment must start/end alphanumeric and contain "
            f"only [-A-Za-z0-9_.]: {segment!r}"
        )
    return errors


class FinalizerError(ValueError):
    """Raised on lifecycle violations (e.g. adding while Terminating)."""


class FinalizerObject:
    """Minimal metadata.finalizers + deletionTimestamp lifecycle model."""

    def __init__(self, finalizers: list[str] | None = None) -> None:
        self.finalizers: list[str] = []
        self.deletion_timestamp: str | None = None
        self._cleaned: set[str] = set()
        for name in finalizers or []:
            self.add_finalizer(name)

    @property
    def terminating(self) -> bool:
        return self.deletion_timestamp is not None

    @property
    def should_be_deleted(self) -> bool:
        """API server removes the object once Terminating with none left."""
        return self.terminating and not self.finalizers

    def add_finalizer(self, name: str) -> bool:
        """Add a finalizer; False if already present (idempotent)."""
        errors = validate_finalizer(name)
        if errors:
            raise FinalizerError("; ".join(errors))
        if self.terminating:
            raise FinalizerError(
                f"cannot add finalizer {name!r}: object is Terminating "
                f"(deletionTimestamp={self.deletion_timestamp})"
            )
        if name in self.finalizers:
            return False
        self.finalizers.append(name)
        return True

    def remove_finalizer(self, name: str) -> bool:
        """Remove a finalizer; False if absent (idempotent)."""
        if name not in self.finalizers:
            return False
        self.finalizers.remove(name)
        return True

    def request_delete(self, now: str) -> tuple[int, str | None]:
        """Model DELETE: (202, deletionTimestamp) while finalizers remain.

        The first request stamps deletionTimestamp; it never changes on
        repeat requests. With no finalizers the object is deleted
        immediately: (200, None).
        """
        if not self.finalizers and not self.terminating:
            return (200, None)
        if self.deletion_timestamp is None:
            self.deletion_timestamp = now
        return (202, self.deletion_timestamp)

    def run_cleanup(self, name: str, cleanup: Callable[[], None]) -> bool:
        """Run `cleanup` for finalizer `name` exactly once, then remove it.

        Returns True when the work ran, False on an idempotent replay
        (already cleaned or finalizer absent). If cleanup raises, the
        finalizer stays so the controller retries.
        """
        if name in self._cleaned or name not in self.finalizers:
            return False
        cleanup()
        self._cleaned.add(name)
        self.remove_finalizer(name)
        return True
