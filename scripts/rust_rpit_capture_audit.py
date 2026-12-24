"""Audit Rust 2024 RPIT precise capturing (RFC 3617, issue #26583).

In edition 2024, `-> impl Trait` in return position captures every
in-scope lifetime unless a precise-capturing `use<...>` bound says
otherwise.  That implicit capture can tighten caller borrows relative
to edition 2021.  This audit records, for every RPIT signature under
the scanned tree, whether it carries an explicit `use<...>` bound and
which lifetimes are in scope, and flags the one mechanically checkable
error: a `use<...>` bound naming a lifetime that is not declared on
the function (or `self`), which cannot compile as written.

Findings (multi-lifetime RPIT without `use<...>`) are reported as
counts, not failures: capturing all lifetimes is often intended, and
the `impl_trait_overcaptures` lint is the per-crate judge.  The audit
exists so the population is recorded and new undeclared-lifetime
bounds cannot land silently.

Usage: python3 scripts/rust_rpit_capture_audit.py [root]
"""
import re
import sys
from pathlib import Path

LIFETIME = re.compile(r"'[a-z_][a-z0-9_]*")
FN_START = re.compile(r"\bfn\s+([a-z_][a-z0-9_]*)\s*(<[^;{]*?>)?\s*\(")
USE_BOUND = re.compile(r"\buse\s*<([^>]*)>")
RPIT = re.compile(r"->\s*impl\b")


def declared_lifetimes(generics, params):
    """Lifetimes declared in generics plus elided `&self`/`&mut self`."""
    found = set(LIFETIME.findall(generics or ""))
    if re.search(r"&\s*(mut\s+)?self\b", params or ""):
        found.add("'self")
    # Lifetimes appearing only in parameter types are in scope for
    # capture too, but they are declared in generics in valid Rust;
    # collecting them keeps the audit useful on fragments.
    found.update(LIFETIME.findall(params or ""))
    found.discard("'static")
    found.discard("'_")
    return found


def analyze_signature(signature):
    """Classify one fn signature; None when it is not RPIT."""
    if not RPIT.search(signature):
        return None
    match = FN_START.search(signature)
    generics = match.group(2) if match else ""
    params = ""
    if match:
        start = match.end()
        depth = 1
        idx = start
        while idx < len(signature) and depth:
            if signature[idx] == "(":
                depth += 1
            elif signature[idx] == ")":
                depth -= 1
            idx += 1
        params = signature[start:idx - 1]
    declared = declared_lifetimes(generics, params)
    use_match = USE_BOUND.search(signature)
    used = None
    if use_match:
        used = set(LIFETIME.findall(use_match.group(1)))
        # `use<Self>` / type params are not lifetimes; ignore them.
    errors = []
    if used is not None:
        undeclared = sorted(used - declared - {"'static"})
        if undeclared:
            errors.append(
                "use<...> names undeclared lifetime(s): "
                + ", ".join(undeclared))
    return {
        "name": match.group(1) if match else "?",
        "declared": sorted(declared),
        "used": sorted(used) if used is not None else None,
        "precise": used is not None,
        "overcapture_candidate": used is None and len(declared) > 1,
        "errors": errors,
    }


def signatures_in(source):
    """Yield fn signatures (text up to the body `{` or `;`)."""
    # Blank comments and strings so mentions do not count.
    text = re.sub(r"//[^\n]*", "", source)
    text = re.sub(r'"(?:\\.|[^"\\])*"', '""', text)
    for match in re.finditer(r"\bfn\s+[a-z_][a-z0-9_]*", text):
        tail = text[match.start():match.start() + 2000]
        end = len(tail)
        for stop in ("{", ";"):
            pos = tail.find(stop)
            if pos != -1:
                end = min(end, pos)
        yield tail[:end]


def audit_rust_source(path, source):
    """Return (findings, errors) for one Rust source file."""
    findings = []
    errors = []
    for signature in signatures_in(source):
        result = analyze_signature(signature)
        if result is None:
            continue
        findings.append((str(path), result))
        for error in result["errors"]:
            errors.append("%s: fn %s: %s (#26583)"
                          % (path, result["name"], error))
    return findings, errors


def audit_tree(root):
    root = Path(root)
    findings = []
    errors = []
    files = 0
    for path in sorted(root.rglob("*.rs")):
        if "target" in path.parts:
            continue
        files += 1
        found, errs = audit_rust_source(
            path, path.read_text(encoding="utf-8", errors="replace"))
        findings.extend(found)
        errors.extend(errs)
    return files, findings, errors


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    files, findings, errors = audit_tree(root)
    precise = sum(1 for _, r in findings if r["precise"])
    candidates = [(p, r) for p, r in findings
                  if r["overcapture_candidate"]]
    print("rpit-audit: %d .rs files, %d RPIT signatures, "
          "%d with use<...>, %d multi-lifetime without use<...> "
          "(overcapture candidates, recorded not failed)"
          % (files, len(findings), precise, len(candidates)))
    for path, result in candidates[:20]:
        print("  candidate %s fn %s captures %s"
              % (path, result["name"], ",".join(result["declared"])))
    for error in errors:
        print("ERROR " + error)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
