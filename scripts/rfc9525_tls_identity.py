"""RFC 9525 TLS server identity verification checks (issue #26563).

Rules implemented, per RFC 9525 (service identity in TLS):
- Identity comes from subjectAltName only: dNSName for DNS reference
  identities, iPAddress for IP reference identities.  The legacy CN
  is never consulted, even when no SAN matches.
- A wildcard matches exactly one left-most label: `*.example.com`
  matches `a.example.com`, not `example.com` and not `a.b.example.com`.
  Partial wildcards (`a*.example.com`) are not wildcards at all.
- DNS comparison is ASCII case-insensitive; a single trailing dot on
  the reference identity is ignored.
- Internationalized names must arrive as A-labels (`xn--...`); a
  U-label (non-ASCII) reference or SAN never matches.
- IP identities match iPAddress SANs by value (IPv4/IPv6 normalized),
  never by dNSName text.
"""

import ipaddress
import re
import sys
from pathlib import Path

CN_FALLBACK = re.compile(
    r"(common_?name|commonName)\b[^\n]{0,80}"
    r"(fallback|fall_?back|if[^\n]{0,40}san|match|verify|hostname)"
    r"|(verify|hostname|match)[^\n]{0,80}\b(common_?name|commonName)\b",
    re.IGNORECASE,
)


def _dns_labels(name):
    if not isinstance(name, str) or not name:
        return None
    if not name.isascii():
        return None  # U-label: must be presented as an A-label.
    name = name[:-1] if name.endswith(".") else name
    labels = name.lower().split(".")
    if any(not label for label in labels):
        return None
    return labels


def dns_matches(reference, san):
    ref = _dns_labels(reference)
    presented = _dns_labels(san)
    if ref is None or presented is None:
        return False
    if presented[0] == "*":
        return len(ref) == len(presented) and ref[1:] == presented[1:]
    if "*" in san:
        return False  # Partial wildcard: not a valid wildcard identity.
    return ref == presented


def verify_identity(reference, dns_sans=(), ip_sans=(), cn=None):
    """True iff a SAN matches; `cn` is accepted and deliberately unused."""
    del cn  # RFC 9525: no CN fallback, ever.
    try:
        reference_ip = ipaddress.ip_address(reference)
    except (ValueError, TypeError):
        reference_ip = None
    if reference_ip is not None:
        for san in ip_sans or ():
            try:
                if ipaddress.ip_address(san) == reference_ip:
                    return True
            except (ValueError, TypeError):
                continue
        return False
    return any(dns_matches(reference, san) for san in dns_sans or ())


def audit_source(path, source):
    """Flag textual CN-fallback verification patterns in one file."""
    errors = []
    for number, line in enumerate(source.splitlines(), 1):
        if CN_FALLBACK.search(line):
            errors.append(
                "%s:%d: possible CN fallback in TLS identity "
                "verification; RFC 9525 requires SAN-only (#26563)" % (path, number)
            )
    return errors


def audit_tree(root):
    root = Path(root)
    errors = []
    files = 0
    for pattern in ("*.rs", "*.go", "*.py", "*.ts", "*.js"):
        for path in sorted(root.rglob(pattern)):
            if "target" in path.parts or "node_modules" in path.parts:
                continue
            files += 1
            errors.extend(
                audit_source(path, path.read_text(encoding="utf-8", errors="replace"))
            )
    return files, errors


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    files, errors = audit_tree(root)
    print(
        "rfc9525-audit: %d source files scanned, %d CN-fallback "
        "patterns" % (files, len(errors))
    )
    for error in errors:
        print("ERROR " + error)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
