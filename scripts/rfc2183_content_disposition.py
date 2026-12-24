"""RFC 2183 MIME Content-Disposition parser helper (issue #27464).

Covers: unknown disposition types falling back to ``attachment``
(RFC 2183 section 2.8: unrecognized types are treated as attachment),
creation/modification/read date and size parameters, nested multipart
structure, and filename path-traversal sanitization (a sender-supplied
filename must never escape the download directory).

Grounded in doc/20261217211901_research_supplement-rfc2183-mime-content-disposition-parameters/README.md
(batch 21513-b316 Track C, cells C418-C420). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""
from __future__ import annotations

import re
from dataclasses import dataclass, field
from datetime import datetime
from email.utils import parsedate_to_datetime

KNOWN_TYPES = frozenset({"inline", "attachment", "form-data"})
_DATE_PARAMS = ("creation-date", "modification-date", "read-date")
_PARAM_RE = re.compile(r';\s*([A-Za-z0-9!#$&+\-.^_`|~]+)\s*=\s*'
                       r'("(?:[^"\\]|\\.)*"|[^;]*)')


@dataclass
class ContentDisposition:
    raw_type: str
    params: dict[str, str] = field(default_factory=dict)

    @property
    def effective_type(self) -> str:
        """Unknown or missing types fall back to attachment (sec. 2.8)."""
        return self.raw_type if self.raw_type in KNOWN_TYPES else "attachment"

    @property
    def filename(self) -> str | None:
        return self.params.get("filename")

    @property
    def safe_filename(self) -> str:
        return sanitize_filename(self.filename)

    @property
    def size(self) -> int | None:
        raw = self.params.get("size")
        if raw is None:
            return None
        if not raw.isdigit():
            raise ValueError(f"size parameter {raw!r} is not a non-negative integer")
        return int(raw)

    def date(self, name: str) -> datetime | None:
        if name not in _DATE_PARAMS:
            raise ValueError(f"not a date parameter: {name}")
        raw = self.params.get(name)
        if raw is None:
            return None
        parsed = parsedate_to_datetime(raw)
        if parsed is None:
            raise ValueError(f"unparseable {name}: {raw!r}")
        return parsed


@dataclass
class Part:
    disposition: ContentDisposition
    children: list["Part"] = field(default_factory=list)

    def walk(self):
        """Yield this part then descendants, depth-first (nesting order)."""
        yield self
        for child in self.children:
            yield from child.walk()


def parse(header: str | None) -> ContentDisposition:
    """Parse a Content-Disposition header value."""
    if not header or not header.strip():
        return ContentDisposition(raw_type="")
    head, _, rest = header.partition(";")
    params: dict[str, str] = {}
    for match in _PARAM_RE.finditer(";" + rest if rest else ""):
        name = match.group(1).lower()
        value = match.group(2).strip()
        if len(value) >= 2 and value.startswith('"') and value.endswith('"'):
            value = value[1:-1].replace('\\"', '"').replace("\\\\", "\\")
        params[name] = value
    return ContentDisposition(raw_type=head.strip().lower(), params=params)


def sanitize_filename(filename: str | None, fallback: str = "download") -> str:
    """Reduce a sender filename to a single safe path component."""
    if not filename:
        return fallback
    name = filename.replace("\\", "/").rsplit("/", 1)[-1]
    name = "".join(ch for ch in name if ch >= " " and ch != "\x7f")
    name = name.strip().strip(".")
    if name in ("", ".", ".."):
        return fallback
    return name
