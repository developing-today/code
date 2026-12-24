#!/usr/bin/env python3
"""Secrets plane delta-refresh guard core (#13948).

Pure core: delta refresh fetches only changed secrets (one-call
list is the full-refresh mechanism inside a delta-first design),
a partial refresh never evicts cached secrets, dual-store puts
land in both stores or record divergence, peer sync is monotonic,
and secret values never appear in argv or logs (names only).
"""
from __future__ import annotations


class SecretsPlaneError(ValueError):
    pass


def _names(values, label):
    if not isinstance(values, (list, tuple, set, frozenset)):
        raise SecretsPlaneError(f"{label} must be a collection")
    out = set()
    for value in values:
        if not isinstance(value, str) or not value.strip():
            raise SecretsPlaneError(f"{label} entries are names")
        out.add(value)
    return out


def delta_plan(cached, remote_versions, cached_versions):
    """Fetch only names whose remote version moved; unchanged
    cached secrets are kept, never refetched per-secret."""
    cached = _names(cached, "cached")
    if not isinstance(remote_versions, dict) \
            or not isinstance(cached_versions, dict):
        raise SecretsPlaneError("versions are name->version maps")
    fetch = sorted(
        name for name, version in remote_versions.items()
        if cached_versions.get(name) != version)
    removed = sorted(cached - set(remote_versions))
    return {"fetch": fetch, "removed_upstream": removed,
            "kept": sorted(cached - set(fetch) - set(removed))}


def apply_refresh(cached, fetched, complete):
    """Partial refresh never evicts: only a complete refresh may
    drop cached names absent upstream (#5504 constraint)."""
    cached = _names(cached, "cached")
    fetched = _names(fetched, "fetched")
    if complete is True:
        return {"cache": sorted(fetched), "evicted":
                sorted(cached - fetched)}
    return {"cache": sorted(cached | fetched), "evicted": []}


def full_refresh_decision(delta_supported, client_wait_s,
                          wait_bound_s):
    """One-call list is the full-refresh fallback inside the
    delta-first design; the client wait bound survives."""
    for value, name in ((client_wait_s, "client_wait_s"),
                        (wait_bound_s, "wait_bound_s")):
        if not isinstance(value, (int, float)) \
                or isinstance(value, bool) or value < 0:
            raise SecretsPlaneError(f"{name} must be non-negative")
    if client_wait_s > wait_bound_s:
        return {"refresh": False,
                "reason": "client wait bound exceeded; serve "
                          "cached, refresh behind"}
    return {"refresh": True,
            "mode": "delta" if delta_supported else "full-list"}


def dual_store_put(name, store_a_ok, store_b_ok):
    """A put lands in both stores or records divergence for
    repair; one-sided success is never reported as synced."""
    if not isinstance(name, str) or not name.strip():
        raise SecretsPlaneError("secret name required")
    if store_a_ok and store_b_ok:
        return {"synced": True, "name": name}
    return {"synced": False, "name": name,
            "divergence": {"a": bool(store_a_ok),
                           "b": bool(store_b_ok)},
            "reason": "dual-store divergence recorded for repair"}


def peer_sync_decision(local_version, peer_version):
    """Broker peer sync is monotonic: a stale peer never rolls
    the local plane back."""
    for value, name in ((local_version, "local_version"),
                        (peer_version, "peer_version")):
        if not isinstance(value, int) or isinstance(value, bool) \
                or value < 0:
            raise SecretsPlaneError(f"{name} must be a count")
    if peer_version > local_version:
        return {"sync": True, "from_version": local_version,
                "to_version": peer_version}
    return {"sync": False,
            "reason": "peer not ahead; no rollback"}


def log_record(name, action):
    """Logs and argv carry names only, never values."""
    if not isinstance(name, str) or not name.strip() \
            or "=" in name:
        raise SecretsPlaneError("log the name, never a value")
    if action not in ("fetch", "put", "refresh", "sync"):
        raise SecretsPlaneError(f"unknown action {action!r}")
    return {"secret": name, "action": action}


def _self_check():
    plan = delta_plan(["a", "b"], {"a": 2, "b": 1},
                      {"a": 1, "b": 1})
    assert plan["fetch"] == ["a"] and plan["kept"] == ["b"]
    assert apply_refresh(["a", "b"], ["a"], False)["evicted"] == []
    assert not dual_store_put("x", True, False)["synced"]
    assert not peer_sync_decision(5, 5)["sync"]
    print("secrets_plane_delta_guard self-check ok")


if __name__ == "__main__":
    _self_check()
