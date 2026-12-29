"""Static Rust safety audits (#26482 #26478 #25959 #25883).

Four lexical checks over the ``pkgs/`` tree, each closing an audit issue
with a durable gate instead of a one-off report:

- Pin projection (#26482): manual ``Pin::new_unchecked`` /
  ``map_unchecked_mut`` sites must carry a nearby ``SAFETY:`` comment
  naming the Unpin / Drop / ``#[repr(packed)]`` invariants relied on.
  Prefer ``pin-project-lite`` or ``core::pin::pin!``.
- Virtual workspaces (#26478): a ``Cargo.toml`` with ``[workspace]``
  and no ``[package]`` (a virtual workspace, so no root edition to
  imply a resolver) must declare ``resolver = "2"`` or ``"3"``.
  ``resolver = "3"`` needs Rust 1.84+; those manifests are listed as
  warnings so MSRV drift stays visible.
- AssertUnwindSafe (#25959): production ``AssertUnwindSafe(...)``
  call sites must be covered by an ``UnwindSafe justification:``
  comment (file-level or within 8 lines above) stating why mutated
  state is discarded on ``Err`` or keeps valid logical invariants
  across the unwind boundary. Unsafe code must never rely on
  ``UnwindSafe`` for memory soundness.
- Discriminant transmutation (#25883): ``Discriminant<T>`` has no
  guaranteed layout; transmuting it to/from an integer is forbidden.
  Compare discriminants with ``==`` instead.

Lexical, not a parser: comments and string literals are blanked
before pattern matching (justification comments are read from the
raw text). Vendor and fixture trees are excluded.
"""

import re
import sys
from pathlib import Path

EXCLUDED_PARTS = {"vendor", "fixtures", "target", "node_modules"}

PIN_RE = re.compile(r"Pin::new_unchecked|map_unchecked_mut")
PIN_JUSTIFY_RE = re.compile(r"SAFETY:.*(unpin|drop|packed|pin)", re.IGNORECASE)
ASSERT_RE = re.compile(r"AssertUnwindSafe\s*\(")
ASSERT_MARKER_RE = re.compile(r"UnwindSafe justification\b")
DISCRIMINANT_TRANSMUTE_RE = re.compile(
    r"transmute[^\n;]*Discriminant|Discriminant[^\n;]*transmute"
)
SECTION_RE = re.compile(r"^\s*\[([^\]]+)\]\s*$")
RESOLVER_RE = re.compile(r'^\s*resolver\s*=\s*"([0-9]+)"')


def _excluded(path):
    return any(part in EXCLUDED_PARTS for part in path.parts)


def _blank_comments_and_strings(text):
    """Blank // and /* */ comments and "..." literals, keeping lines."""
    out = []
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i))
            i = j
        elif text.startswith("/*", i):
            j = text.find("*/", i + 2)
            j = n if j < 0 else j + 2
            out.append("".join(c if c == "\n" else " " for c in text[i:j]))
            i = j
        elif text[i] == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            j = min(j + 1, n)
            out.append("".join(c if c == "\n" else " " for c in text[i:j]))
            i = j
        else:
            out.append(text[i])
            i += 1
    return "".join(out)


def _is_test_path(path):
    parts = path.parts
    return (
        "tests" in parts
        or path.name.endswith("_tests.rs")
        or path.name.startswith("test_")
    )


def audit_rust_source(relpath, text):
    """Return violations for one .rs file (relpath is a Path)."""
    violations = []
    raw_lines = text.splitlines()
    code_lines = _blank_comments_and_strings(text).splitlines()
    file_justified = bool(ASSERT_MARKER_RE.search(text))
    for idx, line in enumerate(code_lines):
        lineno = idx + 1
        if PIN_RE.search(line):
            window = "\n".join(raw_lines[max(0, idx - 8) : idx + 1])
            if not PIN_JUSTIFY_RE.search(window):
                violations.append(
                    f"{relpath}:{lineno}: manual pin projection without "
                    "a SAFETY: comment naming Unpin/Drop/packed "
                    "invariants (#26482)"
                )
        if (
            ASSERT_RE.search(line)
            and not _is_test_path(relpath)
            and not line.lstrip().startswith("use ")
        ):
            window = "\n".join(raw_lines[max(0, idx - 8) : idx + 1])
            if not file_justified and not ASSERT_MARKER_RE.search(window):
                violations.append(
                    f"{relpath}:{lineno}: AssertUnwindSafe without an "
                    "'UnwindSafe justification:' comment (#25959)"
                )
        if DISCRIMINANT_TRANSMUTE_RE.search(line):
            violations.append(
                f"{relpath}:{lineno}: Discriminant<T> transmutation "
                "is forbidden; compare with == (#25883)"
            )
    return violations


def audit_cargo_toml(relpath, text):
    """Return (violations, warnings) for one Cargo.toml."""
    section = None
    has_workspace = has_package = False
    resolver = None
    for line in text.splitlines():
        match = SECTION_RE.match(line)
        if match:
            section = match.group(1).strip()
            has_workspace |= section == "workspace"
            has_package |= section == "package"
            continue
        if section == "workspace":
            found = RESOLVER_RE.match(line)
            if found:
                resolver = found.group(1)
    violations, warnings = [], []
    if has_workspace and not has_package:
        if resolver not in ("2", "3"):
            violations.append(
                f"{relpath}: virtual workspace must declare "
                'resolver = "2" or "3" (#26478)'
            )
        elif resolver == "3":
            warnings.append(
                f'{relpath}: resolver = "3" requires Rust 1.84+; '
                "check MSRV/lockfile drift (#26478)"
            )
    return violations, warnings


def audit_tree(root):
    """Audit root/pkgs; return (violations, warnings, counts)."""
    root = Path(root)
    pkgs = root / "pkgs"
    violations, warnings = [], []
    counts = {"rs": 0, "cargo": 0}
    if not pkgs.is_dir():
        return [f"{pkgs}: no pkgs/ tree to audit"], warnings, counts
    for path in sorted(pkgs.rglob("*.rs")):
        rel = path.relative_to(root)
        if _excluded(rel):
            continue
        counts["rs"] += 1
        violations += audit_rust_source(
            rel, path.read_text(encoding="utf-8", errors="replace")
        )
    for path in sorted(pkgs.rglob("Cargo.toml")):
        rel = path.relative_to(root)
        if _excluded(rel):
            continue
        counts["cargo"] += 1
        found, warned = audit_cargo_toml(
            rel, path.read_text(encoding="utf-8", errors="replace")
        )
        violations += found
        warnings += warned
    return violations, warnings, counts


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    violations, warnings, counts = audit_tree(root)
    for warning in warnings:
        print(f"warning: {warning}")
    for violation in violations:
        print(violation)
    print(
        f"rust-safety-audit: {counts['rs']} .rs files, "
        f"{counts['cargo']} Cargo.toml files, "
        f"{len(violations)} violations, {len(warnings)} warnings"
    )
    return 1 if violations else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
