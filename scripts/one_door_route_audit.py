#!/usr/bin/env python3
"""One-door route registry audit (#8575).

Design: one door, one home per fact — the fleet tool owns every
route and every fallback. This audit runs over a route registry
(list of dicts: name, capability, home, fallback, alias_of) and
rejects the shapes that quietly re-create many doors:

- A route with no name, capability, or home (an unowned door).
- Two routes claiming the same capability where neither is declared
  an alias of the other (two doors for one fact).
- A duplicate route name (the registry itself is ambiguous).
- A fallback naming an unknown route, the route itself, or forming
  a cycle (a fallback chain that can never terminate at a door).
- An alias_of naming an unknown route or a route for a different
  capability (an alias must be the same fact through another name).
"""


def audit_routes(routes):
    """Return a sorted list of error strings; empty means one door."""
    errors = []
    by_name = {}
    for idx, route in enumerate(routes):
        name = (route.get("name") or "").strip()
        if not name:
            errors.append(f"route {idx}: missing name")
            continue
        if name in by_name:
            errors.append(f"route {name}: duplicate name "
                          f"(rows {by_name[name]} and {idx})")
        else:
            by_name[name] = idx
        if not (route.get("capability") or "").strip():
            errors.append(f"route {name}: missing capability")
        if not (route.get("home") or "").strip():
            errors.append(f"route {name}: missing home (unowned door)")
    named = {r["name"].strip(): r for r in routes
             if (r.get("name") or "").strip()}
    # One door per capability, aliases excepted.
    doors = {}
    for name, route in sorted(named.items()):
        capability = (route.get("capability") or "").strip()
        if not capability or route.get("alias_of"):
            continue
        if capability in doors:
            errors.append(
                f"capability {capability}: two doors "
                f"({doors[capability]} and {name}); declare one an alias")
        else:
            doors[capability] = name
    for name, route in sorted(named.items()):
        alias_of = route.get("alias_of")
        if alias_of:
            target = named.get(alias_of)
            if target is None:
                errors.append(f"route {name}: alias_of unknown {alias_of!r}")
            elif (target.get("capability") or "").strip() != \
                    (route.get("capability") or "").strip():
                errors.append(
                    f"route {name}: alias_of {alias_of} is a different "
                    f"capability")
        fallback = route.get("fallback")
        if fallback:
            if fallback == name:
                errors.append(f"route {name}: fallback is itself")
            elif fallback not in named:
                errors.append(
                    f"route {name}: fallback unknown route {fallback!r}")
    # Fallback cycles: walk each chain with a visited set.
    for name in sorted(named):
        seen = [name]
        current = name
        while True:
            nxt = named[current].get("fallback")
            if not nxt or nxt not in named:
                break
            if nxt in seen:
                errors.append(
                    "fallback cycle: " + " -> ".join(seen + [nxt]))
                break
            seen.append(nxt)
            current = nxt
    return sorted(set(errors))
