"""RFC 2387 multipart/related root-resolution helper (issue #27484).

Covers: the mandatory ``type`` parameter matched against the root
part's content type, root resolution by default (first part) vs. the
``start`` Content-ID parameter, and cid: reference resolution with
angle-bracket normalization (``<id>``, ``id`` and ``cid:id`` all name
the same part).

Grounded in doc/20261217220202_research_supplement-rfc2387-mime-multipart-related-root-start-info/README.md
(batch 21513-b318 Track C, cells C421-C423). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from urllib.parse import unquote

_PARAM_RE = re.compile(
    r";\s*([A-Za-z0-9!#$&+\-.^_`|~]+)\s*=\s*"
    r'("(?:[^"\\]|\\.)*"|[^;]*)'
)


class MultipartRelatedError(ValueError):
    """Base for multipart/related structural violations."""


class MissingTypeParameter(MultipartRelatedError):
    """The mandatory type parameter is absent."""


class RootTypeMismatch(MultipartRelatedError):
    """type parameter does not match the root part's content type."""


class RootNotFound(MultipartRelatedError):
    """start Content-ID names no part."""


@dataclass
class RelatedPart:
    content_type: str
    content_id: str | None = None
    body: bytes = b""


def normalize_content_id(value: str) -> str:
    """Canonical form: no cid: scheme, no angle brackets, unescaped."""
    text = value.strip()
    if text.lower().startswith("cid:"):
        text = text[4:]
    text = unquote(text).strip()
    if text.startswith("<") and text.endswith(">"):
        text = text[1:-1].strip()
    return text


def _media_type(content_type: str) -> str:
    return content_type.split(";", 1)[0].strip().lower()


def parse_content_type(header: str) -> tuple[str, dict[str, str]]:
    head, _, rest = header.partition(";")
    params: dict[str, str] = {}
    for match in _PARAM_RE.finditer(";" + rest if rest else ""):
        value = match.group(2).strip()
        if len(value) >= 2 and value.startswith('"') and value.endswith('"'):
            value = value[1:-1].replace('\\"', '"').replace("\\\\", "\\")
        params[match.group(1).lower()] = value
    return head.strip().lower(), params


def resolve_root(content_type_header: str, parts: list[RelatedPart]) -> RelatedPart:
    """Resolve and validate the root part of a multipart/related body."""
    media, params = parse_content_type(content_type_header)
    if media != "multipart/related":
        raise MultipartRelatedError(f"not multipart/related: {media!r}")
    if not parts:
        raise RootNotFound("multipart/related with no parts")
    declared = params.get("type")
    if not declared:
        raise MissingTypeParameter(
            "multipart/related requires a type parameter (RFC 2387 sec. 3.1)"
        )
    start = params.get("start")
    if start:
        wanted = normalize_content_id(start)
        root = next(
            (
                p
                for p in parts
                if p.content_id is not None
                and normalize_content_id(p.content_id) == wanted
            ),
            None,
        )
        if root is None:
            raise RootNotFound(f"start Content-ID {start!r} names no part")
    else:
        root = parts[0]
    if _media_type(declared) != _media_type(root.content_type):
        raise RootTypeMismatch(
            f"type parameter {declared!r} does not match root part "
            f"content type {root.content_type!r}"
        )
    return root


def resolve_cid(reference: str, parts: list[RelatedPart]) -> RelatedPart:
    """Resolve a cid: reference with angle-bracket normalization."""
    wanted = normalize_content_id(reference)
    for part in parts:
        if (
            part.content_id is not None
            and normalize_content_id(part.content_id) == wanted
        ):
            return part
    raise RootNotFound(f"cid reference {reference!r} names no part")
