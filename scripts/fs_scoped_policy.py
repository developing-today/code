#!/usr/bin/env python3
"""fs.scoped three-scope provider policy core (#21498, IDEA-0556/0582).

Pure decision core for the isolated ``fs.scoped`` provider and the
``fs.host.explicit`` grant, ahead of the cap-std/openat2 host wiring:

* three scopes (``app_private``, ``world_shared``, ``operator_export``),
  each with its own read/write posture and byte quota;
* path containment: a guest-supplied path must normalise inside its
  scope root -- absolute paths, ``..`` escapes, NULs, backslashes and
  empty components are refused by name, never silently rewritten;
* ``fs.host.explicit`` grants must name an absolute host path, a
  purpose and an expiry; broad roots (``/``, home, ``~``) are refused
  without an explicit broad acknowledgement;
* compound fs.scoped + http.fetch disclosure (IDEA-0582): readable
  scoped data plus outbound HTTP is an exfiltration channel, graded
  none / advisory / elevated by scope sensitivity and host breadth.
"""

from __future__ import annotations

SCOPES = {
    # scope -> (default_read, default_write, sensitivity)
    "app_private": (True, True, "high"),
    "world_shared": (True, True, "medium"),
    "operator_export": (False, True, "low"),
}

BROAD_ROOTS = {"/", "/home", "/Users", "~", "/root", "/etc", "/var"}


class ScopedFsRefusal(ValueError):
    """A named refusal; the message is safe to show the guest."""


def normalise_scoped_path(path: str) -> str:
    """Return the canonical in-scope relative path or refuse by name."""
    if not isinstance(path, str) or not path:
        raise ScopedFsRefusal("path must be a non-empty string")
    if "\x00" in path:
        raise ScopedFsRefusal("path contains NUL")
    if "\\" in path:
        raise ScopedFsRefusal("path contains backslash; use '/' separators")
    if path.startswith("/") or path.startswith("~"):
        raise ScopedFsRefusal("absolute paths are not scoped paths")
    parts: list[str] = []
    for component in path.split("/"):
        if component in ("", "."):
            raise ScopedFsRefusal(f"empty or '.' component in {path!r}")
        if component == "..":
            if not parts:
                raise ScopedFsRefusal(f"path escapes its scope root: {path!r}")
            parts.pop()
        else:
            parts.append(component)
    if not parts:
        raise ScopedFsRefusal("path resolves to the scope root itself")
    return "/".join(parts)


class ScopedGrant:
    """One app's grant over one scope."""

    def __init__(
        self,
        scope: str,
        *,
        read: bool | None = None,
        write: bool | None = None,
        quota_bytes: int = 0,
    ):
        if scope not in SCOPES:
            raise ScopedFsRefusal(f"unknown fs.scoped scope: {scope!r}")
        default_read, default_write, self.sensitivity = SCOPES[scope]
        self.scope = scope
        self.read = default_read if read is None else read
        self.write = default_write if write is None else write
        if quota_bytes < 0:
            raise ScopedFsRefusal("quota_bytes must be >= 0")
        self.quota_bytes = quota_bytes
        self.used_bytes = 0

    def admit(self, path: str, *, write: bool, size: int = 0) -> str:
        """Admit one operation; returns the canonical in-scope path."""
        canonical = normalise_scoped_path(path)
        if write and not self.write:
            raise ScopedFsRefusal(f"scope {self.scope} is not writable")
        if not write and not self.read:
            raise ScopedFsRefusal(f"scope {self.scope} is not readable")
        if write:
            if size < 0:
                raise ScopedFsRefusal("size must be >= 0")
            if self.quota_bytes and self.used_bytes + size > self.quota_bytes:
                raise ScopedFsRefusal(
                    f"scope {self.scope} quota exceeded: "
                    f"{self.used_bytes}+{size} > {self.quota_bytes}"
                )
            self.used_bytes += size
        return canonical


def validate_host_explicit_grant(grant: dict, *, now: int) -> dict:
    """Validate an fs.host.explicit grant; returns it normalised."""
    path = grant.get("path", "")
    if not isinstance(path, str) or not path.startswith("/"):
        raise ScopedFsRefusal("fs.host.explicit path must be absolute")
    if ".." in path.split("/"):
        raise ScopedFsRefusal("fs.host.explicit path must not contain '..'")
    purpose = grant.get("purpose", "")
    if not isinstance(purpose, str) or not purpose.strip():
        raise ScopedFsRefusal("fs.host.explicit grant needs a purpose")
    expires = grant.get("expires_at")
    if not isinstance(expires, int) or expires <= now:
        raise ScopedFsRefusal("fs.host.explicit grant needs a future expiry")
    broad = path.rstrip("/") in BROAD_ROOTS or path.count("/") <= 1
    if broad and not grant.get("broad_ack"):
        raise ScopedFsRefusal(f"fs.host.explicit broad root {path!r} needs broad_ack")
    return {
        "path": path,
        "purpose": purpose.strip(),
        "read": bool(grant.get("read", True)),
        "write": bool(grant.get("write", False)),
        "expires_at": expires,
        "broad": broad,
    }


def compound_disclosure(grants: list[ScopedGrant], http_hosts: list[str]) -> dict:
    """Grade the fs.scoped + http.fetch exfiltration channel (IDEA-0582)."""
    readable = [g for g in grants if g.read]
    if not readable or not http_hosts:
        return {"level": "none", "reasons": []}
    reasons = []
    level = "advisory"
    if any(g.sensitivity == "high" for g in readable):
        reasons.append("app_private data readable alongside http.fetch")
        level = "elevated"
    if any(h in ("*", "*.") or h.startswith("*.") for h in http_hosts):
        reasons.append("wildcard http.fetch host")
        level = "elevated"
    if len(http_hosts) > 8:
        reasons.append(f"{len(http_hosts)} http.fetch hosts")
    if not reasons:
        reasons.append("scoped reads plus outbound http.fetch")
    return {"level": level, "reasons": reasons}


def _self_check() -> None:
    grant = ScopedGrant("app_private", quota_bytes=100)
    assert grant.admit("a/b.txt", write=True, size=40) == "a/b.txt"
    assert normalise_scoped_path("a/c/../b") == "a/b"
    for bad in ("/etc/passwd", "../escape", "a/../../escape", "", "a//b"):
        try:
            normalise_scoped_path(bad)
        except ScopedFsRefusal:
            pass
        else:  # pragma: no cover
            raise AssertionError(bad)
    disclosure = compound_disclosure([grant], ["example.com"])
    assert disclosure["level"] == "elevated"
    print("fs_scoped_policy self-check ok")


if __name__ == "__main__":
    _self_check()
