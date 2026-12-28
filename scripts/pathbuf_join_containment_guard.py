#!/usr/bin/env python3
"""PathBuf join containment guard (#25201, lane OT slice).

User-supplied path joins must reject RootDir/Prefix/ParentDir components
before joining, prove containment by components (strip_prefix/canonical),
never by string prefix, and refuse symlink escape. Pure validator;
umbrella stays open for remaining crate audit.
"""

import sys


def validate(r):
    f = []
    if not isinstance(r, dict):
        return ["record-not-object"]
    rej = set(r.get("rejected_components") or [])
    for c in ("RootDir", "Prefix", "ParentDir"):
        if c not in rej:
            f.append("component-not-rejected:" + c)
    if r.get("validate_before_join") is not True:
        f.append("validation-after-join")
    if r.get("containment_check") not in (
        "strip_prefix",
        "canonicalize-then-strip_prefix",
        "components",
    ):
        f.append("containment-not-componentwise")
    if r.get("string_prefix_check") is not False:
        f.append("string-prefix-check-used")
    if r.get("symlink_escape") not in ("refuse", "canonicalize-and-recheck"):
        f.append("symlink-escape-unhandled")
    if r.get("empty_or_dot_input") not in ("refuse", "base-only"):
        f.append("empty-input-ambiguous")
    if r.get("error_names_input") is not True:
        f.append("error-input-unnamed")
    sites = r.get("audited_join_sites")
    if not isinstance(sites, (int, float)) or isinstance(sites, bool) or sites < 1:
        f.append("join-sites-unaudited")
    return f


GOOD = {
    "rejected_components": ["RootDir", "Prefix", "ParentDir"],
    "validate_before_join": True,
    "containment_check": "canonicalize-then-strip_prefix",
    "string_prefix_check": False,
    "symlink_escape": "canonicalize-and-recheck",
    "empty_or_dot_input": "refuse",
    "error_names_input": True,
    "audited_join_sites": 12,
}


def main():
    x = validate(GOOD)
    if x:
        print("FAIL", x)
        return 1
    print("pathbuf_join_containment_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
