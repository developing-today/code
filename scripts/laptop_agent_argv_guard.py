#!/usr/bin/env python3
"""Laptop-agent argv forwarding guard (#16088).

Argv handed to the legacy transport must be validated before forwarding:
unknown flags refused, singleton flags not silently last-wins, flag values
present and visible, `--` ends flag parsing (later flag-like tokens are
positional), environment-assignment positionals refused (injection into
the exec environment), and control/newline-bearing tokens refused so a
job id cannot forge log lines.
"""

import re, unicodedata

_ENV_ASSIGN = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*=")


def _visible(tok):
    return any(
        unicodedata.category(c) not in {"Cc", "Cf", "Cs", "Zl", "Zp"}
        and not c.isspace()
        for c in tok
    )


def validate_argv(argv, value_flags=(), bool_flags=(), singleton_flags=()):
    findings = []
    if not argv:
        return ["empty-argv"]
    seen = {}
    positional_only = False
    i = 0
    while i < len(argv):
        tok = argv[i]
        if not isinstance(tok, str) or tok == "":
            findings.append("empty-token")
            i += 1
            continue
        if any(unicodedata.category(c) in {"Cc", "Zl", "Zp"} for c in tok):
            findings.append(f"control-in-token:{tok!r}")
            i += 1
            continue
        if not positional_only and tok == "--":
            positional_only = True
            i += 1
            continue
        if not positional_only and tok.startswith("-") and tok != "-":
            name, eq, inline = tok.partition("=")
            if name in value_flags:
                seen[name] = seen.get(name, 0) + 1
                if eq:
                    if not _visible(inline):
                        findings.append(f"invisible-flag-value:{name}")
                elif i + 1 >= len(argv) or not _visible(argv[i + 1]):
                    findings.append(f"missing-flag-value:{name}")
                else:
                    i += 1
            elif name in bool_flags:
                seen[name] = seen.get(name, 0) + 1
                if eq:
                    findings.append(f"bool-flag-with-value:{name}")
            else:
                findings.append(f"unknown-flag:{name}")
            i += 1
            continue
        if _ENV_ASSIGN.match(tok):
            findings.append(f"env-assignment-positional:{tok.split('=', 1)[0]}")
        elif not _visible(tok):
            findings.append("invisible-positional")
        i += 1
    for name in singleton_flags:
        if seen.get(name, 0) > 1:
            findings.append(f"duplicate-singleton-flag:{name}")
    return findings


def _self_check():
    assert validate_argv(["--cwd", "/tmp", "--", "run"], value_flags=("--cwd",)) == []
    print("laptop_agent_argv_guard self-check ok")


if __name__ == "__main__":
    _self_check()
