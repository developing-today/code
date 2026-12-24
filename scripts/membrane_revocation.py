#!/usr/bin/env python3
"""Membrane transitive revocation core (#21479, IDEA-0545).

E-style Membrane over capability handles exchanged across embedded
sub-worlds, integrated libraries and external agent/MCP bridges:
revoking one membrane transitively invalidates every derived
sub-handle in one atomic operation. Handle minting and transport
wiring stay with the umbrella; this core owns the derivation
graph and revocation semantics.

Modes mirror the composition boundaries: "embed", "integrate",
"bridge". A handle derived across any of them is still inside the
membrane of its ancestor.
"""
MODES = frozenset({"embed", "integrate", "bridge"})
MAX_HANDLES = 100_000


class Membrane:
    def __init__(self):
        self._parent = {}   # handle -> parent handle or None
        self._mode = {}     # handle -> boundary mode it crossed
        self._revoked = set()

    def register(self, handle, parent=None, mode="embed"):
        if mode not in MODES:
            raise ValueError(f"unknown composition mode {mode!r}")
        if handle in self._parent:
            raise ValueError(f"handle {handle!r} already registered")
        if len(self._parent) >= MAX_HANDLES:
            raise ValueError("membrane handle cap exceeded")
        if parent is not None:
            if parent not in self._parent:
                raise ValueError(f"parent {parent!r} is not registered")
            if not self.is_live(parent):
                raise ValueError(
                    f"cannot derive from revoked handle {parent!r}")
            # Cycle check: handle is new, so only self-parentage
            # could cycle; guard anyway for future re-parenting.
            node = parent
            while node is not None:
                if node == handle:
                    raise ValueError("derivation cycle refused")
                node = self._parent[node]
        self._parent[handle] = parent
        self._mode[handle] = mode
        return handle

    def derive(self, parent, handle, mode="bridge"):
        return self.register(handle, parent=parent, mode=mode)

    def is_live(self, handle):
        if handle not in self._parent:
            return False
        node = handle
        while node is not None:
            if node in self._revoked:
                return False
            node = self._parent[node]
        return True

    def closure(self, root):
        """Root plus every transitive descendant, sorted."""
        if root not in self._parent:
            raise ValueError(f"unknown handle {root!r}")
        children = {}
        for handle, parent in self._parent.items():
            if parent is not None:
                children.setdefault(parent, []).append(handle)
        seen, stack = [], [root]
        while stack:
            node = stack.pop()
            seen.append(node)
            stack.extend(children.get(node, []))
        return sorted(seen)

    def revoke(self, root):
        """Atomically revoke root's whole closure.

        The closure is computed in full before any state changes,
        so an unknown root revokes nothing. Returns the handles
        newly revoked by this call (idempotent: a second revoke
        returns []).
        """
        targets = self.closure(root)  # raises before mutating
        newly = [h for h in targets if h not in self._revoked]
        self._revoked.update(targets)
        return sorted(newly)

    def live_handles(self):
        return sorted(h for h in self._parent if self.is_live(h))


def main():
    m = Membrane()
    m.register("world-grant")
    m.derive("world-grant", "pane", mode="embed")
    m.derive("pane", "mcp-tool", mode="bridge")
    m.register("other-grant")
    revoked = m.revoke("world-grant")
    assert revoked == ["mcp-tool", "pane", "world-grant"]
    assert not m.is_live("mcp-tool") and m.is_live("other-grant")
    assert m.revoke("world-grant") == []
    print("membrane revocation core OK")


if __name__ == "__main__":
    main()
