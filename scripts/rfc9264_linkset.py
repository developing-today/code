#!/usr/bin/env python3
"""RFC 9264 application/linkset+json parser and RFC 8187 transcoding.

Implements the two linkset serialisations and converts between them:

* ``application/linkset+json`` (RFC 9264 section 4): a JSON object with a
  single ``linkset`` member whose value is an array of link context objects.
  Each context object may carry an ``anchor`` member (the link context) and
  one member per relation type, mapping to an array of link target objects.
  Every link target object must carry an ``href`` member.
* ``application/linkset`` (RFC 9264 section 5): the HTTP ``Link`` header
  field value syntax (RFC 8288), one link-value per relation/target pair.

Internationalised parameters (``title*``) use the RFC 8187 extended
parameter value encoding ``charset'language'percent-encoded``.  Only the
charsets RFC 8187 consumers are required to support are accepted on decode
(UTF-8, plus ISO-8859-1 for legacy producers); anything else, malformed
percent-encoding, or bytes that do not decode in the named charset are
rejected rather than silently mojibake'd.

Conversion preserves explicit anchor contexts, relation bindings, target
attributes and ``title*`` language/value pairs in both directions.
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass, field

__all__ = [
    "LinksetError",
    "LinkTarget",
    "LinkContext",
    "decode_ext_value",
    "encode_ext_value",
    "parse_linkset_json",
    "to_linkset_json",
    "parse_linkset_text",
    "to_linkset_text",
    "transcode_json_to_text",
    "transcode_text_to_json",
]


class LinksetError(ValueError):
    """Raised when a linkset document or parameter is malformed."""


# RFC 8187 section 3.2.1: attr-char excludes separators and "%", "'", "*".
_ATTR_CHAR = set(
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$&+-.^_`|~"
)
_SUPPORTED_CHARSETS = {"utf-8": "utf-8", "iso-8859-1": "iso-8859-1"}
_LANGUAGE_RE = re.compile(r"^[A-Za-z]{1,8}(?:-[A-Za-z0-9]{1,8})*$")
# Relation type: reg-rel-type / ext-rel-type (RFC 8288 section 3.3).
_REL_RE = re.compile(
    r"^[A-Za-z][A-Za-z0-9!#$&^_.+\-]*$|^[A-Za-z][A-Za-z0-9+\-.]*://\S+$"
)
_TARGET_STRING_ATTRS = ("title", "type", "media")
_TARGET_KNOWN_ATTRS = {"href", "hreflang", "title*", *_TARGET_STRING_ATTRS}


def decode_ext_value(value: str) -> tuple[str, str]:
    """Decode an RFC 8187 ext-value, returning ``(language, text)``.

    Rejects unknown charsets, a missing language separator, bad
    percent-escapes, raw non-attr-char bytes, and payloads that do not
    decode in the declared charset.
    """
    if not isinstance(value, str):
        raise LinksetError("ext-value must be a string")
    parts = value.split("'", 2)
    if len(parts) != 3:
        raise LinksetError(f"ext-value lacks charset'language' prefix: {value!r}")
    charset, language, encoded = parts
    codec = _SUPPORTED_CHARSETS.get(charset.lower())
    if codec is None:
        raise LinksetError(f"unsupported ext-value charset: {charset!r}")
    if language and not _LANGUAGE_RE.match(language):
        raise LinksetError(f"invalid ext-value language tag: {language!r}")
    raw = bytearray()
    i = 0
    while i < len(encoded):
        ch = encoded[i]
        if ch == "%":
            hexpart = encoded[i + 1 : i + 3]
            if len(hexpart) != 2 or not all(
                c in "0123456789abcdefABCDEF" for c in hexpart
            ):
                raise LinksetError(f"bad percent-escape in ext-value: {value!r}")
            raw.append(int(hexpart, 16))
            i += 3
        elif ch in _ATTR_CHAR:
            raw.append(ord(ch))
            i += 1
        else:
            raise LinksetError(f"character {ch!r} must be percent-encoded in ext-value")
    try:
        return language, raw.decode(codec)
    except UnicodeDecodeError as exc:
        raise LinksetError(f"ext-value does not decode as {charset}: {exc}") from exc


def encode_ext_value(text: str, language: str = "") -> str:
    """Encode ``text`` as a UTF-8 RFC 8187 ext-value."""
    if language and not _LANGUAGE_RE.match(language):
        raise LinksetError(f"invalid language tag: {language!r}")
    out = []
    for byte in text.encode("utf-8"):
        ch = chr(byte)
        out.append(ch if ch in _ATTR_CHAR else f"%{byte:02X}")
    return f"UTF-8'{language}'{''.join(out)}"


@dataclass
class LinkTarget:
    href: str
    title: str | None = None
    title_star: tuple[str, str] | None = None  # (language, value)
    type: str | None = None
    media: str | None = None
    hreflang: list[str] = field(default_factory=list)
    extensions: dict[str, object] = field(default_factory=dict)


@dataclass
class LinkContext:
    anchor: str | None
    relations: dict[str, list[LinkTarget]] = field(default_factory=dict)


def _parse_target(obj: object, where: str) -> LinkTarget:
    if not isinstance(obj, dict):
        raise LinksetError(f"{where}: link target must be an object")
    href = obj.get("href")
    if not isinstance(href, str) or not href:
        raise LinksetError(f"{where}: link target requires a non-empty href string")
    target = LinkTarget(href=href)
    for attr in _TARGET_STRING_ATTRS:
        if attr in obj:
            if not isinstance(obj[attr], str):
                raise LinksetError(f"{where}: {attr} must be a string")
            setattr(target, attr, obj[attr])
    if "hreflang" in obj:
        raw = obj["hreflang"]
        values = [raw] if isinstance(raw, str) else raw
        if not isinstance(values, list) or not all(
            isinstance(v, str) and _LANGUAGE_RE.match(v) for v in values
        ):
            raise LinksetError(f"{where}: hreflang must be language tag(s)")
        target.hreflang = list(values)
    if "title*" in obj:
        star = obj["title*"]
        if (
            not isinstance(star, dict)
            or not isinstance(star.get("value"), str)
            or not isinstance(star.get("language", ""), str)
            or (star.get("language") and not _LANGUAGE_RE.match(star["language"]))
        ):
            raise LinksetError(
                f"{where}: title* must be an object with value and optional language"
            )
        target.title_star = (star.get("language", ""), star["value"])
    target.extensions = {k: v for k, v in obj.items() if k not in _TARGET_KNOWN_ATTRS}
    return target


def parse_linkset_json(text: str) -> list[LinkContext]:
    """Parse an ``application/linkset+json`` document (RFC 9264 section 4)."""
    try:
        doc = json.loads(text)
    except json.JSONDecodeError as exc:
        raise LinksetError(f"invalid JSON: {exc}") from exc
    if not isinstance(doc, dict) or set(doc) != {"linkset"}:
        raise LinksetError(
            "linkset+json document must be an object with only a 'linkset' member"
        )
    contexts_raw = doc["linkset"]
    if not isinstance(contexts_raw, list) or not contexts_raw:
        raise LinksetError(
            "'linkset' must be a non-empty array of link context objects"
        )
    contexts: list[LinkContext] = []
    for idx, raw in enumerate(contexts_raw):
        where = f"linkset[{idx}]"
        if not isinstance(raw, dict):
            raise LinksetError(f"{where}: link context must be an object")
        anchor = raw.get("anchor")
        if anchor is not None and (not isinstance(anchor, str) or not anchor):
            raise LinksetError(f"{where}: anchor must be a non-empty string")
        context = LinkContext(anchor=anchor)
        for rel, targets in raw.items():
            if rel == "anchor":
                continue
            if not _REL_RE.match(rel):
                raise LinksetError(f"{where}: invalid relation type {rel!r}")
            if not isinstance(targets, list) or not targets:
                raise LinksetError(
                    f"{where}: relation {rel!r} must map to a non-empty array"
                )
            context.relations[rel] = [
                _parse_target(t, f"{where}.{rel}[{i}]") for i, t in enumerate(targets)
            ]
        if not context.relations:
            raise LinksetError(f"{where}: link context carries no relations")
        contexts.append(context)
    return contexts


def to_linkset_json(contexts: list[LinkContext]) -> str:
    """Serialise contexts as ``application/linkset+json``."""
    out = []
    for context in contexts:
        obj: dict[str, object] = {}
        if context.anchor is not None:
            obj["anchor"] = context.anchor
        for rel, targets in context.relations.items():
            rendered = []
            for t in targets:
                item: dict[str, object] = {"href": t.href}
                if t.title is not None:
                    item["title"] = t.title
                if t.title_star is not None:
                    item["title*"] = {
                        "language": t.title_star[0],
                        "value": t.title_star[1],
                    }
                if t.type is not None:
                    item["type"] = t.type
                if t.media is not None:
                    item["media"] = t.media
                if t.hreflang:
                    item["hreflang"] = list(t.hreflang)
                item.update(t.extensions)
                rendered.append(item)
            obj[rel] = rendered
        out.append(obj)
    return json.dumps({"linkset": out}, ensure_ascii=False)


def _split_top_level(value: str, sep: str) -> list[str]:
    parts, buf, in_quote, escaped = [], [], False, False
    for ch in value:
        if escaped:
            buf.append(ch)
            escaped = False
        elif ch == "\\" and in_quote:
            buf.append(ch)
            escaped = True
        elif ch == '"':
            in_quote = not in_quote
            buf.append(ch)
        elif ch == sep and not in_quote:
            parts.append("".join(buf))
            buf = []
        else:
            buf.append(ch)
    if in_quote:
        raise LinksetError("unterminated quoted-string in linkset text")
    parts.append("".join(buf))
    return parts


def _unquote(value: str) -> str:
    value = value.strip()
    if len(value) >= 2 and value[0] == '"' and value[-1] == '"':
        return re.sub(r"\\(.)", r"\1", value[1:-1])
    return value


def parse_linkset_text(value: str) -> list[LinkContext]:
    """Parse ``application/linkset`` / HTTP Link field syntax (RFC 8288)."""
    if not value.strip():
        raise LinksetError("empty linkset text")
    contexts: list[LinkContext] = []
    by_anchor: dict[str | None, LinkContext] = {}
    for link_value in _split_top_level(value, ","):
        segments = _split_top_level(link_value.strip(), ";")
        head = segments[0].strip()
        if not (head.startswith("<") and head.endswith(">") and len(head) > 2):
            raise LinksetError(f"link-value must start with <URI>: {link_value!r}")
        href = head[1:-1]
        params: dict[str, list[str]] = {}
        for segment in segments[1:]:
            if not segment.strip():
                continue
            if "=" not in segment:
                raise LinksetError(f"link parameter lacks '=': {segment!r}")
            name, raw = segment.split("=", 1)
            params.setdefault(name.strip().lower(), []).append(raw.strip())
        rels_raw = params.pop("rel", None)
        if not rels_raw:
            raise LinksetError(f"link-value for {href!r} lacks a rel parameter")
        rels = _unquote(rels_raw[0]).split()
        if not rels or not all(_REL_RE.match(r) for r in rels):
            raise LinksetError(f"invalid rel parameter: {rels_raw[0]!r}")
        anchor_values = params.pop("anchor", [None])
        anchor = _unquote(anchor_values[0]) if anchor_values[0] else None
        target = LinkTarget(href=href)
        for attr in _TARGET_STRING_ATTRS:
            if attr in params:
                setattr(target, attr, _unquote(params.pop(attr)[0]))
        if "hreflang" in params:
            target.hreflang = [_unquote(v) for v in params.pop("hreflang")]
            if not all(_LANGUAGE_RE.match(v) for v in target.hreflang):
                raise LinksetError("hreflang parameter is not a language tag")
        if "title*" in params:
            # Extended values are never quoted in RFC 8187 form.
            target.title_star = decode_ext_value(params.pop("title*")[0])
        target.extensions = {
            name: _unquote(values[0]) for name, values in params.items()
        }
        context = by_anchor.get(anchor)
        if context is None:
            context = LinkContext(anchor=anchor)
            by_anchor[anchor] = context
            contexts.append(context)
        for rel in rels:
            context.relations.setdefault(rel, []).append(target)
    return contexts


def _quote(value: str) -> str:
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def to_linkset_text(contexts: list[LinkContext]) -> str:
    """Serialise contexts as ``application/linkset`` text."""
    link_values = []
    for context in contexts:
        for rel, targets in context.relations.items():
            for t in targets:
                parts = [f"<{t.href}>", f"rel={_quote(rel)}"]
                if context.anchor is not None:
                    parts.append(f"anchor={_quote(context.anchor)}")
                if t.title is not None:
                    parts.append(f"title={_quote(t.title)}")
                if t.title_star is not None:
                    parts.append(
                        "title*=" + encode_ext_value(t.title_star[1], t.title_star[0])
                    )
                if t.type is not None:
                    parts.append(f"type={_quote(t.type)}")
                if t.media is not None:
                    parts.append(f"media={_quote(t.media)}")
                for lang in t.hreflang:
                    parts.append(f"hreflang={_quote(lang)}")
                for name, val in t.extensions.items():
                    if isinstance(val, str):
                        parts.append(f"{name}={_quote(val)}")
                link_values.append("; ".join(parts))
    if not link_values:
        raise LinksetError("no links to serialise")
    return ", ".join(link_values)


def transcode_json_to_text(text: str) -> str:
    return to_linkset_text(parse_linkset_json(text))


def transcode_text_to_json(value: str) -> str:
    return to_linkset_json(parse_linkset_text(value))
