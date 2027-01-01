#!/usr/bin/env python3
"""Validate license notices and aggregate deterministic THIRD_PARTY_NOTICES.md.

Argument contract (#3352):
  Every argument is declared and parsed strictly with allow_abbrev=False
  before any file read or write. Unknown flags, stray positionals, or
  missing/conflicting mode flags exit with code 2.

Usage:
  check_licenses.py --check [--notices-dir <path>] [--output <path>]
  check_licenses.py --write-notices [--notices-dir <path>] [--output <path>]

Authoritative policy (#31678 C3, #31691 C2, doc/2026-11-10_design_id5977_license_taxonomy.md):
  - Hard-reject (exit 1) ANY NonCommercial (-NC, CC-BY-NC*, NC-SA, NC-ND, NC)
    or GPL-family / restricted source-available token (GPL, AGPL, LGPL, SSPL,
    BUSL, CommonsClause) anywhere in an SPDX expression — including inside OR
    or AND compounds — so nothing ambiguous can slip through.
  - Only allowlisted SPDX tokens are permitted.
  - MPL-2.0 entries must declare `copyleftFamily = "weak-mpl2"` and provide a
    non-empty `sourceOfferUrl` or `correspondingSourceNote`.
  - CC-BY-SA-3.0 / CC-BY-SA-4.0 entries must declare
    `copyleftFamily = "weak-cc-by-sa"`.
  - Dual `MPL-2.0 AND CC-BY-SA-*` entries may declare either `"weak-mpl2"` or
    `"weak-cc-by-sa"` and must satisfy BOTH MPL-2.0 source evidence
    (`sourceOfferUrl` or `correspondingSourceNote`) AND CC-BY-SA share-alike
    acknowledgment (`shareAlikeNote` or mentioning CC-BY-SA / share-alike in
    `evidence`).
  - Every notice JSON must conform to schema "id.license-notice/v1" with full
    license text (inline `licenseText` or verified repo-relative `licenseFile`).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import unicodedata
from pathlib import Path
from typing import Any
from urllib.parse import unquote, urlparse, urlsplit

REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_NOTICES_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "notices"
NOTICE_SCHEMA = "id.license-notice/v1"

ALLOWED_SPDX = frozenset(
    {
        "CC0-1.0",
        "0BSD",
        "MIT",
        "MIT-0",
        "Expat",
        "ISC",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "BSD-3-Clause-Clear",
        "Apache-2.0",
        "Zlib",
        "Unlicense",
        "BlueOak-1.0.0",
        "CC-BY-4.0",
        "CC-BY-3.0",
        "CC-BY-SA-4.0",
        "CC-BY-SA-3.0",
        "MPL-2.0",
    }
)

ALLOWED_COPYLEFT_FAMILIES = frozenset({"none", "weak-mpl2", "weak-cc-by-sa"})
ALLOWED_LICENSE_STATES = frozenset({"declared", "detected", "disagreement", "unknown"})
SHIPPABLE_LICENSE_STATES = frozenset({"declared", "detected"})

COMMIT_SHA40_RE = re.compile(r"^[0-9a-f]{40}$")
URL_SHA40_SEGMENT_RE = re.compile(r"/([0-9a-f]{40})(?:/|$)")
GITHUB_BLOB_COMMIT_PATH_RE = re.compile(
    r"^/[^/]+/[^/]+/blob/([0-9a-f]{40})/(?:[^/]+/)*[^/]+$"
)
GITHUB_COMMIT_PATH_RE = re.compile(
    r"^/[^/]+/[^/]+/(?:tree|commit)/([0-9a-f]{40})(?:/.*)?$"
    r"|^/[^/]+/[^/]+/blob/([0-9a-f]{40})/(?:[^/]+/)*[^/]+$"
)
RAW_GITHUB_COMMIT_PATH_RE = re.compile(
    r"^/[^/]+/[^/]+/([0-9a-f]{40})/(?:[^/]+/)*[^/]+$"
)
FORBIDDEN_REF_PATH_RE = re.compile(
    r"/(?:refs/(?:heads|tags)/|(?:tree|blob|raw|commits)/(?:main|master|HEAD)(?:/|$))",
    re.IGNORECASE,
)
FORBIDDEN_URL_CHARS_RE = re.compile(r"""[\s\x00-\x1f\x7f\\"'<>]""")
INVALID_PCT_RE = re.compile(r"%(?![0-9A-Fa-f]{2})")
MAX_URL_DECODE_ROUNDS = 4

REQUIRED_FIELDS = (
    "schema",
    "systemId",
    "component",
    "spdx",
    "upstreamUrl",
    "revision",
    "attribution",
    "evidence",
    "commercialUse",
    "copyleftFamily",
)

FORBIDDEN_FAMILY_PATTERNS = (
    ("noncommercial", re.compile(r"(?:^|[-_.+])nc(?:$|[-_.+0-9])", re.IGNORECASE)),
    ("gpl-family", re.compile(r"(?:^|[-_.+])(?:a|l)?gpl(?:$|[-_.+0-9])", re.IGNORECASE)),
    ("sspl", re.compile(r"(?:^|[-_.+])sspl(?:$|[-_.+0-9])", re.IGNORECASE)),
    ("busl", re.compile(r"(?:^|[-_.+])busl(?:$|[-_.+0-9])", re.IGNORECASE)),
    ("commons-clause", re.compile(r"commons[-_]?clause", re.IGNORECASE)),
    ("proprietary", re.compile(r"proprietary", re.IGNORECASE)),
    ("unlicensed", re.compile(r"unlicensed", re.IGNORECASE)),
    ("unknown", re.compile(r"(?:^|[-_.+])unknown(?:$|[-_.+0-9])", re.IGNORECASE)),
)

TOKEN_RE = re.compile(r"\(|\)|[^\s()]+")
CONTROL_CHAR_RE = re.compile(r"[\x00-\x1f\x7f]")


class PolicyError(ValueError):
    """Raised when a notice file or SPDX expression violates policy."""


def _check_forbidden_token(token: str) -> str | None:
    for family, pattern in FORBIDDEN_FAMILY_PATTERNS:
        if pattern.search(token):
            return family
    return None


def _parse_spdx_with_ast(expr: str) -> tuple[list[str], Any]:
    """Parse an SPDX expression and return (leaf_tokens, canonical_ast)."""
    if not isinstance(expr, str) or not expr.strip():
        raise PolicyError("SPDX expression must be a non-empty string")

    raw_tokens = TOKEN_RE.findall(expr)
    if not raw_tokens:
        raise PolicyError("SPDX expression has no tokens")

    leaves: list[str] = []
    pos = 0

    def _canonical_node(op: str, items: list[Any]) -> Any:
        flattened: list[Any] = []
        for item in items:
            if isinstance(item, tuple) and item[0] == op:
                flattened.extend(item[1])
            else:
                flattened.append(item)
        unique_sorted = tuple(sorted(set(flattened)))
        if len(unique_sorted) == 1:
            return unique_sorted[0]
        return (op, unique_sorted)

    def parse_or() -> Any:
        children = [parse_and()]
        nonlocal pos
        while pos < len(raw_tokens) and raw_tokens[pos].upper() == "OR":
            if raw_tokens[pos] != "OR":
                raise PolicyError(f"SPDX operator must be uppercase 'OR', got {raw_tokens[pos]!r}")
            pos += 1
            children.append(parse_and())
        return _canonical_node("OR", children)

    def parse_and() -> Any:
        children = [parse_primary()]
        nonlocal pos
        while pos < len(raw_tokens) and raw_tokens[pos].upper() == "AND":
            if raw_tokens[pos] != "AND":
                raise PolicyError(f"SPDX operator must be uppercase 'AND', got {raw_tokens[pos]!r}")
            pos += 1
            children.append(parse_primary())
        return _canonical_node("AND", children)

    def parse_primary() -> Any:
        nonlocal pos
        if pos >= len(raw_tokens):
            raise PolicyError(f"unexpected end of SPDX expression {expr!r}")
        tok = raw_tokens[pos]
        if tok == "(":
            pos += 1
            node = parse_or()
            if pos >= len(raw_tokens) or raw_tokens[pos] != ")":
                raise PolicyError(f"unbalanced '(' in SPDX expression {expr!r}")
            pos += 1
            return node
        if tok in (")", "AND", "OR"):
            raise PolicyError(f"unexpected token {tok!r} in SPDX expression {expr!r}")
        pos += 1
        forbidden = _check_forbidden_token(tok)
        if forbidden is not None:
            raise PolicyError(
                f"forbidden license token {tok!r} ({forbidden}) in SPDX expression {expr!r}"
            )
        if tok not in ALLOWED_SPDX:
            raise PolicyError(
                f"SPDX identifier {tok!r} is not in the allowed commercial-safe list"
            )
        leaves.append(tok)
        return ("LIC", tok)

    # First scan ALL tokens so even malformed compounds containing NC/GPL
    # report the forbidden family immediately.
    for tok in raw_tokens:
        if tok in ("(", ")", "AND", "OR"):
            continue
        forbidden = _check_forbidden_token(tok)
        if forbidden is not None:
            raise PolicyError(
                f"forbidden license token {tok!r} ({forbidden}) in SPDX expression {expr!r}"
            )

    ast = parse_or()
    if pos != len(raw_tokens):
        raise PolicyError(
            f"unexpected trailing token {raw_tokens[pos]!r} in SPDX expression {expr!r}"
        )
    if not leaves:
        raise PolicyError(f"SPDX expression {expr!r} contained no license identifiers")
    return leaves, ast


def parse_spdx_expression(expr: str) -> list[str]:
    """Parse a compound SPDX expression (AND / OR / parens) and return leaf tokens.

    Rejects empty expressions, unbalanced parentheses, dangling operators,
    any forbidden NC/GPL/SSPL/BUSL/CommonsClause/proprietary/unknown token
    anywhere in the expression, and any token outside ALLOWED_SPDX.
    """
    leaves, _ = _parse_spdx_with_ast(expr)
    return leaves


def _is_nonempty_str(value: Any) -> bool:
    return isinstance(value, str) and bool(value.strip())


def _normalize_optional_spdx(value: str | None) -> str | None:
    if value is None:
        return None
    if not isinstance(value, str):
        raise PolicyError(f"SPDX value must be a string or None, got {type(value).__name__}")
    stripped = value.strip()
    if not stripped or stripped.upper() == "NOASSERTION":
        return None
    return stripped


def classify_license_state(declared_spdx: str | None, detected_spdx: str | None) -> str:
    """Classify license ingest state per #22366/#22367.

    Returns one of: 'declared', 'detected', 'disagreement', 'unknown'.
    Raises PolicyError immediately if either input contains a forbidden or
    non-allowlisted SPDX token.
    """
    declared = _normalize_optional_spdx(declared_spdx)
    detected = _normalize_optional_spdx(detected_spdx)

    if declared is None and detected is None:
        return "unknown"

    declared_ast = _parse_spdx_with_ast(declared)[1] if declared is not None else None
    detected_ast = _parse_spdx_with_ast(detected)[1] if detected is not None else None

    if declared_ast is not None and detected_ast is None:
        return "declared"
    if declared_ast is None and detected_ast is not None:
        return "detected"

    assert declared_ast is not None and detected_ast is not None
    if declared_ast == detected_ast:
        return "declared"
    return "disagreement"


def _has_control_or_format_char(value: str) -> bool:
    return any(
        ord(ch) < 0x20
        or ord(ch) == 0x7F
        or unicodedata.category(ch) in ("Cc", "Cf", "Zl", "Zp")
        for ch in value
    )


def _validate_url_segment_iteratively(
    raw_seg: str,
    field_name: str,
    label: str,
    url: str,
) -> None:
    cur = raw_seg
    for _round in range(MAX_URL_DECODE_ROUNDS + 1):
        if _has_control_or_format_char(cur):
            raise PolicyError(
                f"{label}: field {field_name!r} must not contain control or format characters ({url!r})"
            )
        if any(
            ch in ('"', "'", "<", ">") or (ch != " " and ch.isspace())
            for ch in cur
        ):
            raise PolicyError(
                f"{label}: field {field_name!r} must not contain forbidden delimiter or whitespace characters ({url!r})"
            )
        if cur in (".", "..") or "/" in cur or "\\" in cur:
            raise PolicyError(
                f"{label}: field {field_name!r} must not contain dot or encoded separator path segments ({url!r})"
            )
        if "%" not in cur:
            return
        if INVALID_PCT_RE.search(cur):
            raise PolicyError(
                f"{label}: field {field_name!r} contains invalid percent-encoding ({url!r})"
            )
        try:
            next_val = unquote(cur, errors="strict")
        except UnicodeDecodeError as exc:
            raise PolicyError(
                f"{label}: field {field_name!r} contains invalid UTF-8 percent-encoding ({url!r})"
            ) from exc
        if next_val == cur:
            return
        cur = next_val
    raise PolicyError(
        f"{label}: field {field_name!r} contains excessively nested percent-encoding ({url!r})"
    )


def validate_commit_pinned_url(
    url: str,
    expected_sha: str | None,
    field_name: str,
    label: str,
    *,
    require_blob: bool = False,
    require_vendor_org: str | None = None,
) -> str:
    """Validate an https:// URL pinned to a 40-char lowercase hex commit SHA."""
    if not _is_nonempty_str(url):
        raise PolicyError(f"{label}: field {field_name!r} must be a non-empty string")
    if FORBIDDEN_URL_CHARS_RE.search(url) or _has_control_or_format_char(url):
        raise PolicyError(
            f"{label}: field {field_name!r} contains forbidden whitespace, control, quote, angle-bracket, or backslash characters ({url!r})"
        )
    if "?" in url or "#" in url:
        raise PolicyError(
            f"{label}: field {field_name!r} must not contain a query string or fragment ({url!r})"
        )
    parsed = urlsplit(url)
    if parsed.scheme.lower() != "https" or not parsed.netloc or not parsed.hostname:
        raise PolicyError(
            f"{label}: field {field_name!r} must be a valid https:// URL ({url!r})"
        )
    if parsed.username is not None or parsed.password is not None or "@" in parsed.netloc:
        raise PolicyError(
            f"{label}: field {field_name!r} must not contain userinfo ({url!r})"
        )
    if ":" in parsed.netloc:
        raise PolicyError(
            f"{label}: field {field_name!r} must not specify a port ({url!r})"
        )
    host = parsed.hostname.lower()
    if host.endswith(".") or parsed.netloc.lower() != host:
        raise PolicyError(
            f"{label}: field {field_name!r} hostname must be canonical without trailing dot or port ({url!r})"
        )
    if parsed.query or parsed.fragment:
        raise PolicyError(
            f"{label}: field {field_name!r} must not contain a query string or fragment ({url!r})"
        )
    if "//" in parsed.path:
        raise PolicyError(
            f"{label}: field {field_name!r} must not contain empty path segments ({url!r})"
        )
    for seg in parsed.path.split("/"):
        _validate_url_segment_iteratively(seg, field_name, label, url)
    if FORBIDDEN_REF_PATH_RE.search(parsed.path):
        raise PolicyError(
            f"{label}: field {field_name!r} must not reference a branch or tag ({parsed.path!r})"
        )
    if require_vendor_org is not None:
        if host not in ("github.com", "www.github.com") or not parsed.path.startswith(
            f"/{require_vendor_org}/"
        ):
            raise PolicyError(
                f"{label}: field {field_name!r} must be a GitHub URL under /{require_vendor_org}/ ({url!r})"
            )
    if require_blob:
        if host not in ("github.com", "www.github.com"):
            raise PolicyError(
                f"{label}: field {field_name!r} must be a commit-pinned GitHub blob URL ({url!r})"
            )
        blob_match = GITHUB_BLOB_COMMIT_PATH_RE.fullmatch(parsed.path)
        if not blob_match:
            raise PolicyError(
                f"{label}: field {field_name!r} must be a commit-pinned GitHub blob URL under "
                f"/<owner>/<repo>/blob/<sha>/<file> ({parsed.path!r})"
            )
        embedded_sha = blob_match.group(1)
    elif host in ("github.com", "www.github.com"):
        gh_match = GITHUB_COMMIT_PATH_RE.fullmatch(parsed.path)
        if not gh_match:
            raise PolicyError(
                f"{label}: field {field_name!r} GitHub URL must pin a 40-character lowercase "
                f"hex commit SHA under /<owner>/<repo>/(tree|blob|commit)/<sha> ({parsed.path!r})"
            )
        embedded_sha = gh_match.group(1) or gh_match.group(2)
    elif host == "raw.githubusercontent.com":
        raw_match = RAW_GITHUB_COMMIT_PATH_RE.fullmatch(parsed.path)
        if not raw_match:
            raise PolicyError(
                f"{label}: field {field_name!r} raw GitHub URL must pin a 40-character lowercase "
                f"hex commit SHA under /<owner>/<repo>/<sha>/<path> ({parsed.path!r})"
            )
        embedded_sha = raw_match.group(1)
    else:
        sha_match = URL_SHA40_SEGMENT_RE.search(parsed.path)
        if not sha_match:
            raise PolicyError(
                f"{label}: field {field_name!r} must embed a 40-character lowercase hex commit SHA"
            )
        embedded_sha = sha_match.group(1)
    if expected_sha is not None:
        if not isinstance(expected_sha, str) or not COMMIT_SHA40_RE.match(expected_sha):
            raise PolicyError(
                f"{label}: expected revision for {field_name!r} must be a 40-char lowercase hex SHA"
            )
        if embedded_sha != expected_sha:
            raise PolicyError(
                f"{label}: field {field_name!r} commit SHA {embedded_sha!r} does not match "
                f"revision {expected_sha!r}"
            )
    return url


def resolve_license_text(entry: dict[str, Any], label: str, repo_root: Path) -> str:
    """Return non-empty license text from inline licenseText or repo-relative licenseFile.

    Always validates `licenseFile` whenever the key is present (even if inline
    `licenseText` is also supplied) so path traversal cannot hide beside inline text.
    """
    file_text: str | None = None
    if "licenseFile" in entry:
        rel_file = entry.get("licenseFile")
        if not _is_nonempty_str(rel_file):
            raise PolicyError(f"{label}: licenseFile must be a non-empty string when present")
        candidate = (repo_root / rel_file).resolve()
        try:
            candidate.relative_to(repo_root.resolve())
        except ValueError as exc:
            raise PolicyError(f"{label}: licenseFile {rel_file!r} escapes repo root") from exc
        if not candidate.is_file():
            raise PolicyError(f"{label}: licenseFile {rel_file!r} does not exist")
        try:
            file_text = candidate.read_text(encoding="utf-8").strip()
        except (OSError, UnicodeDecodeError) as exc:
            raise PolicyError(
                f"{label}: failed to read licenseFile {rel_file!r} ({exc})"
            ) from exc
        if not file_text:
            raise PolicyError(f"{label}: licenseFile {rel_file!r} is empty")

    inline = entry.get("licenseText")
    if _is_nonempty_str(inline):
        return inline.strip()
    if file_text is not None:
        return file_text

    raise PolicyError(f"{label}: must provide non-empty 'licenseText' or valid 'licenseFile'")


def validate_notice(
    entry: Any,
    label: str,
    repo_root: Path = REPO_ROOT,
) -> dict[str, Any]:
    """Validate one notice JSON object and return normalized record."""
    if not isinstance(entry, dict):
        raise PolicyError(f"{label}: notice must be a JSON object")

    missing = [field for field in REQUIRED_FIELDS if field not in entry]
    if missing:
        raise PolicyError(f"{label}: missing required fields: {', '.join(missing)}")

    if entry["schema"] != NOTICE_SCHEMA:
        raise PolicyError(
            f"{label}: schema must be {NOTICE_SCHEMA!r}, got {entry['schema']!r}"
        )

    for str_field in ("systemId", "component", "upstreamUrl", "revision", "attribution", "evidence"):
        if not _is_nonempty_str(entry[str_field]):
            raise PolicyError(f"{label}: field {str_field!r} must be a non-empty string")

    for header_field in ("systemId", "component", "spdx", "attribution", "upstreamUrl", "revision"):
        val = entry.get(header_field)
        if isinstance(val, str) and CONTROL_CHAR_RE.search(val):
            raise PolicyError(
                f"{label}: field {header_field!r} must not contain newlines or control characters"
            )

    revision = entry["revision"].strip()
    is_sha40_rev = bool(COMMIT_SHA40_RE.match(revision))
    raw_up_url = entry["upstreamUrl"]
    if is_sha40_rev:
        upstream_url = validate_commit_pinned_url(
            raw_up_url,
            expected_sha=revision,
            field_name="upstreamUrl",
            label=label,
        )
        up_host = (urlsplit(upstream_url).hostname or "").lower()
    else:
        if FORBIDDEN_URL_CHARS_RE.search(raw_up_url) or _has_control_or_format_char(raw_up_url):
            raise PolicyError(
                f"{label}: field 'upstreamUrl' contains forbidden characters ({raw_up_url!r})"
            )
        parsed_url = urlsplit(raw_up_url)
        if parsed_url.scheme not in ("http", "https") or not parsed_url.netloc or not parsed_url.hostname:
            raise PolicyError(
                f"{label}: field 'upstreamUrl' must be a valid http:// or https:// URL"
            )
        if parsed_url.username is not None or parsed_url.password is not None or "@" in parsed_url.netloc:
            raise PolicyError(
                f"{label}: field 'upstreamUrl' must not contain userinfo ({raw_up_url!r})"
            )
        if "//" in parsed_url.path:
            raise PolicyError(
                f"{label}: field 'upstreamUrl' must not contain empty path segments ({raw_up_url!r})"
            )
        for seg in parsed_url.path.split("/"):
            _validate_url_segment_iteratively(seg, "upstreamUrl", label, raw_up_url)
        up_host = parsed_url.hostname.lower()
        if up_host in ("github.com", "www.github.com", "raw.githubusercontent.com"):
            if parsed_url.scheme.lower() != "https":
                raise PolicyError(
                    f"{label}: field 'upstreamUrl' GitHub URL must use https:// ({raw_up_url!r})"
                )
            if ":" in parsed_url.netloc or up_host.endswith(".") or parsed_url.netloc.lower() != up_host:
                raise PolicyError(
                    f"{label}: field 'upstreamUrl' GitHub host must be canonical without port ({raw_up_url!r})"
                )
            if parsed_url.query or parsed_url.fragment or "?" in raw_up_url or "#" in raw_up_url:
                raise PolicyError(
                    f"{label}: field 'upstreamUrl' GitHub URL must not contain query or fragment ({raw_up_url!r})"
                )
            if FORBIDDEN_REF_PATH_RE.search(parsed_url.path):
                raise PolicyError(
                    f"{label}: field 'upstreamUrl' must not reference a mutable GitHub branch or tag ({raw_up_url!r})"
                )
        upstream_url = raw_up_url

    if entry["commercialUse"] is not True:
        raise PolicyError(f"{label}: commercialUse must be strictly true")

    copyleft_family = entry["copyleftFamily"]
    if copyleft_family not in ALLOWED_COPYLEFT_FAMILIES:
        raise PolicyError(
            f"{label}: copyleftFamily must be one of {sorted(ALLOWED_COPYLEFT_FAMILIES)}, "
            f"got {copyleft_family!r}"
        )

    spdx = entry["spdx"]
    leaves = parse_spdx_expression(spdx)

    has_mpl = "MPL-2.0" in leaves
    has_cc_sa = any(tok.startswith("CC-BY-SA-") for tok in leaves)

    if has_mpl and has_cc_sa:
        if copyleft_family not in ("weak-mpl2", "weak-cc-by-sa"):
            raise PolicyError(
                f"{label}: dual MPL-2.0 + CC-BY-SA entry must declare copyleftFamily "
                "'weak-mpl2' or 'weak-cc-by-sa'"
            )
    elif has_mpl:
        if copyleft_family != "weak-mpl2":
            raise PolicyError(f"{label}: MPL-2.0 entry must declare copyleftFamily='weak-mpl2'")
    elif has_cc_sa:
        if copyleft_family != "weak-cc-by-sa":
            raise PolicyError(
                f"{label}: CC-BY-SA entry must declare copyleftFamily='weak-cc-by-sa'"
            )
    elif copyleft_family != "none":
        raise PolicyError(
            f"{label}: permissive/public-domain SPDX {spdx!r} must declare copyleftFamily='none'"
        )

    if has_mpl:
        if not (
            _is_nonempty_str(entry.get("sourceOfferUrl"))
            or _is_nonempty_str(entry.get("correspondingSourceNote"))
        ):
            raise PolicyError(
                f"{label}: MPL-2.0 entry requires non-empty 'sourceOfferUrl' or "
                "'correspondingSourceNote'"
            )
    if has_cc_sa and has_mpl:
        ev_lower = entry["evidence"].lower()
        if not (
            _is_nonempty_str(entry.get("shareAlikeNote"))
            or "cc-by-sa" in ev_lower
            or "share-alike" in ev_lower
            or "sharealike" in ev_lower
        ):
            raise PolicyError(
                f"{label}: dual MPL-2.0 + CC-BY-SA entry requires share-alike compliance "
                "acknowledgment (non-empty 'shareAlikeNote' or CC-BY-SA mention in 'evidence')"
            )

    explicit_license_state = None
    license_state = "declared"
    if "licenseState" in entry and entry["licenseState"] is not None:
        raw_state = entry["licenseState"]
        if not isinstance(raw_state, str) or raw_state not in ALLOWED_LICENSE_STATES:
            raise PolicyError(
                f"{label}: licenseState must be one of {sorted(ALLOWED_LICENSE_STATES)}, "
                f"got {raw_state!r}"
            )
        if raw_state not in SHIPPABLE_LICENSE_STATES:
            raise PolicyError(
                f"{label}: licenseState {raw_state!r} is not shippable; resolve "
                "disagreement/unknown before admitting to notices"
            )
        license_state = raw_state
        explicit_license_state = raw_state

    has_declared_or_detected = False
    for opt_spdx_field in ("declaredSpdx", "detectedSpdx"):
        if opt_spdx_field in entry and entry[opt_spdx_field] is not None:
            has_declared_or_detected = True
            raw_opt = entry[opt_spdx_field]
            if not _is_nonempty_str(raw_opt) or CONTROL_CHAR_RE.search(raw_opt):
                raise PolicyError(
                    f"{label}: field {opt_spdx_field!r} must be a non-empty single-line string"
                )
            if raw_opt.strip().upper() != "NOASSERTION":
                parse_spdx_expression(raw_opt.strip())

    if has_declared_or_detected:
        computed_state = classify_license_state(
            entry.get("declaredSpdx"),
            entry.get("detectedSpdx"),
        )
        if computed_state not in SHIPPABLE_LICENSE_STATES:
            raise PolicyError(
                f"{label}: classified licenseState {computed_state!r} from declaredSpdx/detectedSpdx "
                "is not shippable; resolve disagreement/unknown before admitting to notices"
            )
        if explicit_license_state is not None and computed_state != explicit_license_state:
            raise PolicyError(
                f"{label}: licenseState {explicit_license_state!r} contradicts classified state "
                f"{computed_state!r} from declaredSpdx/detectedSpdx"
            )
        license_state = computed_state

    if "supersededDetections" in entry and entry["supersededDetections"] is not None:
        superseded = entry["supersededDetections"]
        if not isinstance(superseded, list) or not all(isinstance(item, dict) for item in superseded):
            raise PolicyError(
                f"{label}: field 'supersededDetections' must be a list of JSON objects"
            )

    vendor_rev = ""
    if "vendorRevision" in entry and entry["vendorRevision"] is not None:
        raw_vrev = entry["vendorRevision"]
        if not isinstance(raw_vrev, str) or not COMMIT_SHA40_RE.match(raw_vrev.strip()):
            raise PolicyError(
                f"{label}: field 'vendorRevision' must be a 40-character lowercase hex commit SHA"
            )
        vendor_rev = raw_vrev.strip()
        if is_sha40_rev and vendor_rev != revision:
            raise PolicyError(
                f"{label}: field 'vendorRevision' ({vendor_rev!r}) does not match 'revision' ({revision!r})"
            )

    vendor_url = ""
    if "vendorUrl" in entry and entry["vendorUrl"] is not None:
        if not vendor_rev:
            raise PolicyError(
                f"{label}: field 'vendorUrl' requires a matching 40-character 'vendorRevision'"
            )
        vendor_url = validate_commit_pinned_url(
            entry["vendorUrl"],
            expected_sha=vendor_rev,
            field_name="vendorUrl",
            label=label,
            require_vendor_org="developing-today-vendored",
        )

    license_url = ""
    if "licenseUrl" in entry and entry["licenseUrl"] is not None:
        license_url = validate_commit_pinned_url(
            entry["licenseUrl"],
            expected_sha=(revision if is_sha40_rev else None),
            field_name="licenseUrl",
            label=label,
            require_blob=True,
        )
    elif is_sha40_rev and up_host in ("github.com", "www.github.com"):
        raise PolicyError(
            f"{label}: commit-pinned GitHub notice must provide a commit-pinned 'licenseUrl'"
        )

    license_text = resolve_license_text(entry, label, repo_root)

    return {
        "schema": NOTICE_SCHEMA,
        "systemId": entry["systemId"].strip(),
        "component": entry["component"].strip(),
        "spdx": spdx.strip(),
        "licenseState": license_state,
        "upstreamUrl": upstream_url,
        "revision": revision,
        "vendorUrl": vendor_url,
        "vendorRevision": vendor_rev,
        "licenseUrl": license_url,
        "attribution": entry["attribution"].strip(),
        "evidence": entry["evidence"].strip(),
        "commercialUse": True,
        "copyleftFamily": copyleft_family,
        "sourceOfferUrl": entry.get("sourceOfferUrl", "").strip()
        if isinstance(entry.get("sourceOfferUrl"), str)
        else "",
        "correspondingSourceNote": entry.get("correspondingSourceNote", "").strip()
        if isinstance(entry.get("correspondingSourceNote"), str)
        else "",
        "shareAlikeNote": entry.get("shareAlikeNote", "").strip()
        if isinstance(entry.get("shareAlikeNote"), str)
        else "",
        "licenseText": license_text,
    }


def load_and_validate_notices(
    notices_dir: Path,
    repo_root: Path = REPO_ROOT,
) -> tuple[list[dict[str, Any]], list[str]]:
    """Load, validate, and sort all *.json files in notices_dir."""
    if not notices_dir.is_dir():
        return [], [f"notices directory does not exist: {notices_dir}"]

    files = sorted(notices_dir.glob("*.json"))
    if not files:
        return [], [f"no notice *.json files found in {notices_dir}"]

    records: list[dict[str, Any]] = []
    errors: list[str] = []
    seen_pairs: dict[tuple[str, str], str] = {}

    for path in files:
        label = path.name
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
            errors.append(f"{label}: failed to parse JSON ({exc})")
            continue
        try:
            rec = validate_notice(data, label, repo_root=repo_root)
        except PolicyError as exc:
            errors.append(str(exc))
            continue
        pair = (rec["systemId"], rec["component"])
        if pair in seen_pairs:
            errors.append(
                f"{label}: duplicate (systemId, component) pair {pair!r} "
                f"(already declared in {seen_pairs[pair]})"
            )
            continue
        seen_pairs[pair] = label
        records.append(rec)

    records.sort(key=lambda r: (r["systemId"], r["component"], r["spdx"]))
    return records, errors


def _markdown_fence(text: str) -> str:
    """Return a backtick fence strictly longer than any backtick run in text (min 3)."""
    runs = re.findall(r"`+", text)
    max_run = max((len(r) for r in runs), default=2)
    return "`" * max(3, max_run + 1)


def render_third_party_notices(records: list[dict[str, Any]]) -> str:
    """Render deterministic THIRD_PARTY_NOTICES.md with SHA-256 footer."""
    ordered = sorted(records, key=lambda r: (r["systemId"], r["component"], r["spdx"]))
    lines = [
        "# Third-Party Notices",
        "",
        "Generated deterministically by `pkgs/id/scripts/check_licenses.py --write-notices`.",
        "Do not edit manually; update the source `notices/*.json` fragments and regenerate.",
        "",
        f"Total notices: {len(ordered)}",
        "",
    ]
    for rec in ordered:
        lines.extend(
            [
                f"## {rec['systemId']} — {rec['component']}",
                "",
                f"- **SPDX:** `{rec['spdx']}`",
                f"- **Upstream:** {rec['upstreamUrl']}",
                f"- **Revision:** `{rec['revision']}`",
            ]
        )
        if rec.get("vendorUrl"):
            lines.append(f"- **Vendor mirror:** {rec['vendorUrl']}")
            if rec.get("vendorRevision"):
                lines.append(f"- **Vendor revision:** `{rec['vendorRevision']}`")
        lines.extend(
            [
                f"- **Attribution:** {rec['attribution']}",
                f"- **Copyleft family:** `{rec['copyleftFamily']}`",
                f"- **Evidence:** {rec['evidence']}",
            ]
        )
        if rec["sourceOfferUrl"]:
            lines.append(f"- **Source offer URL:** {rec['sourceOfferUrl']}")
        if rec["correspondingSourceNote"]:
            lines.append(
                f"- **Corresponding source note:** {rec['correspondingSourceNote']}"
            )
        if rec.get("shareAlikeNote"):
            lines.append(f"- **Share-alike note:** {rec['shareAlikeNote']}")
        fence = _markdown_fence(rec["licenseText"])
        lines.extend(
            [
                "",
                f"{fence}text",
                rec["licenseText"],
                fence,
                "",
            ]
        )

    body = "\n".join(lines)
    digest = hashlib.sha256(body.encode("utf-8")).hexdigest()
    return f"{body}---\nIntegrity SHA-256: `{digest}`\n"


def _nonempty_path(raw: str) -> Path:
    if not raw.strip():
        raise argparse.ArgumentTypeError("path must not be empty")
    return Path(raw)


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        allow_abbrev=False,
        description="Validate license notice fragments and generate THIRD_PARTY_NOTICES.md.",
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--check",
        action="store_true",
        help="Validate all notice JSON files (and output freshness if --output is provided).",
    )
    mode.add_argument(
        "--write-notices",
        action="store_true",
        help="Validate all notice JSON files and write deterministic THIRD_PARTY_NOTICES.md.",
    )
    parser.add_argument(
        "--notices-dir",
        type=_nonempty_path,
        default=DEFAULT_NOTICES_DIR,
        help=f"Directory containing id.license-notice/v1 JSON files (default: {DEFAULT_NOTICES_DIR}).",
    )
    parser.add_argument(
        "--output",
        type=_nonempty_path,
        default=None,
        help="Path to THIRD_PARTY_NOTICES.md (optional for --check; defaults to <notices-dir>/THIRD_PARTY_NOTICES.md for --write-notices).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    notices_dir = args.notices_dir
    records, errors = load_and_validate_notices(notices_dir, repo_root=REPO_ROOT)

    if errors:
        for err in errors:
            print(f"FAIL {err}", file=sys.stderr)
        return 1

    rendered = render_third_party_notices(records)

    if args.write_notices:
        out_path = args.output if args.output is not None else notices_dir / "THIRD_PARTY_NOTICES.md"
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(rendered, encoding="utf-8")
        print(f"LICENSES_WROTE {out_path} ({len(records)} notices)")
        return 0

    if args.output is not None:
        if not args.output.is_file():
            print(f"FAIL notices output missing: {args.output}", file=sys.stderr)
            return 1
        actual = args.output.read_text(encoding="utf-8")
        if actual != rendered:
            print(
                f"FAIL notices output is stale: {args.output}; run with --write-notices",
                file=sys.stderr,
            )
            return 1

    print(f"LICENSES_OK {len(records)} notices valid in {notices_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
