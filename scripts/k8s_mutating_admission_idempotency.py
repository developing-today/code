#!/usr/bin/env python3
"""MutatingAdmissionPolicy reinvocation idempotency check (#25815).

With ``reinvocationPolicy: IfNeeded`` the API server may run a
MutatingAdmissionPolicy again after later mutating webhooks change the
object. A mutation that is not idempotent (appending to a list,
incrementing a counter, concatenating a string) then corrupts the
object on the second pass. This checker models the two CEL mutation
forms -- ApplyConfiguration (server-side-apply style merge) and
JSONPatch (RFC 6902 ops, with ``jsonpatch.escapeKey()`` semantics for
keys containing ``~`` or ``/``) -- applies them repeatedly, and
requires a fixed point. It also checks that every mutating policy is
paired with a ValidatingAdmissionPolicy covering the same resources,
so a mutation cannot silently produce an object validation would
reject.
"""

import copy
import sys

REINVOCATION_POLICIES = ("Never", "IfNeeded")
PATCH_OPS = ("add", "replace", "remove", "test")


def escape_key(key):
    """jsonpatch.escapeKey(): ``~`` -> ``~0`` first, then ``/`` -> ``~1``."""
    if not isinstance(key, str):
        raise ValueError("escapeKey requires a string key")
    return key.replace("~", "~0").replace("/", "~1")


def unescape_key(token):
    """Inverse of escape_key; ``~1`` must be decoded before ``~0``."""
    return token.replace("~1", "/").replace("~0", "~")


def _pointer_parts(path):
    if path == "":
        return []
    if not path.startswith("/"):
        raise ValueError(f"JSON Pointer must start with '/': {path!r}")
    return [unescape_key(p) for p in path.split("/")[1:]]


def apply_json_patch(obj, ops):
    """Apply RFC 6902 add/replace/remove/test ops; return a new object."""
    result = copy.deepcopy(obj)
    for op in ops:
        kind = op.get("op")
        if kind not in PATCH_OPS:
            raise ValueError(f"unsupported JSONPatch op: {kind!r}")
        parts = _pointer_parts(op.get("path", ""))
        if not parts:
            if kind == "remove":
                raise ValueError("cannot remove the document root")
            result = copy.deepcopy(op.get("value"))
            continue
        parent = result
        for part in parts[:-1]:
            parent = parent[int(part)] if isinstance(parent, list) else parent[part]
        last = parts[-1]
        if isinstance(parent, list):
            if last == "-":
                if kind != "add":
                    raise ValueError("'-' is only valid for add")
                parent.append(copy.deepcopy(op.get("value")))
                continue
            idx = int(last)
            if kind == "add":
                parent.insert(idx, copy.deepcopy(op.get("value")))
            elif kind == "replace":
                parent[idx] = copy.deepcopy(op.get("value"))
            elif kind == "remove":
                del parent[idx]
            elif parent[idx] != op.get("value"):
                raise ValueError(f"test op failed at {op['path']!r}")
        else:
            if kind == "add" or kind == "replace":
                if kind == "replace" and last not in parent:
                    raise ValueError(f"replace of missing key {last!r}")
                parent[last] = copy.deepcopy(op.get("value"))
            elif kind == "remove":
                if last not in parent:
                    raise ValueError(f"remove of missing key {last!r}")
                del parent[last]
            elif parent.get(last) != op.get("value"):
                raise ValueError(f"test op failed at {op['path']!r}")
    return result


def apply_configuration(obj, patch):
    """ApplyConfiguration merge: maps merge recursively, scalars and
    lists replace wholesale (the idempotent form)."""
    if isinstance(obj, dict) and isinstance(patch, dict):
        result = copy.deepcopy(obj)
        for key, value in patch.items():
            result[key] = apply_configuration(result.get(key), value)
        return result
    return copy.deepcopy(patch)


def apply_mutation(obj, mutation):
    """One policy mutation: {"apply": {...}} or {"jsonpatch": [ops]}."""
    if "apply" in mutation:
        return apply_configuration(obj, mutation["apply"])
    if "jsonpatch" in mutation:
        return apply_json_patch(obj, mutation["jsonpatch"])
    raise ValueError(f"mutation needs 'apply' or 'jsonpatch': {mutation!r}")


def check_idempotent(obj, mutations, rounds=3):
    """Apply the mutation set ``rounds`` times; the object must reach a
    fixed point after the first full pass. Returns error strings."""
    errors = []
    if rounds < 2:
        return ["idempotency needs at least 2 rounds"]
    current = copy.deepcopy(obj)
    for mutation in mutations:
        current = apply_mutation(current, mutation)
    fixed = copy.deepcopy(current)
    for round_no in range(2, rounds + 1):
        for mutation in mutations:
            current = apply_mutation(current, mutation)
        if current != fixed:
            errors.append(
                f"mutation set is not idempotent: round {round_no} "
                f"changed the object again ({fixed!r} -> {current!r}); "
                "reinvocationPolicy IfNeeded would corrupt it"
            )
            break
    return errors


def reinvocation_needed(policy, changed_by_later_mutator):
    """IfNeeded reinvokes only when a later mutator changed the object;
    Never never reinvokes."""
    reinvocation = policy.get("reinvocationPolicy", "Never")
    if reinvocation not in REINVOCATION_POLICIES:
        raise ValueError(f"unknown reinvocationPolicy: {reinvocation!r}")
    return reinvocation == "IfNeeded" and bool(changed_by_later_mutator)


def validate_policy(policy, validating_policies=()):
    """Static checks: reinvocation policy value, failurePolicy, and a
    paired ValidatingAdmissionPolicy over the same resources."""
    errors = []
    reinvocation = policy.get("reinvocationPolicy", "Never")
    if reinvocation not in REINVOCATION_POLICIES:
        errors.append(
            f"reinvocationPolicy must be one of "
            f"{REINVOCATION_POLICIES}: {reinvocation!r}"
        )
    if policy.get("failurePolicy", "Fail") not in ("Fail", "Ignore"):
        errors.append("failurePolicy must be Fail or Ignore")
    if reinvocation == "IfNeeded" and policy.get("failurePolicy") == "Ignore":
        errors.append(
            "reinvocationPolicy IfNeeded with failurePolicy Ignore can "
            "silently skip the reinvocation that keeps the object valid"
        )
    resources = set(policy.get("resources") or ())
    if not resources:
        errors.append("mutating policy must declare matched resources")
    paired = any(
        resources <= set(v.get("resources") or ()) for v in validating_policies
    )
    if resources and not paired:
        errors.append(
            "no paired ValidatingAdmissionPolicy covers "
            f"{sorted(resources)}; mutations must be validated"
        )
    return errors


def audit(obj, policy, validating_policies=()):
    """Full check: static policy validation plus idempotency of the
    policy's mutations under repeated reinvocation."""
    errors = validate_policy(policy, validating_policies)
    errors += check_idempotent(obj, policy.get("mutations") or ())
    return errors


def _self_check():
    assert escape_key("a/b~c") == "a~1b~0c"
    assert unescape_key("a~1b~0c") == "a/b~c"
    obj = {"metadata": {"labels": {"app": "web"}}, "spec": {"replicas": 1}}
    policy = {
        "reinvocationPolicy": "IfNeeded",
        "failurePolicy": "Fail",
        "resources": ["deployments"],
        "mutations": [
            {"apply": {"metadata": {"labels": {"team": "core"}}}},
            {
                "jsonpatch": [
                    {
                        "op": "add",
                        "path": "/metadata/annotations",
                        "value": {"example.com/seen": "yes"},
                    }
                ]
            },
        ],
    }
    validating = [{"resources": ["deployments", "statefulsets"]}]
    assert audit(obj, policy, validating) == []
    append_policy = dict(
        policy,
        mutations=[
            {"jsonpatch": [{"op": "add", "path": "/spec/args/-", "value": "--flag"}]}
        ],
    )
    bad_obj = {"spec": {"args": []}}
    assert check_idempotent(bad_obj, append_policy["mutations"])
    assert reinvocation_needed(policy, True)
    assert not reinvocation_needed(policy, False)
    assert validate_policy(policy, [])
    print("k8s_mutating_admission_idempotency self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
